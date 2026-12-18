use std::fmt;
use std::sync::OnceLock;

use crate::fem::Faces;
use crate::fem::analysis::contact::{
    ActiveSet, ActiveSetUpdate, ContactPair, ContactSolution, MAX_ACTIVE_SET_STEPS,
};
use crate::fem::analysis::elastic::{
    Layered, core_material, core_modulus, core_strength_scale, part_d,
};
use crate::fem::analysis::geometric::{
    penta15_geometric_stiffness, pyra13_geometric_stiffness, tet10_geometric_stiffness,
};
use crate::fem::assembly::{BsrMatrix, add_element_serial};
use crate::fem::element::prism::penta15_gradients;
use crate::fem::element::pyramid::pyra13_gradients;
use crate::fem::element::quadrature::{
    PENTA15_POINTS, PENTA15_WEIGHTS, PYRA13_POINTS, PYRA13_WEIGHTS, TET10_POINTS, TET10_WEIGHTS,
};
use crate::fem::element::{add_btcb, det3, tet10_gradients};
use crate::fem::model::loads::{
    Load, follower_moment_vector, follower_pressure_face_tangent, follower_pressure_vector,
    mixed_dead_load_vector, moment_face_forces, moment_face_tangent,
};
use crate::fem::model::material::{
    ElastoPlastic, MaterialHistory, NeoHookean, PlasticKinematics, neo_hookean_point, plastic_point,
};
use crate::fem::model::supports::{Supports, resolve};
use crate::geometry::Geometry;
use crate::mesh::{Lock, Point};
use crate::solver::pcg::Couplings;
use crate::solver::{log_progress, pcg, pmg::Multigrid};
use crate::util::par::{
    ColoredPtr, color_elements, for_chunks, for_chunks_mut, scatter_colored_with_chunk,
};

#[cfg(feature = "gpu")]
use crate::gpu::GpuTangent;
#[cfg(not(feature = "gpu"))]
enum GpuTangent {}

/// Where the element tangents of the nonlinear assembly run. The internal force, the residual
/// and the plastic state stay in f64 on the CPU.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TangentDevice {
    #[default]
    Cpu,
    /// The GPU computes the material tangent and the element matrix in f32.
    GpuF32,
    /// The CPU computes the material tangent in f64. The GPU computes the element matrix in f32.
    GpuMixed,
}

impl std::str::FromStr for TangentDevice {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        match name {
            "cpu" => Ok(Self::Cpu),
            "f32" => Ok(Self::GpuF32),
            "mixed" => Ok(Self::GpuMixed),
            _ => Err(format!(
                "The tangent device {name} is unknown. Use cpu, f32 or mixed."
            )),
        }
    }
}

impl TangentDevice {
    pub fn name(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::GpuF32 => "f32",
            Self::GpuMixed => "mixed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NonlinearError {
    InvalidReference { point: usize },
    InvalidDeformation { point: usize, determinant: f64 },
}

impl fmt::Display for NonlinearError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidReference { point } => {
                write!(
                    f,
                    "The reference element is degenerate at quadrature point {point}."
                )
            }
            Self::InvalidDeformation { point, determinant } => write!(
                f,
                "The deformation gradient determinant is {determinant} at quadrature point {point}. It must be positive."
            ),
        }
    }
}

impl std::error::Error for NonlinearError {}

#[derive(Clone, Copy, Debug)]
pub struct NonlinearQuadratureState {
    pub deformation_gradient: [[f64; 3]; 3],
    /// Second Piola-Kirchhoff stress in the global reference frame.
    pub second_piola: [[f64; 3]; 3],
    /// Cauchy stress in the global current frame.
    pub cauchy: [[f64; 3]; 3],
    pub max_principal_strain: f64,
    pub equivalent_plastic_strain: f64,
}

/// The tangent output of one element: the f64 element matrix, nothing, or the f32 material
/// tangent of each quadrature point for the GPU.
pub trait ElementTangent<const Q: usize, const D: usize> {
    fn new() -> Self;
    /// `symmetric` tells that `c` is symmetric.
    fn point(
        &mut self,
        point: usize,
        factor: f64,
        b: &[[f64; D]; 6],
        c: &[[f64; 6]; 6],
        symmetric: bool,
    );
    fn geometric(&mut self, f: impl FnOnce() -> [[f64; D]; D]);
}

impl<const Q: usize, const D: usize> ElementTangent<Q, D> for [[f64; D]; D] {
    fn new() -> Self {
        [[0.0; D]; D]
    }

    fn point(
        &mut self,
        _: usize,
        factor: f64,
        b: &[[f64; D]; 6],
        c: &[[f64; 6]; 6],
        symmetric: bool,
    ) {
        add_btcb(self, b, c, factor, symmetric);
    }

    fn geometric(&mut self, f: impl FnOnce() -> [[f64; D]; D]) {
        for (values, geometric) in self.iter_mut().zip(f()) {
            for (value, geometric) in values.iter_mut().zip(geometric) {
                *value += geometric;
            }
        }
    }
}

impl<const Q: usize, const D: usize> ElementTangent<Q, D> for () {
    fn new() -> Self {}

    fn point(&mut self, _: usize, _: f64, _: &[[f64; D]; 6], _: &[[f64; 6]; 6], _: bool) {}

    fn geometric(&mut self, _: impl FnOnce() -> [[f64; D]; D]) {}
}

impl<const Q: usize, const D: usize> ElementTangent<Q, D> for [[[f32; 6]; 6]; Q] {
    fn new() -> Self {
        [[[0.0; 6]; 6]; Q]
    }

    fn point(&mut self, point: usize, _: f64, _: &[[f64; D]; 6], c: &[[f64; 6]; 6], _: bool) {
        self[point] = c.map(|row| row.map(|value| value as f32));
    }

    fn geometric(&mut self, _: impl FnOnce() -> [[f64; D]; D]) {}
}

pub struct SolidNonlinear<const Q: usize, const D: usize, T = [[f64; D]; D]> {
    pub internal_force: [f64; D],
    pub tangent: T,
    pub quadrature: [NonlinearQuadratureState; Q],
    pub history: [MaterialHistory; Q],
    pub max_principal_strain: f64,
}

pub type Tet10Nonlinear = SolidNonlinear<4, 30>;
pub type Penta15Nonlinear = SolidNonlinear<9, 45>;
pub type Pyra13Nonlinear = SolidNonlinear<36, 39>;

fn stress_tensor(stress: [f64; 6]) -> [[f64; 3]; 3] {
    [
        [stress[0], stress[5], stress[4]],
        [stress[5], stress[1], stress[3]],
        [stress[4], stress[3], stress[2]],
    ]
}

pub(crate) fn tensor_voigt(tensor: [[f64; 3]; 3]) -> [f64; 6] {
    [
        tensor[0][0],
        tensor[1][1],
        tensor[2][2],
        tensor[1][2],
        tensor[0][2],
        tensor[0][1],
    ]
}

fn cauchy_stress(
    deformation: [[f64; 3]; 3],
    second_piola: [[f64; 3]; 3],
    determinant: f64,
) -> [[f64; 3]; 3] {
    let mut cauchy = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            for a in 0..3 {
                for b in 0..3 {
                    cauchy[i][j] +=
                        deformation[i][a] * second_piola[a][b] * deformation[j][b] / determinant;
                }
            }
        }
    }
    cauchy
}

fn nonlinear_b<const D: usize>(
    deformation: [[f64; 3]; 3],
    gradients: &[[f64; 3]],
) -> [[f64; D]; 6] {
    let mut b = [[0.0; D]; 6];
    for (node, gradient) in gradients.iter().enumerate() {
        for (component, deformation_row) in deformation.iter().enumerate() {
            let column = 3 * node + component;
            for axis in 0..3 {
                b[axis][column] = deformation_row[axis] * gradient[axis];
            }
            b[3][column] = deformation_row[1] * gradient[2] + deformation_row[2] * gradient[1];
            b[4][column] = deformation_row[0] * gradient[2] + deformation_row[2] * gradient[0];
            b[5][column] = deformation_row[0] * gradient[1] + deformation_row[1] * gradient[0];
        }
    }
    b
}

fn maximum_absolute_eigenvalue(mut a: [[f64; 3]; 3]) -> f64 {
    let off_diagonal = a[0][1].powi(2) + a[0][2].powi(2) + a[1][2].powi(2);
    if off_diagonal <= f64::EPSILON * a.iter().flatten().map(|v| v * v).sum::<f64>() {
        return a
            .iter()
            .enumerate()
            .map(|(index, row)| row[index].abs())
            .fold(0.0_f64, f64::max);
    }
    let mean = (a[0][0] + a[1][1] + a[2][2]) / 3.0;
    for (i, row) in a.iter_mut().enumerate() {
        row[i] -= mean;
    }
    let p =
        (((a[0][0].powi(2) + a[1][1].powi(2) + a[2][2].powi(2)) + 2.0 * off_diagonal) / 6.0).sqrt();
    if p == 0.0 {
        return mean.abs();
    }
    for row in &mut a {
        for value in row {
            *value /= p;
        }
    }
    let angle = (0.5 * det3(a)).clamp(-1.0, 1.0).acos() / 3.0;
    let largest = mean + 2.0 * p * angle.cos();
    let smallest = mean - 2.0 * p * (angle + std::f64::consts::FRAC_PI_3).cos();
    largest.abs().max(smallest.abs())
}

fn green_strain(deformation: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            0.5 * ((0..3)
                .map(|component| deformation[component][i] * deformation[component][j])
                .sum::<f64>()
                - if i == j { 1.0 } else { 0.0 })
        })
    })
}

const IDENTITY_3: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

#[derive(Clone, Copy)]
#[allow(clippy::large_enum_variant)]
enum SolidLaw<'a> {
    Elastic([[f64; 6]; 6]),
    NeoHookean(NeoHookean),
    Plastic(ElastoPlastic, PlasticKinematics, &'a [MaterialHistory]),
}

pub(crate) type Gradients<const N: usize> = fn(&[Point; N], [f64; 3]) -> ([[f64; 3]; N], f64);
type Geometric<const N: usize, const Q: usize, const D: usize> =
    fn(&[Point; N], &[[f64; 6]; Q]) -> [[f64; D]; D];

#[allow(clippy::too_many_arguments)]
fn solid_nonlinear<const N: usize, const Q: usize, const D: usize, T: ElementTangent<Q, D>>(
    reference: &[Point; N],
    displacement: &[f64; D],
    law: SolidLaw<'_>,
    points: &[[f64; 3]; Q],
    weights: &[f64; Q],
    gradients: Gradients<N>,
    geometric: Geometric<N, Q, D>,
) -> Result<SolidNonlinear<Q, D, T>, NonlinearError> {
    let mut internal_force = [0.0; D];
    let mut tangent = T::new();
    let mut quadrature = [NonlinearQuadratureState {
        deformation_gradient: [[0.0; 3]; 3],
        second_piola: [[0.0; 3]; 3],
        cauchy: [[0.0; 3]; 3],
        max_principal_strain: 0.0,
        equivalent_plastic_strain: 0.0,
    }; Q];
    let mut history = [MaterialHistory::default(); Q];
    let mut second_piola = [[0.0; 6]; Q];
    let mut max_principal_strain = f64::NEG_INFINITY;
    let small = matches!(law, SolidLaw::Plastic(_, PlasticKinematics::SmallStrain, _));
    let symmetric = !matches!(
        law,
        SolidLaw::Plastic(_, PlasticKinematics::Multiplicative, _)
    );

    for (point, (&natural, weight)) in points.iter().zip(weights).enumerate() {
        let (gradients, det_j) = gradients(reference, natural);
        if !det_j.is_finite() || det_j <= 0.0 {
            return Err(NonlinearError::InvalidReference { point });
        }
        let mut deformation = IDENTITY_3;
        for (i, row) in deformation.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                for node in 0..N {
                    *value += displacement[3 * node + i] * gradients[node][j];
                }
            }
        }
        let determinant = det3(deformation);
        if !determinant.is_finite() || determinant <= 0.0 {
            return Err(NonlinearError::InvalidDeformation { point, determinant });
        }
        let strain = if small {
            std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    0.5 * (deformation[i][j] + deformation[j][i]) - if i == j { 1.0 } else { 0.0 }
                })
            })
        } else {
            green_strain(deformation)
        };
        let point_max_strain = maximum_absolute_eigenvalue(strain);
        max_principal_strain = max_principal_strain.max(point_max_strain);
        let (stress_tensor, response_tangent, cauchy, equivalent_plastic_strain) = match law {
            SolidLaw::Elastic(d) => {
                let mut strain = tensor_voigt(strain);
                for value in &mut strain[3..] {
                    *value *= 2.0;
                }
                let stress: [f64; 6] =
                    std::array::from_fn(|i| (0..6).map(|j| d[i][j] * strain[j]).sum());
                let stress_tensor = stress_tensor(stress);
                (
                    stress_tensor,
                    d,
                    cauchy_stress(deformation, stress_tensor, determinant),
                    0.0,
                )
            }
            SolidLaw::NeoHookean(law) => {
                let response = neo_hookean_point(deformation, law, MaterialHistory::default());
                (
                    response.second_piola,
                    response.tangent,
                    response
                        .kirchhoff
                        .map(|row| row.map(|value| value / determinant)),
                    0.0,
                )
            }
            SolidLaw::Plastic(law, kinematics, committed) => {
                let response = plastic_point(deformation, kinematics, law, committed[point]);
                history[point] = response.history;
                (
                    response.second_piola,
                    response.tangent,
                    response
                        .kirchhoff
                        .map(|row| row.map(|value| value / if small { 1.0 } else { determinant })),
                    response.history.equivalent_plastic_strain,
                )
            }
        };
        let stress = tensor_voigt(stress_tensor);
        let b = nonlinear_b::<D>(if small { IDENTITY_3 } else { deformation }, &gradients);
        let factor = det_j * weight;
        for (row, force) in internal_force.iter_mut().enumerate() {
            *force += factor * (0..6).map(|i| b[i][row] * stress[i]).sum::<f64>();
        }
        tangent.point(point, factor, &b, &response_tangent, symmetric);
        second_piola[point] = stress;
        quadrature[point] = NonlinearQuadratureState {
            deformation_gradient: deformation,
            second_piola: stress_tensor,
            cauchy,
            max_principal_strain: point_max_strain,
            equivalent_plastic_strain,
        };
    }

    if !small {
        tangent.geometric(|| geometric(reference, &second_piola));
    }
    Ok(SolidNonlinear {
        internal_force,
        tangent,
        quadrature,
        history,
        max_principal_strain,
    })
}

pub fn tet10_nonlinear(
    reference: &[Point; 10],
    displacement: &[f64; 30],
    d: &[[f64; 6]; 6],
) -> Result<Tet10Nonlinear, NonlinearError> {
    solid_nonlinear(
        reference,
        displacement,
        SolidLaw::Elastic(*d),
        &TET10_POINTS,
        &TET10_WEIGHTS,
        tet10_gradients,
        tet10_geometric_stiffness,
    )
}

pub fn tet10_large_strain(
    reference: &[Point; 10],
    displacement: &[f64; 30],
    law: NeoHookean,
) -> Result<Tet10Nonlinear, NonlinearError> {
    solid_nonlinear(
        reference,
        displacement,
        SolidLaw::NeoHookean(law),
        &TET10_POINTS,
        &TET10_WEIGHTS,
        tet10_gradients,
        tet10_geometric_stiffness,
    )
}

pub fn tet10_plastic(
    reference: &[Point; 10],
    displacement: &[f64; 30],
    law: ElastoPlastic,
    kinematics: PlasticKinematics,
    committed: [MaterialHistory; 4],
) -> Result<Tet10Nonlinear, NonlinearError> {
    solid_nonlinear(
        reference,
        displacement,
        SolidLaw::Plastic(law, kinematics, &committed),
        &TET10_POINTS,
        &TET10_WEIGHTS,
        tet10_gradients,
        tet10_geometric_stiffness,
    )
}

pub fn penta15_nonlinear(
    reference: &[Point; 15],
    displacement: &[f64; 45],
    d: &[[f64; 6]; 6],
) -> Result<Penta15Nonlinear, NonlinearError> {
    solid_nonlinear(
        reference,
        displacement,
        SolidLaw::Elastic(*d),
        &PENTA15_POINTS,
        &PENTA15_WEIGHTS,
        penta15_gradients,
        penta15_geometric_stiffness,
    )
}

pub fn penta15_large_strain(
    reference: &[Point; 15],
    displacement: &[f64; 45],
    law: NeoHookean,
) -> Result<Penta15Nonlinear, NonlinearError> {
    solid_nonlinear(
        reference,
        displacement,
        SolidLaw::NeoHookean(law),
        &PENTA15_POINTS,
        &PENTA15_WEIGHTS,
        penta15_gradients,
        penta15_geometric_stiffness,
    )
}

pub fn penta15_plastic(
    reference: &[Point; 15],
    displacement: &[f64; 45],
    law: ElastoPlastic,
    kinematics: PlasticKinematics,
    committed: [MaterialHistory; 9],
) -> Result<Penta15Nonlinear, NonlinearError> {
    solid_nonlinear(
        reference,
        displacement,
        SolidLaw::Plastic(law, kinematics, &committed),
        &PENTA15_POINTS,
        &PENTA15_WEIGHTS,
        penta15_gradients,
        penta15_geometric_stiffness,
    )
}

pub fn pyra13_nonlinear(
    reference: &[Point; 13],
    displacement: &[f64; 39],
    d: &[[f64; 6]; 6],
) -> Result<Pyra13Nonlinear, NonlinearError> {
    solid_nonlinear(
        reference,
        displacement,
        SolidLaw::Elastic(*d),
        &PYRA13_POINTS,
        &PYRA13_WEIGHTS,
        pyra13_gradients,
        pyra13_geometric_stiffness,
    )
}

pub fn pyra13_large_strain(
    reference: &[Point; 13],
    displacement: &[f64; 39],
    law: NeoHookean,
) -> Result<Pyra13Nonlinear, NonlinearError> {
    solid_nonlinear(
        reference,
        displacement,
        SolidLaw::NeoHookean(law),
        &PYRA13_POINTS,
        &PYRA13_WEIGHTS,
        pyra13_gradients,
        pyra13_geometric_stiffness,
    )
}

pub fn pyra13_plastic(
    reference: &[Point; 13],
    displacement: &[f64; 39],
    law: ElastoPlastic,
    kinematics: PlasticKinematics,
    committed: [MaterialHistory; 36],
) -> Result<Pyra13Nonlinear, NonlinearError> {
    solid_nonlinear(
        reference,
        displacement,
        SolidLaw::Plastic(law, kinematics, &committed),
        &PYRA13_POINTS,
        &PYRA13_WEIGHTS,
        pyra13_gradients,
        pyra13_geometric_stiffness,
    )
}

pub struct NonlinearSolution {
    pub contact: ContactSolution,
    pub permanent_displacement: Option<Vec<f64>>,
    pub tet_quadrature: Vec<[NonlinearQuadratureState; 4]>,
    pub prism_quadrature: Vec<[NonlinearQuadratureState; 9]>,
    pub pyramid_quadrature: Vec<[NonlinearQuadratureState; 36]>,
    pub tet_history: Vec<[MaterialHistory; 4]>,
    pub prism_history: Vec<[MaterialHistory; 9]>,
    pub pyramid_history: Vec<[MaterialHistory; 36]>,
    pub load_fraction: f64,
    pub max_strain: f64,
    pub note: Option<String>,
    pub iterations: u32,
    /// The reaction on each node of the displacements, in the item and node order.
    pub item_reactions: Vec<Point>,
}

struct NonlinearAssembly {
    matrix: BsrMatrix,
    preconditioner_matrix: Option<BsrMatrix>,
    internal_force: Vec<f64>,
    tet_quadrature: Vec<[NonlinearQuadratureState; 4]>,
    prism_quadrature: Vec<[NonlinearQuadratureState; 9]>,
    pyramid_quadrature: Vec<[NonlinearQuadratureState; 36]>,
    tet_history: Vec<[MaterialHistory; 4]>,
    prism_history: Vec<[MaterialHistory; 9]>,
    pyramid_history: Vec<[MaterialHistory; 36]>,
    max_strain: f64,
}

fn deformed_nodes(nodes: &[Point], displacement: &[f64]) -> Vec<Point> {
    let mut current = vec![[0.0; 3]; nodes.len()];
    for_chunks_mut(&mut current, 4096, |start, values| {
        for (node, value) in values.iter_mut().enumerate() {
            let node = start + node;
            *value = std::array::from_fn(|component| {
                nodes[node][component] + displacement[3 * node + component]
            });
        }
    });
    current
}

fn plastic_laws(material: [f64; 7], infill: f64) -> (ElastoPlastic, ElastoPlastic) {
    (
        ElastoPlastic {
            young: core_modulus(material[0], infill, material[6]),
            poisson: material[1],
            yield_stress: material[3] * core_strength_scale(infill, material[5]),
            hardening: material[4],
        },
        ElastoPlastic {
            young: material[0],
            poisson: material[1],
            yield_stress: material[3],
            hardening: material[4],
        },
    )
}

#[cfg(feature = "gpu")]
fn gpu_params(
    material: [f64; 7],
    infill: f64,
    layered: Option<Layered>,
    large_rotation: bool,
    large_strain: bool,
    plasticity: bool,
) -> [f32; 81] {
    let kind = match (plasticity, large_strain, large_rotation) {
        (false, false, _) => 0.0,
        (false, true, _) => 1.0,
        (true, false, false) => 2.0,
        (true, false, true) => 3.0,
        (true, true, _) => 4.0,
    };
    let (core, raw) = plastic_laws(material, infill);
    let mut params = vec![kind];
    params.extend(part_d(material[0], material[1], layered).as_flattened());
    params.extend(
        core_material(material[0], material[1], infill, material[6], layered).as_flattened(),
    );
    for law in [raw, core] {
        params.extend([law.young, law.poisson, law.yield_stress, law.hardening]);
    }
    std::array::from_fn(|index| params[index] as f32)
}

#[allow(clippy::too_many_arguments)]
fn scatter_solid<const N: usize, const Q: usize, const D: usize, T: Sync>(
    cells: &[[u32; N]],
    colors: &[Vec<u32>],
    elements: &[SolidNonlinear<Q, D, T>],
    tangent: impl Fn(usize, usize, usize) -> f64 + Sync,
    row_offsets: &[usize],
    columns: &[usize],
    matrix_values: ColoredPtr<[[f64; 3]; 3]>,
    internal_force: ColoredPtr<f64>,
) {
    scatter_colored_with_chunk(colors, ELEMENT_CHUNK, |index| {
        let index = index as usize;
        let cell = &cells[index];
        let element = &elements[index];
        for (local_node, &node) in cell.iter().enumerate() {
            for component in 0..3 {
                // SAFETY: `add` checks the bounds. The caller keeps the force alive. A color
                // has no shared nodes and colors run serially, thus no other thread writes
                // this entry.
                unsafe {
                    *internal_force.add(3 * node as usize + component) +=
                        element.internal_force[3 * local_node + component];
                }
            }
        }
        if row_offsets.is_empty() {
            return;
        }
        for (local_row, &row) in cell.iter().enumerate() {
            let row = row as usize;
            let start = row_offsets[row];
            let end = row_offsets[row + 1];
            for (local_column, &column) in cell.iter().enumerate() {
                let column = column as usize;
                let offset = start
                    + columns[start..end]
                        .binary_search(&column)
                        .expect("the matrix pattern has each cell node pair");
                // SAFETY: `add` checks the bounds. The caller keeps the matrix alive. A color
                // has no shared nodes, thus no other thread writes this block.
                let block = unsafe { &mut *matrix_values.add(offset) };
                for (i, block_row) in block.iter_mut().enumerate() {
                    for (j, value) in block_row.iter_mut().enumerate() {
                        *value += tangent(index, 3 * local_row + i, 3 * local_column + j);
                    }
                }
            }
        }
    });
}

const ELEMENT_CHUNK: usize = 8;

type Matrices = Solids<[[f64; 30]; 30], [[f64; 45]; 45], [[f64; 39]; 39]>;
#[cfg(feature = "gpu")]
type MaterialTangents = Solids<[[[f32; 6]; 6]; 4], [[[f32; 6]; 6]; 9], [[[f32; 6]; 6]; 36]>;

type Laws<'l, 'a> = [&'l (dyn Fn(usize) -> SolidLaw<'a> + Sync); 3];

#[allow(clippy::too_many_arguments)]
fn solid_elements<'a, const N: usize, const Q: usize, const D: usize, T>(
    nodes: &[Point],
    displacement: &[f64],
    cells: &[[u32; N]],
    law: &(dyn Fn(usize) -> SolidLaw<'a> + Sync),
    points: &[[f64; 3]; Q],
    weights: &[f64; Q],
    gradients: Gradients<N>,
    geometric: Geometric<N, Q, D>,
) -> Result<Vec<SolidNonlinear<Q, D, T>>, String>
where
    T: ElementTangent<Q, D> + Send + Sync,
{
    let elements: Vec<_> = (0..cells.len()).map(|_| OnceLock::new()).collect();
    for_chunks(cells.len(), ELEMENT_CHUNK, |range| {
        for index in range {
            let cell = &cells[index];
            let reference = cell.map(|node| nodes[node as usize]);
            let local: [f64; D] =
                std::array::from_fn(|i| displacement[3 * cell[i / 3] as usize + i % 3]);
            let element = solid_nonlinear(
                &reference,
                &local,
                law(index),
                points,
                weights,
                gradients,
                geometric,
            )
            .map_err(|error| error.to_string());
            assert!(elements[index].set(element).is_ok());
        }
    });
    elements
        .into_iter()
        .map(|element| element.into_inner().expect("each element is computed once"))
        .collect()
}

struct Solids<T4, T9, T36> {
    tets: Vec<SolidNonlinear<4, 30, T4>>,
    prisms: Vec<SolidNonlinear<9, 45, T9>>,
    pyramids: Vec<SolidNonlinear<36, 39, T36>>,
}

impl<T4, T9, T36> Solids<T4, T9, T36> {
    fn store(self, assembly: &mut NonlinearAssembly) {
        let strains = (self.tets.iter().map(|element| element.max_principal_strain))
            .chain(
                self.prisms
                    .iter()
                    .map(|element| element.max_principal_strain),
            )
            .chain(
                self.pyramids
                    .iter()
                    .map(|element| element.max_principal_strain),
            );
        for strain in strains {
            assembly.max_strain = assembly.max_strain.max(strain.abs());
        }
        assembly.tet_quadrature = self.tets.iter().map(|element| element.quadrature).collect();
        assembly.prism_quadrature = self
            .prisms
            .iter()
            .map(|element| element.quadrature)
            .collect();
        assembly.pyramid_quadrature = (self.pyramids.iter())
            .map(|element| element.quadrature)
            .collect();
        assembly.tet_history = self.tets.iter().map(|element| element.history).collect();
        assembly.prism_history = self.prisms.iter().map(|element| element.history).collect();
        assembly.pyramid_history = self
            .pyramids
            .iter()
            .map(|element| element.history)
            .collect();
    }
}

struct Cells<'m> {
    nodes: &'m [Point],
    tets: &'m [[u32; 10]],
    prisms: &'m [[u32; 15]],
    pyramids: &'m [[u32; 13]],
}

impl Cells<'_> {
    fn solids<T4, T9, T36>(
        &self,
        displacement: &[f64],
        laws: Laws<'_, '_>,
    ) -> Result<Solids<T4, T9, T36>, String>
    where
        T4: ElementTangent<4, 30> + Send + Sync,
        T9: ElementTangent<9, 45> + Send + Sync,
        T36: ElementTangent<36, 39> + Send + Sync,
    {
        Ok(Solids {
            tets: solid_elements(
                self.nodes,
                displacement,
                self.tets,
                laws[0],
                &TET10_POINTS,
                &TET10_WEIGHTS,
                tet10_gradients,
                tet10_geometric_stiffness,
            )?,
            prisms: solid_elements(
                self.nodes,
                displacement,
                self.prisms,
                laws[1],
                &PENTA15_POINTS,
                &PENTA15_WEIGHTS,
                penta15_gradients,
                penta15_geometric_stiffness,
            )?,
            pyramids: solid_elements(
                self.nodes,
                displacement,
                self.pyramids,
                laws[2],
                &PYRA13_POINTS,
                &PYRA13_WEIGHTS,
                pyra13_gradients,
                pyra13_geometric_stiffness,
            )?,
        })
    }

    #[cfg(feature = "gpu")]
    fn scatter_gpu<T4: Sync, T9: Sync, T36: Sync>(
        &self,
        solids: Solids<T4, T9, T36>,
        pattern: &Pattern,
        assembly: &mut NonlinearAssembly,
        gpu: &GpuTangent,
    ) {
        let [tet, prism, pyramid] = [0, 1, 2].map(|kernel| gpu.tangent(kernel));
        self.scatter(
            &solids,
            pattern,
            assembly,
            |index, row, column| f64::from(tet(index, row, column)),
            |index, row, column| f64::from(prism(index, row, column)),
            |index, row, column| f64::from(pyramid(index, row, column)),
        );
        solids.store(assembly);
    }

    #[allow(clippy::too_many_arguments)]
    fn scatter<T4: Sync, T9: Sync, T36: Sync>(
        &self,
        solids: &Solids<T4, T9, T36>,
        pattern: &Pattern,
        assembly: &mut NonlinearAssembly,
        tet: impl Fn(usize, usize, usize) -> f64 + Sync,
        prism: impl Fn(usize, usize, usize) -> f64 + Sync,
        pyramid: impl Fn(usize, usize, usize) -> f64 + Sync,
    ) {
        let row_offsets: &[usize] = if assembly.matrix.values.is_empty() {
            &[]
        } else {
            &assembly.matrix.row_offsets
        };
        let columns = &assembly.matrix.columns;
        let matrix_values = ColoredPtr::from_slice(&mut assembly.matrix.values);
        let internal_force = ColoredPtr::from_slice(&mut assembly.internal_force);
        scatter_solid(
            self.tets,
            &pattern.colors[0],
            &solids.tets,
            tet,
            row_offsets,
            columns,
            matrix_values,
            internal_force,
        );
        scatter_solid(
            self.prisms,
            &pattern.colors[1],
            &solids.prisms,
            prism,
            row_offsets,
            columns,
            matrix_values,
            internal_force,
        );
        scatter_solid(
            self.pyramids,
            &pattern.colors[2],
            &solids.pyramids,
            pyramid,
            row_offsets,
            columns,
            matrix_values,
            internal_force,
        );
    }
}

/// The matrix pattern and element colors of one mesh.
struct Pattern {
    matrix: BsrMatrix,
    colors: [Vec<Vec<u32>>; 3],
}

#[allow(clippy::too_many_arguments)]
async fn assemble_nonlinear<'a>(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    faces: Faces<'_>,
    face_ids: &[u32],
    infill: f64,
    material: [f64; 7],
    layered: Option<Layered>,
    large_rotation: bool,
    large_strain: bool,
    plasticity: bool,
    committed_tet: &'a [[MaterialHistory; 4]],
    committed_prism: &'a [[MaterialHistory; 9]],
    committed_pyramid: &'a [[MaterialHistory; 36]],
    loads: &[Load],
    load_fraction: f64,
    displacement: &[f64],
    pattern: &Pattern,
    gpu: Option<&mut GpuTangent>,
    on_gpu: bool,
) -> Result<NonlinearAssembly, String> {
    let current = deformed_nodes(nodes, displacement);
    let core = core_material(material[0], material[1], infill, material[6], layered);
    let raw_d = part_d(material[0], material[1], layered);
    let core_law = NeoHookean {
        young: core_modulus(material[0], infill, material[6]),
        poisson: material[1],
    };
    let raw_law = NeoHookean {
        young: material[0],
        poisson: material[1],
    };
    let (core_plastic, raw_plastic) = plastic_laws(material, infill);
    let kinematics = if large_strain {
        PlasticKinematics::Multiplicative
    } else if large_rotation {
        PlasticKinematics::GreenLagrange
    } else {
        PlasticKinematics::SmallStrain
    };
    let mut assembly = NonlinearAssembly {
        matrix: BsrMatrix {
            row_offsets: pattern.matrix.row_offsets.clone(),
            columns: pattern.matrix.columns.clone(),
            values: if on_gpu {
                Vec::new()
            } else {
                vec![[[0.0; 3]; 3]; pattern.matrix.columns.len()]
            },
            n: pattern.matrix.n,
        },
        preconditioner_matrix: None,
        internal_force: vec![0.0; displacement.len()],
        tet_quadrature: Vec::new(),
        prism_quadrature: Vec::new(),
        pyramid_quadrature: Vec::new(),
        tet_history: Vec::new(),
        prism_history: Vec::new(),
        pyramid_history: Vec::new(),
        max_strain: 0.0,
    };
    let law = |raw: bool, committed: &'a [MaterialHistory]| {
        if plasticity {
            SolidLaw::Plastic(
                if raw { raw_plastic } else { core_plastic },
                kinematics,
                committed,
            )
        } else if large_strain {
            SolidLaw::NeoHookean(if raw { raw_law } else { core_law })
        } else {
            SolidLaw::Elastic(if raw { raw_d } else { core })
        }
    };
    let laws: Laws<'_, 'a> = [
        &|index| law(crate::fem::is_raw(raw_cells, index), &committed_tet[index]),
        &|index| {
            law(
                crate::fem::is_raw(raw_cells, tets.len() + index),
                &committed_prism[index],
            )
        },
        &|index| {
            law(
                crate::fem::is_raw(raw_cells, tets.len() + prisms.len() + index),
                &committed_pyramid[index],
            )
        },
    ];
    let cells = Cells {
        nodes,
        tets,
        prisms,
        pyramids,
    };
    match gpu {
        None => {
            let solids: Matrices = cells.solids(displacement, laws)?;
            cells.scatter(
                &solids,
                pattern,
                &mut assembly,
                |index, row, column| solids.tets[index].tangent[row][column],
                |index, row, column| solids.prisms[index].tangent[row][column],
                |index, row, column| solids.pyramids[index].tangent[row][column],
            );
            solids.store(&mut assembly);
        }
        #[cfg(feature = "gpu")]
        Some(gpu) => {
            if gpu.mixed() {
                let solids: MaterialTangents = cells.solids(displacement, laws)?;
                gpu.upload_points(0, &solids.tets);
                gpu.upload_points(1, &solids.prisms);
                gpu.upload_points(2, &solids.pyramids);
                gpu.submit(false);
                gpu.read().await?;
                cells.scatter_gpu(solids, pattern, &mut assembly, gpu);
            } else {
                gpu.upload_displacement(displacement);
                gpu.submit(on_gpu);
                let solids = crate::util::par::phase("internal force", || {
                    cells.solids::<(), (), ()>(displacement, laws)
                })?;
                if !on_gpu {
                    gpu.read().await?;
                }
                crate::util::par::phase("internal force scatter", || {
                    cells.scatter_gpu(solids, pattern, &mut assembly, gpu)
                });
            }
        }
        #[cfg(not(feature = "gpu"))]
        Some(gpu) => match *gpu {},
    }
    for load in loads {
        if !large_rotation && !large_strain {
            break;
        }
        let Load::Pressure { faces: selected, p } = load else {
            continue;
        };
        for (face, &id) in faces.iter().zip(face_ids) {
            if !selected.contains(&id) {
                continue;
            }
            let positions: Vec<Point> = face.iter().map(|&node| current[node as usize]).collect();
            let tangent = follower_pressure_face_tangent(&positions, *p, load_fraction);
            let preconditioner = assembly
                .preconditioner_matrix
                .get_or_insert_with(|| BsrMatrix {
                    row_offsets: assembly.matrix.row_offsets.clone(),
                    columns: assembly.matrix.columns.clone(),
                    values: assembly.matrix.values.clone(),
                    n: assembly.matrix.n,
                });
            add_element_serial(&mut assembly.matrix, face, |row, column| {
                -tangent[row][column]
            });
            let _ = preconditioner;
        }
    }
    for load in loads {
        if !large_rotation && !large_strain {
            break;
        }
        let Load::Moment { faces: selected, m } = load else {
            continue;
        };
        let forces = moment_face_forces(
            nodes,
            &current,
            faces,
            face_ids,
            selected,
            *m,
            load_fraction,
        );
        for (index, force) in forces {
            let face = &faces[index];
            let reference: Vec<Point> = face.iter().map(|&node| nodes[node as usize]).collect();
            let positions: Vec<Point> = face.iter().map(|&node| current[node as usize]).collect();
            let tangent = moment_face_tangent(&reference, &positions, &force);
            let preconditioner = assembly
                .preconditioner_matrix
                .get_or_insert_with(|| BsrMatrix {
                    row_offsets: assembly.matrix.row_offsets.clone(),
                    columns: assembly.matrix.columns.clone(),
                    values: assembly.matrix.values.clone(),
                    n: assembly.matrix.n,
                });
            add_element_serial(&mut assembly.matrix, face, |row, column| {
                -tangent[row][column]
            });
            add_element_serial(preconditioner, face, |row, column| {
                -0.5 * (tangent[row][column] + tangent[column][row])
            });
        }
    }
    Ok(assembly)
}

#[allow(clippy::too_many_arguments)]
pub fn solve_nonlinear(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    infill: f64,
    material: [f64; 7],
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    large_rotation: bool,
    large_strain: bool,
    plasticity: bool,
    progress: &mut dyn FnMut(&str, usize, f64, f64) -> bool,
) -> Result<NonlinearSolution, String> {
    solve_nonlinear_mixed(
        nodes,
        tets,
        &[],
        &[],
        &vec![false; tets.len()],
        faces,
        face_ids,
        locks,
        geometry,
        infill,
        material,
        None,
        gravity,
        supports,
        loads,
        large_rotation,
        large_strain,
        plasticity,
        progress,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn solve_nonlinear_mixed(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    infill: f64,
    material: [f64; 7],
    layered: Option<Layered>,
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    large_rotation: bool,
    large_strain: bool,
    plasticity: bool,
    progress: &mut dyn FnMut(&str, usize, f64, f64) -> bool,
) -> Result<NonlinearSolution, String> {
    solve_nonlinear_external(
        nodes,
        tets,
        prisms,
        pyramids,
        raw_cells,
        faces,
        face_ids,
        locks,
        geometry,
        infill,
        material,
        layered,
        gravity,
        supports,
        loads,
        &[],
        large_rotation,
        large_strain,
        plasticity,
        false,
        progress,
        &mut |_, _, _| {},
    )
}

/// `solve_nonlinear_mixed` with a dead load vector `external` added to the loads. `on_step` gets
/// the load fraction, the solution and the Newton iterations of each converged load step, also of
/// the nonlinear unload steps. With `arc_length`, the load fraction follows the load path through
/// limit points: it can go down and up again.
#[allow(clippy::too_many_arguments)]
pub fn solve_nonlinear_external(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    infill: f64,
    material: [f64; 7],
    layered: Option<Layered>,
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    external: &[f64],
    large_rotation: bool,
    large_strain: bool,
    plasticity: bool,
    arc_length: bool,
    progress: &mut dyn FnMut(&str, usize, f64, f64) -> bool,
    on_step: &mut dyn FnMut(f64, &NonlinearSolution, usize),
) -> Result<NonlinearSolution, String> {
    crate::util::par::block_on(solve_nonlinear_device(
        nodes,
        tets,
        prisms,
        pyramids,
        raw_cells,
        faces,
        face_ids,
        locks,
        geometry,
        infill,
        material,
        layered,
        gravity,
        supports,
        loads,
        external,
        large_rotation,
        large_strain,
        plasticity,
        arc_length,
        true,
        progress,
        on_step,
        TangentDevice::Cpu,
    ))
}

/// The fixed data of one nonlinear solve.
struct NonlinearProblem<'a> {
    nodes: &'a [Point],
    tets: &'a [[u32; 10]],
    prisms: &'a [[u32; 15]],
    pyramids: &'a [[u32; 13]],
    raw_cells: &'a [bool],
    faces: Faces<'a>,
    face_ids: &'a [u32],
    locks: &'a [Lock],
    geometry: Option<&'a Geometry>,
    infill: f64,
    material: [f64; 7],
    layered: Option<Layered>,
    loads: &'a [Load],
    large_rotation: bool,
    large_strain: bool,
    plasticity: bool,
    /// Follow the load path through limit points with arc-length control.
    arc_length: bool,
    /// With plasticity, unload to zero load for the permanent deformation.
    unload: bool,
    supports: Supports,
    support_faces: (Vec<[u32; 6]>, Vec<[u32; 8]>),
    support_face_ids: Vec<u32>,
    pattern: Pattern,
    /// The dead load at the full load. With small deformation, it includes the follower loads.
    dead: Vec<f64>,
    displacement_tolerance: f64,
    full_load_norm: f64,
}

impl NonlinearProblem<'_> {
    fn set_loads(&mut self, gravity: [f64; 3], external: &[f64]) {
        let mut dead = mixed_dead_load_vector(
            self.nodes,
            self.tets,
            self.prisms,
            self.pyramids,
            self.raw_cells,
            self.faces,
            self.face_ids,
            self.locks,
            self.geometry,
            1.0,
            self.material[2],
            self.infill,
            gravity,
            self.loads,
        );
        for (value, external) in dead.iter_mut().zip(external) {
            *value += external;
        }
        let diagonal = {
            let mut low = [f64::INFINITY; 3];
            let mut high = [f64::NEG_INFINITY; 3];
            for position in self.nodes {
                for component in 0..3 {
                    low[component] = low[component].min(position[component]);
                    high[component] = high[component].max(position[component]);
                }
            }
            (0..3)
                .map(|component| (high[component] - low[component]).powi(2))
                .sum::<f64>()
                .sqrt()
        };
        self.displacement_tolerance =
            if self.plasticity { 1e-5 } else { 1e-6 } * diagonal.max(f64::MIN_POSITIVE);
        let (full_pressure, full_moment) = (
            follower_pressure_vector(self.nodes, self.faces, self.face_ids, self.loads, 1.0),
            follower_moment_vector(
                self.nodes,
                self.nodes,
                self.faces,
                self.face_ids,
                self.loads,
                1.0,
            ),
        );
        self.full_load_norm = dead
            .iter()
            .enumerate()
            .map(|(index, dead)| {
                let external = dead
                    + full_pressure.get(index).copied().unwrap_or(0.0)
                    + full_moment.get(index).copied().unwrap_or(0.0);
                external * external
            })
            .sum::<f64>()
            .sqrt();
        if !self.large_rotation && !self.large_strain {
            for ((value, pressure), moment) in dead.iter_mut().zip(full_pressure).zip(full_moment) {
                *value += pressure + moment;
            }
        }
        self.dead = dead;
    }

    fn deformed_supports(&self, displacement: &[f64]) -> Supports {
        Supports {
            deformed: self
                .nodes
                .iter()
                .enumerate()
                .map(|(node, point)| {
                    std::array::from_fn(|axis| point[axis] + displacement[3 * node + axis])
                })
                .collect(),
            ..self.supports.clone()
        }
    }

    /// Releases the displacements for the unload. The reaction of `loaded` on each item node
    /// becomes a dead load, thus the unload removes it.
    fn release(&mut self, loaded: &NonlinearSolution) {
        if loaded.load_fraction <= 0.0 {
            return;
        }
        let mut reactions = loaded.item_reactions.iter();
        for item in &mut self.supports.displacements {
            for (&node, reaction) in item.nodes.iter().zip(reactions.by_ref()) {
                for axis in 0..3 {
                    self.dead[3 * node as usize + axis] += reaction[axis] / loaded.load_fraction;
                }
            }
            item.nodes.clear();
        }
        self.full_load_norm = self
            .full_load_norm
            .max(pcg::dot(&self.dead, &self.dead).sqrt());
    }

    /// Sets the permanent displacement of `loaded` from a linear unload.
    async fn linear_permanent(
        &self,
        mut loaded: NonlinearSolution,
        stage: &str,
        progress: &mut dyn FnMut(&str, usize, f64, f64) -> bool,
    ) -> NonlinearSolution {
        let matrix = crate::fem::assembly::assemble_mixed(
            self.nodes,
            self.tets,
            self.prisms,
            self.pyramids,
            self.raw_cells,
            self.infill,
            [
                self.material[0],
                self.material[1],
                self.material[2],
                self.material[6],
            ],
            None,
        );
        let external = self
            .dead
            .iter()
            .map(|value| loaded.load_fraction * value)
            .collect::<Vec<_>>();
        let supports = Supports {
            displacements: Vec::new(),
            ..self.supports.clone()
        };
        let linear = crate::fem::analysis::contact::solve_mixed(
            self.nodes,
            self.tets,
            self.prisms,
            self.pyramids,
            Faces::new(&self.support_faces.0, &self.support_faces.1),
            &self.support_face_ids,
            self.locks,
            self.geometry,
            matrix,
            &external,
            &supports,
            &mut |_, iteration, residual, _| {
                let _ = progress(stage, iteration, residual, 1.0);
            },
            crate::solver::pmg::gpu_solver(),
            None,
        )
        .await;
        match linear {
            Ok(linear) => {
                loaded.permanent_displacement = Some(
                    loaded
                        .contact
                        .displacement
                        .iter()
                        .zip(linear.displacement)
                        .map(|(loaded, linear)| loaded - linear)
                        .collect(),
                );
                loaded
            }
            Err(_) => without_permanent(loaded),
        }
    }

    /// The load per load fraction `full_load` less the stiffness times the set displacements, on the
    /// free directions, and the set displacements at the full load.
    fn path_load(
        &self,
        assembly: &NonlinearAssembly,
        pass: &ContactPass<'_>,
        mut full_load: Vec<f64>,
    ) -> (Vec<f64>, Vec<f64>) {
        let prescribed = self.supports.prescribed(self.nodes.len(), 1.0);
        if !self.supports.displacements.is_empty() {
            for (value, stiffness) in full_load
                .iter_mut()
                .zip(assembly.matrix.mat_vec(&prescribed))
            {
                *value -= stiffness;
            }
        }
        pcg::project_in_place(&mut full_load, &pass.projectors);
        pass.couplings.project_in_place(&mut full_load);
        (full_load, prescribed)
    }

    /// Assembles at `displacement` and `load_fraction`. Returns the assembly, the reaction, the
    /// projected residual, the norm of the external load and the external load at the full load.
    async fn residual(
        &self,
        devices: &mut Devices,
        pass: &ContactPass<'_>,
        displacement: &[f64],
        load_fraction: f64,
        on_gpu: bool,
    ) -> Result<(NonlinearAssembly, Vec<f64>, Vec<f64>, f64, Vec<f64>), String> {
        let step = pass.step;
        let current = deformed_nodes(self.nodes, displacement);
        #[cfg(feature = "gpu")]
        let scope = crate::gpu::scope(devices.gpu.is_some());
        let assembly = crate::util::par::phase_async(
            "assembly",
            assemble_nonlinear(
                self.nodes,
                self.tets,
                self.prisms,
                self.pyramids,
                self.raw_cells,
                self.faces,
                self.face_ids,
                self.infill,
                self.material,
                self.layered,
                self.large_rotation,
                self.large_strain,
                self.plasticity,
                &step.committed_tet,
                &step.committed_prism,
                &step.committed_pyramid,
                self.loads,
                load_fraction,
                displacement,
                &self.pattern,
                devices.gpu.as_mut(),
                on_gpu,
            ),
        )
        .await;
        #[cfg(feature = "gpu")]
        scope.check().await?;
        let assembly = assembly?;
        let (pressure, moment) = if self.large_rotation || self.large_strain {
            (
                follower_pressure_vector(&current, self.faces, self.face_ids, self.loads, 1.0),
                follower_moment_vector(
                    self.nodes,
                    &current,
                    self.faces,
                    self.face_ids,
                    self.loads,
                    1.0,
                ),
            )
        } else {
            (vec![0.0; displacement.len()], vec![0.0; displacement.len()])
        };
        let mut reaction = assembly.internal_force.clone();
        let mut residual = vec![0.0; displacement.len()];
        let mut external_norm_squared = 0.0_f64;
        let full = (0..residual.len())
            .map(|index| self.dead[index] + pressure[index] + moment[index])
            .collect::<Vec<_>>();
        for index in 0..residual.len() {
            let external = load_fraction * full[index];
            reaction[index] -= external;
            residual[index] = -reaction[index];
            external_norm_squared += external * external;
        }
        if !self.supports.displacements.is_empty() {
            let mut free = reaction.clone();
            pcg::project_in_place(&mut free, &pass.projectors);
            external_norm_squared += reaction
                .iter()
                .zip(&free)
                .map(|(reaction, free)| (reaction - free).powi(2))
                .sum::<f64>();
        }
        pcg::project_in_place(&mut residual, &pass.projectors);
        pass.couplings.project_in_place(&mut residual);
        Ok((
            assembly,
            reaction,
            residual,
            external_norm_squared.sqrt(),
            full,
        ))
    }

    async fn preconditioner<'m>(
        &self,
        assembly: &'m NonlinearAssembly,
        pass: &ContactPass<'_>,
    ) -> Result<Multigrid<'m>, String> {
        let solver_matrix = assembly
            .preconditioner_matrix
            .as_ref()
            .unwrap_or(&assembly.matrix);
        crate::util::par::phase_async(
            "preconditioner",
            Multigrid::new_async(
                solver_matrix,
                self.tets,
                self.prisms,
                self.pyramids,
                &pass.projectors,
                crate::solver::pmg::gpu_solver() && assembly.preconditioner_matrix.is_none(),
            ),
        )
        .await
    }
}

/// Solves the Newton correction on the CPU. A follower load makes the matrix nonsymmetric. After a
/// limit point of the load path, the matrix is not positive definite.
async fn cpu_correction(
    assembly: &NonlinearAssembly,
    residual: &[f64],
    pass: &ContactPass<'_>,
    tolerance: f64,
    preconditioner: &mut Multigrid<'_>,
    progress: &mut dyn FnMut(usize, f64, f64),
) -> Result<Vec<f64>, String> {
    if assembly.preconditioner_matrix.is_some() || pass.step.arc.is_some() {
        crate::util::par::phase("pcg", || {
            pcg::solve_nonsymmetric_with_tolerance(
                &assembly.matrix,
                residual,
                &pass.projectors,
                &pass.couplings,
                tolerance,
                preconditioner,
                progress,
            )
        })
    } else {
        crate::util::par::phase_async(
            "pcg",
            pcg::solve_from_with_tolerance_async(
                &assembly.matrix,
                residual,
                &pass.projectors,
                &pass.couplings,
                &[],
                tolerance,
                None,
                preconditioner,
                progress,
            ),
        )
        .await
    }
}

/// The GPU element tangents and the GPU f32 solver of one nonlinear solve.
struct Devices {
    gpu: Option<GpuTangent>,
    #[cfg(feature = "gpu")]
    system: Option<crate::solver::pmg::GpuSystem>,
}

impl Devices {
    #[cfg(not(feature = "gpu"))]
    async fn new(_: &NonlinearProblem<'_>, tangent: TangentDevice) -> Result<Self, String> {
        match tangent {
            TangentDevice::Cpu => Ok(Self { gpu: None }),
            _ => Err("This build has no GPU support.".to_string()),
        }
    }

    #[cfg(feature = "gpu")]
    async fn new(problem: &NonlinearProblem<'_>, tangent: TangentDevice) -> Result<Self, String> {
        let mut gpu = match tangent {
            TangentDevice::Cpu => None,
            device => Self::tangent(problem, device).await,
        };
        let system = match &mut gpu {
            Some(gpu) if !gpu.mixed() && crate::gpu::f32_solver() => {
                Self::system(problem, gpu).await
            }
            _ => None,
        };
        Ok(Self { gpu, system })
    }

    /// Makes the GPU element tangents. On failure, the tangents fall back to the CPU.
    #[cfg(feature = "gpu")]
    async fn tangent(problem: &NonlinearProblem<'_>, device: TangentDevice) -> Option<GpuTangent> {
        let scope = crate::gpu::scope(true);
        let made = GpuTangent::new(
            problem.nodes,
            problem.tets,
            problem.prisms,
            problem.pyramids,
            problem.raw_cells,
            &gpu_params(
                problem.material,
                problem.infill,
                problem.layered,
                problem.large_rotation,
                problem.large_strain,
                problem.plasticity,
            ),
            problem.plasticity,
            device == TangentDevice::GpuMixed,
        );
        match (made, scope.check().await) {
            (Ok(gpu), Ok(())) => Some(gpu),
            _ => {
                let reason = crate::gpu::report().tangent != "cpu";
                crate::gpu::fall_back(
                    Some("cpu"),
                    None,
                    reason.then_some(crate::gpu::TANGENT_FAILED),
                );
                None
            }
        }
    }

    /// Makes the GPU f32 solver. Without it, the solver falls back to the mixed solver.
    #[cfg(feature = "gpu")]
    async fn system(
        problem: &NonlinearProblem<'_>,
        gpu: &mut GpuTangent,
    ) -> Option<crate::solver::pmg::GpuSystem> {
        let follower = (problem.large_rotation || problem.large_strain)
            && problem
                .loads
                .iter()
                .any(|load| matches!(load, Load::Pressure { .. } | Load::Moment { .. }));
        let reason = if problem.arc_length {
            Some(crate::gpu::ARC_LENGTH)
        } else if follower {
            Some(crate::gpu::FOLLOWER)
        } else if !problem.large_rotation && !problem.large_strain {
            Some(crate::gpu::SMALL_DEFORMATION)
        } else {
            None
        };
        let made = match reason {
            Some(_) => Err(String::new()),
            None => {
                let scope = crate::gpu::scope(true);
                let made = crate::util::par::phase("gpu system", || {
                    gpu.scatter_into(
                        &problem.pattern.matrix,
                        problem.tets,
                        problem.prisms,
                        problem.pyramids,
                        &problem.pattern.colors,
                    )?;
                    Ok::<_, String>(crate::solver::pmg::GpuSystem::new(
                        &problem.pattern.matrix,
                        problem.tets,
                        problem.prisms,
                        problem.pyramids,
                    ))
                });
                scope.check().await.and(made)
            }
        };
        if made.is_err() {
            crate::gpu::fall_back(
                None,
                Some("mixed"),
                Some(reason.unwrap_or(crate::gpu::SYSTEM_FAILED)),
            );
        }
        made.ok()
    }

    /// Solves the Newton correction with the GPU f32 solver, if there is one.
    #[cfg(feature = "gpu")]
    async fn gpu_correction(
        &mut self,
        pass: &ContactPass<'_>,
        residual: &[f64],
        tolerance: f64,
        progress: &mut dyn FnMut(usize, f64, f64),
    ) -> Option<Result<Vec<f64>, String>> {
        let (Some(system), Some(gpu)) = (&mut self.system, &self.gpu) else {
            return None;
        };
        Some(
            system
                .solve(
                    gpu.matrix().expect("the GPU system has a matrix"),
                    &pass.projectors,
                    residual,
                    tolerance.max(1e-5),
                    progress,
                )
                .await
                .map_err(|error| {
                    // An indefinite matrix also stops the CPU PCG.
                    // The load step cut handles it, not a retry.
                    if error == crate::solver::pcg::MOVEMENT_ERROR {
                        error
                    } else {
                        crate::gpu::fail(error)
                    }
                }),
        )
    }
}

/// One attempt of a load step from `base` to `target`.
struct LoadStep {
    stage: String,
    base: f64,
    target: f64,
    /// The load fraction at the start of the unload. `None` while loading.
    unload_start: Option<f64>,
    unload_share: f64,
    newton_limit: usize,
    /// Halve a Newton correction that more than doubles the residual.
    line_search: bool,
    committed_tet: Vec<[MaterialHistory; 4]>,
    committed_prism: Vec<[MaterialHistory; 9]>,
    committed_pyramid: Vec<[MaterialHistory; 36]>,
    /// With arc-length control, the load fraction is an unknown of the step and `target` is
    /// `base`.
    arc: Option<ArcStep>,
}

/// The constraint `|u - start| = length` of an arc-length step.
struct ArcStep {
    length: f64,
    start: Vec<f64>,
    /// The increment of the last step. It selects the direction of the first iteration.
    direction: Vec<f64>,
}

impl ArcStep {
    /// The load fraction change of a Newton iteration with the correction `correction` at the
    /// fixed load and the displacement change `tangent` per load fraction. Of the two roots of the
    /// constraint, it takes the root that keeps the direction of the increment.
    fn load_change(
        &self,
        displacement: &[f64],
        correction: &[f64],
        tangent: &[f64],
    ) -> Result<f64, String> {
        let increment = displacement
            .iter()
            .zip(&self.start)
            .map(|(value, start)| value - start)
            .collect::<Vec<_>>();
        let offset = increment
            .iter()
            .zip(correction)
            .map(|(increment, correction)| increment + correction)
            .collect::<Vec<_>>();
        let a = pcg::dot(tangent, tangent);
        if a.is_nan() || a <= 0.0 {
            return Err("The load does not move the part.".to_string());
        }
        let b = 2.0 * pcg::dot(tangent, &offset);
        let c = pcg::dot(&offset, &offset) - self.length * self.length;
        let root = (b * b - 4.0 * a * c).max(0.0).sqrt();
        let direction = if pcg::dot(&increment, &increment).sqrt() > 1e-3 * self.length {
            pcg::dot(tangent, &increment)
        } else if self.direction.is_empty() {
            1.0
        } else {
            pcg::dot(tangent, &self.direction)
        };
        Ok((-b + direction.signum() * root) / (2.0 * a))
    }
}

impl LoadStep {
    fn overall_progress(&self, load_progress: f64) -> f64 {
        match self.unload_start {
            Some(unload_start) => 1.0 - self.unload_share * load_progress / unload_start,
            None => (1.0 - self.unload_share) * load_progress,
        }
    }
}

/// One Newton solve of a load step with fixed contact constraints.
struct ContactPass<'s> {
    step: &'s LoadStep,
    stage: String,
    projectors: Vec<[[f64; 3]; 3]>,
    couplings: Couplings,
    /// With contact, the step progress at the start and at the end of the pass.
    contact_p: Option<[f64; 2]>,
}

impl ContactPass<'_> {
    fn progress(&self, newton_p: f64) -> f64 {
        let step_p = match self.contact_p {
            Some([previous, current]) => previous + (current - previous) * newton_p,
            None => newton_p,
        };
        let step = self.step;
        step.overall_progress(step.base + (step.target - step.base) * step_p)
    }
}

/// The maximum number of load steps with arc-length control.
const MAX_ARC_STEPS: usize = 200;

/// The load stepping state. The steps go up to the full load. With plasticity, they then go down
/// to zero load for the permanent deformation. With arc-length control, the steps after the first
/// step have a fixed length of the displacement increment, and the load fraction can go down.
struct LoadPath {
    cached: Option<NonlinearSolution>,
    loaded: Option<NonlinearSolution>,
    load_fraction: f64,
    step_size: f64,
    last_increment: Vec<f64>,
    last_step_size: f64,
    step_number: usize,
    cuts: usize,
    permanent: bool,
    permanent_step_size: Option<f64>,
    permanent_steps: usize,
    unload_share: f64,
    arc_length: Option<f64>,
    max_arc_length: f64,
    /// A load step goes from the last arc-length step to the full load.
    finishing: bool,
    /// The largest load fraction before the load goes down.
    peak: f64,
}

impl LoadPath {
    fn next_step(&mut self, problem: &NonlinearProblem) -> LoadStep {
        let arc = self
            .arc_length
            .filter(|_| !self.permanent && !self.finishing)
            .and_then(|length| {
                Some(ArcStep {
                    length,
                    start: self.cached.as_ref()?.contact.displacement.clone(),
                    direction: self.last_increment.clone(),
                })
            });
        let target = if arc.is_some() {
            self.load_fraction
        } else if self.permanent {
            self.permanent_step_size
                .map_or(0.0, |step| (self.load_fraction - step).max(0.0))
        } else {
            (self.load_fraction + self.step_size).min(1.0)
        };
        self.step_number += 1;
        let stage = if self.permanent {
            "Unloading".to_string()
        } else if self.cuts > 0 {
            format!("Step {} (smaller step)", self.step_number)
        } else {
            format!("Step {}", self.step_number)
        };
        let committed = if self.permanent {
            self.loaded.as_ref()
        } else {
            self.cached.as_ref()
        };
        LoadStep {
            stage,
            base: self.load_fraction,
            target,
            unload_start: self.permanent.then(|| {
                self.loaded
                    .as_ref()
                    .map_or(1.0, |loaded| loaded.load_fraction)
            }),
            unload_share: self.unload_share,
            newton_limit: if self.permanent && self.permanent_step_size.is_none() {
                8
            } else {
                40
            },
            line_search: self.permanent
                || (problem.plasticity && self.cached.is_some() && arc.is_none()),
            committed_tet: committed.map_or_else(
                || vec![[MaterialHistory::default(); 4]; problem.tets.len()],
                |solution| solution.tet_history.clone(),
            ),
            committed_prism: committed.map_or_else(
                || vec![[MaterialHistory::default(); 9]; problem.prisms.len()],
                |solution| solution.prism_history.clone(),
            ),
            committed_pyramid: committed.map_or_else(
                || vec![[MaterialHistory::default(); 36]; problem.pyramids.len()],
                |solution| solution.pyramid_history.clone(),
            ),
            arc,
        }
    }

    /// Whether the last increment extrapolates the start of `step`.
    fn extrapolates(&self, step: &LoadStep, extrapolate: bool) -> bool {
        extrapolate
            && self.cached.is_some()
            && !self.permanent
            && step.arc.is_none()
            && self.last_step_size > 0.0
    }

    /// The start displacement of `step`.
    fn initial(&self, step: &LoadStep, nodes: usize, extrapolate: bool) -> Vec<f64> {
        self.cached.as_ref().map_or_else(
            || {
                if self.permanent {
                    self.loaded
                        .as_ref()
                        .expect("the unload starts from the loaded solution")
                        .contact
                        .displacement
                        .clone()
                } else {
                    vec![0.0; 3 * nodes]
                }
            },
            |solution| {
                let mut displacement = solution.contact.displacement.clone();
                if self.extrapolates(step, extrapolate) {
                    let scale = (step.target - step.base) / self.last_step_size;
                    for (value, increment) in displacement.iter_mut().zip(&self.last_increment) {
                        *value += scale * increment;
                    }
                }
                displacement
            },
        )
    }

    fn active(&self) -> Option<(Vec<bool>, Vec<ContactPair>)> {
        self.cached
            .as_ref()
            .or_else(|| {
                self.permanent.then(|| {
                    self.loaded
                        .as_ref()
                        .expect("the unload starts from the loaded solution")
                })
            })
            .map(|solution| {
                (
                    solution.contact.active.clone(),
                    solution.contact.pairs.clone(),
                )
            })
    }
}

fn without_permanent(mut loaded: NonlinearSolution) -> NonlinearSolution {
    loaded.note = Some("The permanent deformation is not available.".to_string());
    loaded
}

type NewtonResult = Result<(NonlinearAssembly, Vec<f64>, Vec<f64>, usize, f64), String>;

struct NonlinearSolver<'a, 'p> {
    problem: NonlinearProblem<'a>,
    devices: Devices,
    progress: &'p mut dyn FnMut(&str, usize, f64, f64) -> bool,
    outer_iterations: u32,
    stopped: bool,
}

impl NonlinearSolver<'_, '_> {
    async fn solve(
        &mut self,
        mut path: LoadPath,
        on_step: &mut dyn FnMut(f64, &NonlinearSolution, usize),
    ) -> Result<NonlinearSolution, String> {
        let problem = &self.problem;
        let linear_unload =
            !problem.large_rotation && !problem.large_strain && !problem.supports.unilateral();
        while path.load_fraction < 1.0 || path.permanent {
            let step = path.next_step(&self.problem);
            self.outer_iterations = 0;
            if (self.progress)(&step.stage, 0, f64::NAN, step.overall_progress(step.base)) {
                if path.permanent {
                    return Ok(without_permanent(
                        path.loaded
                            .take()
                            .expect("the unload starts from the loaded solution"),
                    ));
                }
                let Some(solution) = path.cached.take() else {
                    return Err(
                        "The nonlinear solve was stopped before a load step converged.".to_string(),
                    );
                };
                let note = format!(
                    "The result is at {:.1} % of the load",
                    100.0 * solution.load_fraction
                );
                match self.end_loading(&mut path, solution, Some(note)) {
                    Some(solution) => return Ok(solution),
                    None => continue,
                }
            }
            if path.permanent && linear_unload {
                let loaded = path
                    .loaded
                    .take()
                    .expect("the unload starts from the loaded solution");
                return Ok(self
                    .problem
                    .linear_permanent(loaded, &step.stage, self.progress)
                    .await);
            }
            let outcome = match self.solve_step(&path, &step).await {
                Ok((solution, iterations)) => self
                    .accept(&mut path, &step, solution, iterations, on_step)
                    .map(Ok),
                Err(error) => self.reject(&mut path, &step, error),
            };
            if let Some(result) = outcome {
                return result;
            }
        }
        unreachable!("the load path returns at the full load")
    }

    /// Ends the loading at `solution`. With `unload`, the unload follows and the result is
    /// `None`.
    fn end_loading(
        &mut self,
        path: &mut LoadPath,
        mut solution: NonlinearSolution,
        note: Option<String>,
    ) -> Option<NonlinearSolution> {
        solution.iterations = self.outer_iterations;
        solution.note = note;
        if !self.problem.unload {
            return Some(solution);
        }
        self.problem.release(&solution);
        path.loaded = Some(solution);
        path.cached = None;
        path.permanent = true;
        path.cuts = 0;
        self.stopped = false;
        None
    }

    /// Stores a converged step. Returns the result when the solve ends.
    fn accept(
        &mut self,
        path: &mut LoadPath,
        step: &LoadStep,
        solution: NonlinearSolution,
        iterations: usize,
        on_step: &mut dyn FnMut(f64, &NonlinearSolution, usize),
    ) -> Option<NonlinearSolution> {
        if step.arc.is_some() && solution.load_fraction > 1.0 {
            path.finishing = true;
            path.step_size = 1.0 - path.load_fraction;
            path.step_number -= 1;
            return None;
        }
        if solution.load_fraction >= path.load_fraction && path.peak == path.load_fraction {
            path.peak = solution.load_fraction;
        }
        path.load_fraction = solution.load_fraction;
        path.cuts = 0;
        on_step(path.load_fraction, &solution, iterations);
        if path.permanent {
            if step.target == 0.0 {
                let mut loaded = path
                    .loaded
                    .take()
                    .expect("the unload starts from the loaded solution");
                loaded.permanent_displacement = Some(solution.contact.displacement);
                return Some(loaded);
            }
            path.permanent_steps += 1;
            if path.permanent_steps == 4 {
                return Some(without_permanent(
                    path.loaded
                        .take()
                        .expect("the unload starts from the loaded solution"),
                ));
            }
            path.permanent_step_size = Some(path.load_fraction);
            path.cached = Some(solution);
            return None;
        }
        let remaining = 1.0 - path.load_fraction;
        let step_size = step.target - step.base;
        if let Some(arc) = &step.arc {
            path.arc_length = Some(if iterations < 5 {
                (1.5 * arc.length).min(path.max_arc_length)
            } else {
                arc.length
            });
        }
        path.step_size = if self.problem.plasticity && remaining > 0.0 {
            0.5_f64.min(remaining)
        } else if iterations < 5 && remaining > 0.0 {
            (1.5 * step_size).min(remaining)
        } else {
            step_size.min(remaining)
        };
        if remaining == 0.0 {
            if !self.problem.supports.unilateral() {
                let stage = format!("{}, Newton iteration {iterations}", step.stage);
                let _ = (self.progress)(
                    &stage,
                    iterations,
                    f64::NAN,
                    step.overall_progress(step.target),
                );
            }
            let note = self.problem.arc_length.then(|| {
                if path.peak < 1.0 {
                    format!(
                        "The load went down after {:.1} % and came back to 100 % of the load in {} steps.",
                        100.0 * path.peak,
                        path.step_number
                    )
                } else {
                    format!(
                        "The load path got to 100 % of the load in {} steps.",
                        path.step_number
                    )
                }
            });
            return self.end_loading(path, solution, note);
        }
        if self.problem.arc_length && path.step_number >= MAX_ARC_STEPS {
            let note = format!(
                "The load path stopped after {MAX_ARC_STEPS} steps at {:.1} % of the load.",
                100.0 * path.load_fraction
            );
            return self.end_loading(path, solution, Some(note));
        }
        if self.problem.plasticity
            || self.problem.arc_length
            || !self.problem.supports.displacements.is_empty()
        {
            path.last_increment = solution.contact.displacement.clone();
            if let Some(previous) = &path.cached {
                for (value, previous) in path
                    .last_increment
                    .iter_mut()
                    .zip(&previous.contact.displacement)
                {
                    *value -= previous;
                }
            }
            path.last_step_size = if step.arc.is_some() { 0.0 } else { step_size };
        }
        if self.problem.arc_length && path.arc_length.is_none() && !path.finishing {
            let length = pcg::dot(&path.last_increment, &path.last_increment).sqrt();
            path.arc_length = (length > 0.0).then_some(length);
            path.max_arc_length = 2.0 * length;
        }
        path.cached = Some(solution);
        None
    }

    /// Cuts the step after a failure. Returns the result when the solve ends.
    fn reject(
        &mut self,
        path: &mut LoadPath,
        step: &LoadStep,
        error: String,
    ) -> Option<Result<NonlinearSolution, String>> {
        if path.permanent {
            if self.stopped || path.permanent_steps >= 4 || path.cuts == 2 {
                return Some(Ok(without_permanent(
                    path.loaded
                        .take()
                        .expect("the unload starts from the loaded solution"),
                )));
            }
            if path.permanent_step_size.is_some() {
                path.cuts += 1;
                path.permanent_step_size = Some(0.5 * (path.load_fraction - step.target));
            } else {
                path.permanent_step_size = Some(0.5 * path.load_fraction);
            }
            path.step_number -= 1;
            return None;
        }
        if self.stopped {
            let Some(solution) = path.cached.take() else {
                return Some(Err(error));
            };
            let note = format!(
                "The result is at {:.1} % of the load",
                100.0 * solution.load_fraction
            );
            return self.end_loading(path, solution, Some(note)).map(Ok);
        }
        if path.cuts == 5 {
            let Some(solution) = path.cached.take() else {
                return Some(Err(format!(
                    "The nonlinear solve did not converge at {:.1} % of the load: {error}",
                    100.0 * path.load_fraction
                )));
            };
            let note = if self.problem.arc_length || !self.problem.supports.displacements.is_empty()
            {
                format!(
                    "The solve stopped at {:.1} % of the load. A step of the load path did not converge.",
                    100.0 * solution.load_fraction
                )
            } else {
                format!(
                    "The solve stopped at {:.1} % of the load. The part can snap through or buckle at this load.",
                    100.0 * solution.load_fraction
                )
            };
            return self.end_loading(path, solution, Some(note)).map(Ok);
        }
        path.cuts += 1;
        path.step_number -= 1;
        match &step.arc {
            Some(arc) => path.arc_length = Some(0.5 * arc.length),
            None => path.step_size = 0.5 * (step.target - path.load_fraction),
        }
        None
    }

    /// Solves one load step: Newton solves until the contact active set converges. Returns the
    /// solution and the sum of the Newton iterations.
    async fn solve_step(
        &mut self,
        path: &LoadPath,
        step: &LoadStep,
    ) -> Result<(NonlinearSolution, usize), String> {
        let problem = &self.problem;
        let contact = problem.supports.unilateral();
        #[cfg(feature = "gpu")]
        if let Some(gpu) = &self.devices.gpu {
            gpu.upload_history(
                &step.committed_tet,
                &step.committed_prism,
                &step.committed_pyramid,
            );
        }
        let mut active_set = match path.active() {
            Some((active, pairs)) => ActiveSet::resume(active, pairs),
            None => ActiveSet::new(&problem.support_face_ids, &problem.supports),
        };
        let set_displacements = !problem.supports.displacements.is_empty();
        let extrapolate = problem.plasticity || set_displacements;
        let mut displacement = path.initial(step, problem.nodes.len(), extrapolate);
        let mut load_fraction = step.target;
        let mut set_fraction = if set_displacements
            && step.arc.is_none()
            && !step.line_search
            && !path.extrapolates(step, extrapolate)
        {
            step.base
        } else {
            load_fraction
        };
        let mut newton_iterations = 0;
        let mut initial_changes = None;
        let mut contact_previous_p = 0.0;
        let mut contact_current_p = 0.0;
        for contact_step in 1..=MAX_ACTIVE_SET_STEPS {
            let problem = &self.problem;
            let (projectors, couplings) = crate::util::par::phase("contact constraints", || {
                active_set.constraints(
                    problem.nodes,
                    Faces::new(&problem.support_faces.0, &problem.support_faces.1),
                    &problem.support_face_ids,
                    problem.locks,
                    problem.geometry,
                    &problem.deformed_supports(&displacement),
                )
            });
            pcg::project_in_place(&mut displacement, &projectors);
            for (value, set) in displacement.iter_mut().zip(
                problem
                    .supports
                    .prescribed(problem.nodes.len(), set_fraction),
            ) {
                *value += set;
            }
            let jump = (set_fraction != load_fraction).then(|| {
                problem
                    .supports
                    .prescribed(problem.nodes.len(), load_fraction - set_fraction)
            });
            set_fraction = load_fraction;
            couplings.enforce(&mut displacement);
            let pass = ContactPass {
                step,
                stage: if contact {
                    format!("{}, contact {contact_step}", step.stage)
                } else {
                    step.stage.clone()
                },
                projectors,
                couplings,
                contact_p: contact.then_some([contact_previous_p, contact_current_p]),
            };
            if contact {
                self.outer_iterations = 0;
                if (self.progress)(&pass.stage, 0, f64::NAN, pass.progress(0.0)) {
                    self.stopped = true;
                    return Err("The nonlinear solve was stopped.".to_string());
                }
            }
            let (assembly, next_displacement, reaction, iterations, next_load_fraction) = self
                .newton_with_fallback(&pass, &displacement, jump.as_deref(), load_fraction)
                .await?;
            newton_iterations += iterations;
            displacement = next_displacement;
            load_fraction = next_load_fraction;
            let problem = &self.problem;
            match crate::util::par::phase("contact update", || {
                active_set.update(
                    problem.nodes,
                    Faces::new(&problem.support_faces.0, &problem.support_faces.1),
                    &problem.support_face_ids,
                    problem.locks,
                    problem.geometry,
                    &problem.deformed_supports(&displacement),
                    &pass.couplings,
                    &displacement,
                    &reaction,
                )
            })? {
                ActiveSetUpdate::Converged {
                    active,
                    nodal,
                    data,
                    gaps,
                    forces,
                    pairs,
                } => {
                    if contact {
                        let _ = (self.progress)(
                            &format!("{}, Newton iteration {iterations}", pass.stage),
                            iterations,
                            f64::NAN,
                            step.overall_progress(step.target),
                        );
                    }
                    let (reactions, support_reactions) = problem.supports.reactions(
                        Faces::new(&problem.support_faces.0, &problem.support_faces.1),
                        &problem.support_face_ids,
                        &nodal,
                        &data.2,
                        &reaction,
                        &pass.projectors,
                    );
                    let solution = NonlinearSolution {
                        item_reactions: problem
                            .supports
                            .node_reactions(&reaction, &pass.projectors),
                        contact: ContactSolution {
                            reactions,
                            support_reactions,
                            displacement,
                            active,
                            gaps,
                            forces,
                            matrix: assembly.matrix,
                            projectors: pass.projectors,
                            pairs,
                        },
                        permanent_displacement: None,
                        tet_quadrature: assembly.tet_quadrature,
                        prism_quadrature: assembly.prism_quadrature,
                        pyramid_quadrature: assembly.pyramid_quadrature,
                        tet_history: assembly.tet_history,
                        prism_history: assembly.prism_history,
                        pyramid_history: assembly.pyramid_history,
                        load_fraction,
                        max_strain: assembly.max_strain,
                        note: None,
                        iterations: self.outer_iterations,
                    };
                    return Ok((solution, newton_iterations));
                }
                ActiveSetUpdate::Continue { changed } => {
                    if let Some(initial) = initial_changes {
                        contact_previous_p = contact_current_p;
                        contact_current_p =
                            log_progress(initial as f64 + 1.0, changed as f64 + 1.0, 1.0);
                    } else {
                        initial_changes = Some(changed);
                    }
                }
            }
        }
        Err("The contact did not converge.".to_string())
    }

    /// Runs Newton. After a GPU failure, Newton runs again on the next device.
    #[cfg_attr(not(feature = "gpu"), allow(clippy::never_loop))]
    async fn newton_with_fallback(
        &mut self,
        pass: &ContactPass<'_>,
        displacement: &[f64],
        jump: Option<&[f64]>,
        load_fraction: f64,
    ) -> NewtonResult {
        #[cfg(feature = "gpu")]
        let mut f32_failed = None;
        loop {
            #[cfg(feature = "gpu")]
            let on_gpu = {
                crate::gpu::take_failure();
                let f32_solver = self.devices.system.is_some() && f32_failed.is_none();
                if f32_solver && !pass.couplings.is_empty() {
                    crate::gpu::fall_back(None, Some("mixed"), Some(crate::gpu::TIED));
                }
                f32_solver && pass.couplings.is_empty()
            };
            #[cfg(not(feature = "gpu"))]
            let on_gpu = false;
            let attempt = self
                .newton(pass, displacement, jump, load_fraction, on_gpu)
                .await;
            #[cfg(feature = "gpu")]
            match (&attempt, f32_failed) {
                (Err(_), _) if crate::gpu::take_failure() => {
                    let report = crate::gpu::report();
                    if crate::gpu::degrade(on_gpu) {
                        f32_failed = Some(report);
                    } else {
                        self.devices.gpu = None;
                        self.devices.system = None;
                    }
                    continue;
                }
                (Err(_), Some(report)) => crate::gpu::restore(report),
                (Ok(_), Some(_)) => self.devices.system = None,
                _ => {}
            }
            return attempt;
        }
    }

    async fn newton(
        &mut self,
        pass: &ContactPass<'_>,
        start: &[f64],
        jump: Option<&[f64]>,
        mut load_fraction: f64,
        on_gpu: bool,
    ) -> NewtonResult {
        let step = pass.step;
        let mut displacement = start.to_vec();
        let mut last_load_fraction = load_fraction;
        let mut last_change = 0.0;
        let mut initial_residual = None;
        let mut correction_norm = f64::INFINITY;
        let mut newton_previous_p = 0.0;
        let mut last_displacement = Vec::new();
        let mut last_correction = Vec::new();
        let mut last_residual_norm = 0.0;
        let mut backtracks = 0;
        for iteration in 0..=step.newton_limit {
            let jump = jump.filter(|_| iteration == 0);
            let (assembly, reaction, mut residual, external_norm, full_load) = self
                .problem
                .residual(
                    &mut self.devices,
                    pass,
                    &displacement,
                    load_fraction,
                    on_gpu && jump.is_none(),
                )
                .await?;
            if let Some(jump) = jump {
                for (value, stiffness) in residual.iter_mut().zip(assembly.matrix.mat_vec(jump)) {
                    *value -= stiffness;
                }
                pcg::project_in_place(&mut residual, &pass.projectors);
                pass.couplings.project_in_place(&mut residual);
            }
            let residual_norm = pcg::dot(&residual, &residual).sqrt();
            let residual_ratio = if external_norm > 0.0 {
                residual_norm / external_norm
            } else {
                residual_norm
            };
            let tolerance_norm = if load_fraction == 0.0 || step.arc.is_some() {
                self.problem.full_load_norm.max(external_norm)
            } else {
                external_norm
            };
            let newton_tolerance = self
                .problem
                .supports
                .newton_tolerance
                .unwrap_or(if self.problem.plasticity { 1e-5 } else { 1e-6 })
                * tolerance_norm;
            if residual_norm <= newton_tolerance
                && correction_norm <= self.problem.displacement_tolerance
            {
                let newton_stage = format!("{}, Newton iteration {iteration}", pass.stage);
                let _ =
                    (self.progress)(&newton_stage, iteration, residual_ratio, pass.progress(1.0));
                return Ok((assembly, displacement, reaction, iteration, load_fraction));
            }
            if iteration == step.newton_limit {
                return Err(format!(
                    "Newton did not converge in {} iterations.",
                    step.newton_limit
                ));
            }
            if step.line_search
                && !last_correction.is_empty()
                && residual_norm > 2.0 * last_residual_norm
            {
                if backtracks == 16 {
                    return Err("The Newton line search did not converge.".to_string());
                }
                displacement.copy_from_slice(&last_displacement);
                for (value, correction) in displacement.iter_mut().zip(&mut last_correction) {
                    *correction *= 0.5;
                    *value += *correction;
                }
                last_change *= 0.5;
                load_fraction = last_load_fraction + last_change;
                backtracks += 1;
                continue;
            }
            let first_residual = if iteration == 0
                && (jump.is_some()
                    || (step.arc.is_some() && !self.problem.supports.displacements.is_empty()))
            {
                residual_norm
            } else {
                *initial_residual.get_or_insert(residual_norm)
            };
            let newton_current_p =
                log_progress(first_residual, residual_norm, newton_tolerance).min(1.0 - 1e-12);
            let newton_iteration = iteration + 1;
            let newton_stage = format!("{}, Newton iteration {newton_iteration}", pass.stage);
            self.outer_iterations = newton_iteration as u32;
            if (self.progress)(
                &newton_stage,
                newton_iteration,
                residual_ratio,
                pass.progress(newton_previous_p),
            ) {
                self.stopped = true;
                return Err("The nonlinear solve was stopped.".to_string());
            }
            let tolerance = if jump.is_some() || residual_norm == 0.0 || first_residual == 0.0 {
                1e-8
            } else {
                (residual_norm / first_residual).sqrt().min(0.1)
            };
            let tolerance = tolerance.max(1e-8);
            let progress = &mut *self.progress;
            let mut correction_progress = |iteration, residual, p| {
                let newton_p = newton_previous_p + (newton_current_p - newton_previous_p) * p;
                let _ = progress(&newton_stage, iteration, residual, pass.progress(newton_p));
            };
            #[cfg(feature = "gpu")]
            let scope = crate::gpu::scope(on_gpu || crate::solver::pmg::gpu_solver());
            #[cfg(feature = "gpu")]
            let gpu_correction = if on_gpu {
                if let (Some(gpu), Some(_)) = (&mut self.devices.gpu, jump) {
                    gpu.submit(true);
                }
                self.devices
                    .gpu_correction(pass, &residual, tolerance, &mut correction_progress)
                    .await
            } else {
                None
            };
            #[cfg(not(feature = "gpu"))]
            let gpu_correction = None;
            let (correction, tangent) = match gpu_correction {
                Some(correction) => (correction, None),
                None => {
                    let mut preconditioner = self.problem.preconditioner(&assembly, pass).await?;
                    let correction = cpu_correction(
                        &assembly,
                        &residual,
                        pass,
                        tolerance,
                        &mut preconditioner,
                        &mut correction_progress,
                    )
                    .await;
                    let tangent = match &step.arc {
                        Some(_) if correction.is_ok() => {
                            let (load, prescribed) =
                                self.problem.path_load(&assembly, pass, full_load);
                            Some(
                                cpu_correction(
                                    &assembly,
                                    &load,
                                    pass,
                                    if self.problem.supports.displacements.is_empty() {
                                        tolerance
                                    } else {
                                        1e-8
                                    },
                                    &mut preconditioner,
                                    &mut |_, _, _| {},
                                )
                                .await
                                .map(|mut tangent| {
                                    for (value, prescribed) in tangent.iter_mut().zip(prescribed) {
                                        *value += prescribed;
                                    }
                                    tangent
                                }),
                            )
                        }
                        _ => None,
                    };
                    (correction, tangent)
                }
            };
            #[cfg(feature = "gpu")]
            scope.check().await?;
            let mut correction = correction?;
            for (value, jump) in correction.iter_mut().zip(jump.unwrap_or_default()) {
                *value += jump;
            }
            let change = match &step.arc {
                Some(arc) => {
                    let tangent = tangent.ok_or("The load path needs the CPU linear solve.")??;
                    let change = arc.load_change(&displacement, &correction, &tangent)?;
                    for (value, tangent) in correction.iter_mut().zip(tangent) {
                        *value += change * tangent;
                    }
                    change
                }
                None => 0.0,
            };
            newton_previous_p = newton_current_p;
            correction_norm = pcg::dot(&correction, &correction).sqrt();
            if !correction_norm.is_finite() {
                return Err("The displacement correction is not finite.".to_string());
            }
            if self.problem.plasticity {
                last_displacement.clone_from(&displacement);
                last_correction.clone_from(&correction);
                last_residual_norm = residual_norm;
                last_load_fraction = load_fraction;
                last_change = change;
                backtracks = 0;
            }
            for (value, correction) in displacement.iter_mut().zip(correction) {
                *value += correction;
            }
            load_fraction += change;
        }
        unreachable!("the Newton loop returns")
    }
}

/// `solve_nonlinear_external` with the element tangents on `tangent`. Without `unload`, the solve
/// with plasticity ends at the loaded result, with no permanent deformation. With a GPU device, call
/// [`crate::gpu::init`] on the same thread first. In the browser, await the result.
#[allow(clippy::too_many_arguments)]
pub async fn solve_nonlinear_device(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    infill: f64,
    material: [f64; 7],
    layered: Option<Layered>,
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    external: &[f64],
    large_rotation: bool,
    large_strain: bool,
    plasticity: bool,
    arc_length: bool,
    unload: bool,
    progress: &mut dyn FnMut(&str, usize, f64, f64) -> bool,
    on_step: &mut dyn FnMut(f64, &NonlinearSolution, usize),
    tangent: TangentDevice,
) -> Result<NonlinearSolution, String> {
    let (supports, tri6, quad8, support_face_ids) =
        resolve(nodes, faces, face_ids, locks, geometry, supports);
    let mut problem = NonlinearProblem {
        nodes,
        tets,
        prisms,
        pyramids,
        raw_cells,
        faces,
        face_ids,
        locks,
        geometry,
        infill,
        material,
        layered,
        loads,
        large_rotation,
        large_strain,
        plasticity,
        arc_length,
        unload: plasticity && unload,
        supports,
        support_faces: (tri6, quad8),
        support_face_ids,
        pattern: Pattern {
            matrix: BsrMatrix::mixed_pattern(nodes.len(), tets, prisms, pyramids),
            colors: [
                color_elements(tets),
                color_elements(prisms),
                color_elements(pyramids),
            ],
        },
        dead: Vec::new(),
        displacement_tolerance: 0.0,
        full_load_norm: 0.0,
    };
    let devices = Devices::new(&problem, tangent).await?;
    problem.set_loads(gravity, external);
    // The nonlinear unload takes about as long as the loading.
    let unload_share =
        if problem.unload && (large_rotation || large_strain || problem.supports.unilateral()) {
            0.5
        } else {
            0.0
        };
    let mut maximum_progress = 0.0_f64;
    let progress = &mut |stage: &str, iteration: usize, residual: f64, p: f64| {
        maximum_progress = maximum_progress.max(p);
        progress(stage, iteration, residual, maximum_progress)
    };
    let path = LoadPath {
        cached: None,
        loaded: None,
        load_fraction: 0.0,
        step_size: 0.2,
        last_increment: Vec::new(),
        last_step_size: 0.0,
        step_number: 0,
        cuts: 0,
        permanent: false,
        permanent_step_size: None,
        permanent_steps: 0,
        unload_share,
        arc_length: None,
        max_arc_length: 0.0,
        finishing: false,
        peak: 0.0,
    };
    NonlinearSolver {
        problem,
        devices,
        progress,
        outer_iterations: 0,
        stopped: false,
    }
    .solve(path, on_step)
    .await
}

#[cfg(all(test, feature = "gpu"))]
#[path = "nonlinear_gpu_tests.rs"]
mod gpu_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fem::analysis::elastic::isotropic_d;

    const ROTATION: [[f64; 3]; 3] = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];

    fn prism() -> [Point; 15] {
        let outer = [[0.1, -0.2, 0.3], [0.0, 1.4, 0.5], [1.7, 0.1, 0.0]];
        let inner = outer.map(|point| [point[0] + 0.08, point[1] - 0.04, point[2] + 0.35]);
        let mut positions = [[0.0; 3]; 15];
        for face in 0..2 {
            let corners = if face == 0 { outer } else { inner };
            for i in 0..3 {
                positions[i + 3 * face] = corners[i];
                positions[i + 6 + 3 * face] = std::array::from_fn(|component| {
                    0.5 * (corners[i][component] + corners[(i + 1) % 3][component])
                });
            }
        }
        for i in 0..3 {
            positions[i + 12] =
                std::array::from_fn(|component| 0.5 * (outer[i][component] + inner[i][component]));
        }
        positions
    }

    fn displacement<const D: usize>(positions: &[Point], deformation: [[f64; 3]; 3]) -> [f64; D] {
        std::array::from_fn(|index| {
            let node = index / 3;
            let component = index % 3;
            (0..3)
                .map(|j| deformation[component][j] * positions[node][j])
                .sum::<f64>()
                - positions[node][component]
        })
    }

    #[test]
    fn penta15_ninety_degree_rotation_has_no_stress_or_internal_force() {
        let positions = prism();
        let displacement = displacement::<45>(&positions, ROTATION);
        for result in [
            penta15_nonlinear(&positions, &displacement, &isotropic_d(2100.0, 0.28)).unwrap(),
            penta15_large_strain(
                &positions,
                &displacement,
                NeoHookean {
                    young: 2100.0,
                    poisson: 0.28,
                },
            )
            .unwrap(),
        ] {
            assert!(result.internal_force.iter().all(|value| value.abs() < 1e-9));
            assert!(result.max_principal_strain.abs() < 1e-12);
            for state in result.quadrature {
                assert!(
                    state
                        .second_piola
                        .concat()
                        .iter()
                        .all(|value| value.abs() < 1e-9)
                );
                assert!(state.cauchy.concat().iter().all(|value| value.abs() < 1e-9));
            }
        }
    }

    fn check_tangent<const Q: usize, const D: usize>(
        initial: [f64; D],
        evaluate: impl Fn(&[f64; D]) -> SolidNonlinear<Q, D>,
    ) {
        let result = evaluate(&initial);
        let scale = result
            .tangent
            .iter()
            .flatten()
            .fold(0.0_f64, |maximum, value| maximum.max(value.abs()));
        let step = 1e-6;
        let mut worst = 0.0_f64;
        for column in 0..D {
            let mut plus = initial;
            let mut minus = initial;
            plus[column] += step;
            minus[column] -= step;
            let f_plus = evaluate(&plus).internal_force;
            let f_minus = evaluate(&minus).internal_force;
            for row in 0..D {
                let numerical = (f_plus[row] - f_minus[row]) / (2.0 * step);
                worst = worst.max((result.tangent[row][column] - numerical).abs() / scale);
            }
        }
        assert!(worst < 2e-5, "relative tangent error = {worst}");
    }

    #[test]
    fn penta15_tangents_match_finite_differences_for_each_material_law() {
        let positions = prism();
        let deformation = [
            [1.025, -0.018, 0.012],
            [0.025, 0.985, -0.014],
            [-0.009, 0.022, 1.03],
        ];
        let mut displacement = displacement::<45>(&positions, deformation);
        for (index, value) in displacement.iter_mut().enumerate() {
            *value += 0.0002 * ((17 * index + 3) % 11) as f64;
        }
        check_tangent(displacement, |u| {
            penta15_nonlinear(&positions, u, &isotropic_d(2100.0, 0.28)).unwrap()
        });
        check_tangent(displacement, |u| {
            penta15_large_strain(
                &positions,
                u,
                NeoHookean {
                    young: 2100.0,
                    poisson: 0.28,
                },
            )
            .unwrap()
        });
        for kinematics in [
            PlasticKinematics::SmallStrain,
            PlasticKinematics::GreenLagrange,
            PlasticKinematics::Multiplicative,
        ] {
            check_tangent(displacement, |u| {
                penta15_plastic(
                    &positions,
                    u,
                    ElastoPlastic {
                        young: 2100.0,
                        poisson: 0.28,
                        yield_stress: 2.0,
                        hardening: 80.0,
                    },
                    kinematics,
                    [MaterialHistory::default(); 9],
                )
                .unwrap()
            });
        }
    }

    #[test]
    fn penta15_committed_history_is_restored_without_a_new_plastic_increment() {
        let positions = prism();
        let displacement = displacement::<45>(
            &positions,
            [
                [1.04, 0.01, -0.005],
                [0.005, 0.98, 0.005],
                [0.002, -0.003, 1.01],
            ],
        );
        let law = ElastoPlastic {
            young: 2100.0,
            poisson: 0.28,
            yield_stress: 2.0,
            hardening: 80.0,
        };
        for kinematics in [
            PlasticKinematics::GreenLagrange,
            PlasticKinematics::Multiplicative,
        ] {
            let loaded = penta15_plastic(
                &positions,
                &displacement,
                law,
                kinematics,
                [MaterialHistory::default(); 9],
            )
            .unwrap();
            assert!(
                loaded
                    .history
                    .iter()
                    .any(|history| history.equivalent_plastic_strain > 0.0)
            );
            let restored =
                penta15_plastic(&positions, &displacement, law, kinematics, loaded.history)
                    .unwrap();
            for (actual, expected) in restored.history.iter().zip(loaded.history) {
                for (actual, expected) in actual
                    .plastic_strain
                    .concat()
                    .iter()
                    .zip(expected.plastic_strain.concat())
                {
                    assert!((actual - expected).abs() < 1e-12);
                }
                for (actual, expected) in actual
                    .plastic_inverse_c
                    .concat()
                    .iter()
                    .zip(expected.plastic_inverse_c.concat())
                {
                    assert!((actual - expected).abs() < 1e-12);
                }
                assert!(
                    (actual.equivalent_plastic_strain - expected.equivalent_plastic_strain).abs()
                        < 1e-12
                );
            }
            for (actual, expected) in restored.quadrature.iter().zip(loaded.quadrature) {
                for (actual, expected) in actual
                    .second_piola
                    .concat()
                    .iter()
                    .zip(expected.second_piola.concat())
                {
                    assert!((actual - expected).abs() < 1e-9);
                }
            }
        }
    }

    #[test]
    fn external_dead_load_matches_the_same_face_force() {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.5, 0.0, 0.0],
            [0.5, 0.5, 0.0],
            [0.0, 0.5, 0.0],
            [0.0, 0.0, 0.5],
            [0.5, 0.0, 0.5],
            [0.0, 0.5, 0.5],
        ];
        let tets = [[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]];
        let faces = [[1, 2, 3, 5, 9, 8]];
        let supports = Supports {
            fixed_nodes: vec![0, 1, 2, 4, 5, 6],
            ..Supports::default()
        };
        let material = [2000.0, 0.3, 0.0, 40.0, 0.0, 1.0, 1.0];
        let loads = [Load::Force {
            faces: vec![1],
            f: [20.0, -10.0, 30.0],
        }];
        let external = mixed_dead_load_vector(
            &nodes,
            &tets,
            &[],
            &[],
            &[true],
            Faces::tri6(&faces),
            &[1],
            &[],
            None,
            1.0,
            0.0,
            1.0,
            [0.0; 3],
            &loads,
        );
        let solve = |loads: &[Load], external: &[f64], steps: &mut Vec<f64>| {
            solve_nonlinear_external(
                &nodes,
                &tets,
                &[],
                &[],
                &[true],
                Faces::tri6(&faces),
                &[1],
                &[],
                None,
                1.0,
                material,
                None,
                [0.0; 3],
                &supports,
                loads,
                external,
                true,
                false,
                false,
                false,
                &mut |_, _, _, _| false,
                &mut |fraction, _, _| steps.push(fraction),
            )
            .unwrap()
            .contact
            .displacement
        };
        let mut steps = Vec::new();
        let reference = solve(&loads, &[], &mut Vec::new());
        let displacement = solve(&[], &external, &mut steps);
        assert_eq!(steps.last(), Some(&1.0));
        assert!(steps.windows(2).all(|pair| pair[0] < pair[1]));
        for (value, reference) in displacement.iter().zip(&reference) {
            assert!((value - reference).abs() < 1e-9, "{value} {reference}");
        }
    }
}
