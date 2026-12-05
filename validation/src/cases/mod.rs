pub mod buckling;
pub mod large_rotation;
pub mod large_strain;
pub mod linear;
pub mod plasticity;

use std::time::Instant;

use feather_core::fem::assembly::{BsrMatrix, assemble_mixed};
use feather_core::fem::loads::Load;
use feather_core::fem::nonlinear::solve_nonlinear_external;
use feather_core::fem::supports::{Supports, projectors};
use feather_core::mesh::Point;
use feather_core::solver::pcg::solve_from_with_tolerance;
use feather_core::solver::pmg::Multigrid;

use crate::meshes::{Family, Mesh, Sample};

pub const YOUNG: f64 = 2000.0;
pub const POISSON: f64 = 0.3;
pub const YIELD: f64 = 40.0;
/// Relative residual of the PCG solve. It keeps the solver error below the discretization error
/// of the finest levels.
pub const TOLERANCE: f64 = 1e-10;

pub struct Quantity {
    pub name: &'static str,
    pub reference: f64,
    pub expected_rate: Option<f64>,
}

pub struct Level {
    pub n: usize,
    pub h: f64,
    pub dofs: usize,
    pub cells: usize,
    pub seconds: f64,
    pub iterations: usize,
    pub newton: usize,
    pub steps: usize,
    pub values: Vec<f64>,
    /// Rows of the load-response curve, in the columns of `Case::curve`.
    pub curve: Vec<Vec<f64>>,
}

pub struct Case {
    pub id: &'static str,
    pub physics: &'static str,
    pub title: &'static str,
    pub parameters: Vec<(&'static str, f64)>,
    pub quantities: Vec<Quantity>,
    /// Divisions of the first level. The levels use `n`, `2n`, `4n`, `8n`.
    pub base: usize,
    /// Levels of each family, in the order of `Family::ALL`. The preconditioner joins the prism
    /// and pyramid columns into dense blocks that grow with the mesh, so the finer levels of these
    /// families are out of the time and memory budget.
    pub levels: [usize; 4],
    /// The reason for the missing levels of each family. `None` is the preconditioner limit.
    pub notes: [Option<&'static str>; 4],
    /// Column names of the load-response curve: the load, then the measured values.
    pub curve: &'static [&'static str],
    pub reference_curve: Vec<Vec<f64>>,
    pub run: fn(Family, usize) -> Result<Level, String>,
}

#[derive(Default)]
pub struct Solution {
    pub displacement: Vec<f64>,
    pub iterations: usize,
    pub newton: usize,
    pub steps: usize,
    pub seconds: f64,
    pub curve: Vec<Vec<f64>>,
    pub matrix: Option<BsrMatrix>,
    pub projectors: Vec<[[f64; 3]; 3]>,
}

/// Clamps and sliding faces. A sliding face holds each of its nodes on the plane normal with a
/// one-node face, as a resting point does.
fn constraints(
    mesh: &Mesh,
    fixed: &[u32],
    sliding: &[(u32, Point)],
) -> (Supports, Vec<[u32; 6]>, Vec<u32>) {
    let mut supports = Supports {
        fixed_nodes: fixed.iter().flat_map(|&id| mesh.nodes_on(id)).collect(),
        ..Supports::default()
    };
    let mut faces = Vec::new();
    let mut face_ids = Vec::new();
    for &(id, normal) in sliding {
        for node in mesh.nodes_on(id) {
            faces.push([node; 6]);
            face_ids.push(id);
        }
        supports.rests_on_faces.push(id);
        supports.point_normals.push((id, normal));
    }
    (supports, faces, face_ids)
}

/// The linear solve path of `feather_core::fem::solve_linear_mixed` with a load vector from
/// TRI6 and QUAD8 faces.
pub fn solve(
    mesh: &Mesh,
    fixed: &[u32],
    sliding: &[(u32, Point)],
    f: &[f64],
) -> Result<Solution, String> {
    let started = Instant::now();
    let (supports, faces, face_ids) = constraints(mesh, fixed, sliding);
    let projectors = projectors(&mesh.nodes, &faces, &face_ids, &[], None, &supports);
    let matrix = assemble_mixed(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &vec![true; mesh.tets.len()],
        1.0,
        [YOUNG, POISSON, 0.0, 1.0],
    );
    let mut preconditioner = Multigrid::new_mixed(
        &matrix,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &projectors,
    )?;
    let mut iterations = 0;
    let displacement = solve_from_with_tolerance(
        &matrix,
        f,
        &projectors,
        &[],
        TOLERANCE,
        &mut preconditioner,
        &mut |iteration, _, _| iterations = iteration,
    )?;
    Ok(Solution {
        displacement,
        iterations,
        seconds: started.elapsed().as_secs_f64(),
        matrix: Some(matrix),
        projectors,
        ..Solution::default()
    })
}

pub struct Nonlinear {
    pub large_rotation: bool,
    pub large_strain: bool,
    pub hardening: Option<f64>,
}

/// The nonlinear solve of `feather_core::fem::nonlinear` with the dead load vector `f` and the
/// follower loads on the TRI6 faces of the mesh. Each converged load step adds a curve row: the
/// load fraction times `load`, then the values of `measure`.
#[allow(clippy::too_many_arguments)]
pub fn solve_nonlinear(
    mesh: &Mesh,
    fixed: &[u32],
    sliding: &[(u32, Point)],
    f: &[f64],
    follower: &[Load],
    kind: &Nonlinear,
    load: f64,
    measure: &dyn Fn(&[f64]) -> Vec<f64>,
) -> Result<Solution, String> {
    let started = Instant::now();
    let (supports, mut faces, mut face_ids) = constraints(mesh, fixed, sliding);
    let loaded: Vec<u32> = follower
        .iter()
        .flat_map(|load| match load {
            Load::Pressure { faces, .. } | Load::Moment { faces, .. } => faces.clone(),
            _ => Vec::new(),
        })
        .collect();
    for (face, &id) in mesh.faces.iter().zip(&mesh.face_ids) {
        if loaded.contains(&id) {
            faces.push(
                face.as_slice()
                    .try_into()
                    .map_err(|_| "A follower load needs TRI6 faces.")?,
            );
            face_ids.push(id);
        }
    }
    let (mut stage, mut stage_iterations, mut pcg) = (String::new(), 0, 0);
    let (mut newton, mut steps, mut curve) = (0, 0, Vec::new());
    let result = solve_nonlinear_external(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &vec![true; mesh.tets.len()],
        &faces,
        &face_ids,
        &[],
        None,
        1.0,
        [
            YOUNG,
            POISSON,
            0.0,
            YIELD,
            kind.hardening.unwrap_or(0.0),
            1.0,
            1.0,
        ],
        [0.0; 3],
        &supports,
        follower,
        f,
        kind.large_rotation,
        kind.large_strain,
        kind.hardening.is_some(),
        &mut |name, iteration, _, _| {
            if name != stage {
                pcg += stage_iterations;
                (stage, stage_iterations) = (name.to_string(), 0);
            }
            stage_iterations = stage_iterations.max(iteration);
            false
        },
        &mut |fraction, displacement, iterations| {
            newton += iterations;
            steps += 1;
            curve.push([vec![fraction * load], measure(displacement)].concat());
        },
    )?;
    Ok(Solution {
        displacement: result.contact.displacement,
        iterations: pcg + stage_iterations,
        newton,
        steps,
        seconds: started.elapsed().as_secs_f64(),
        curve,
        ..Solution::default()
    })
}

/// Column `column` of the curve at the load `load`, linear between the converged steps. NaN if no
/// 2 steps hold the load between them.
pub fn at_load(curve: &[Vec<f64>], load: f64, column: usize) -> f64 {
    curve
        .windows(2)
        .find(|pair| pair[0][0] <= load && load <= pair[1][0])
        .map_or(f64::NAN, |pair| {
            let t = (load - pair[0][0]) / (pair[1][0] - pair[0][0]);
            pair[0][column] + t * (pair[1][column] - pair[0][column])
        })
}

pub fn level(mesh: &Mesh, n: usize, solution: &Solution, values: Vec<f64>) -> Level {
    Level {
        n,
        h: (mesh.volume / mesh.cell_count() as f64).cbrt(),
        dofs: 3 * mesh.nodes.len(),
        cells: mesh.cell_count(),
        seconds: solution.seconds,
        iterations: solution.iterations,
        newton: solution.newton,
        steps: solution.steps,
        values,
        curve: solution.curve.clone(),
    }
}

/// Adds the consistent nodal forces of a traction on the faces with this id. The traction is a
/// function of the position and the outward normal.
pub fn add_traction(mesh: &Mesh, id: u32, f: &mut [f64], traction: impl Fn(Point, Point) -> Point) {
    for point in mesh.face_points(id) {
        let t = traction(point.point, point.normal);
        for (value, &node) in point.values.iter().zip(&point.nodes) {
            for i in 0..3 {
                f[3 * node as usize + i] += value * t[i] * point.area;
            }
        }
    }
}

/// The mean on the faces with this id of a function of the position, the outward normal and the
/// displacement.
pub fn surface_mean(
    mesh: &Mesh,
    id: u32,
    displacement: &[f64],
    value: impl Fn(Point, Point, Point) -> f64,
) -> f64 {
    let mut sum = 0.0;
    let mut area = 0.0;
    for point in mesh.face_points(id) {
        let mut u = [0.0; 3];
        for (shape, &node) in point.values.iter().zip(&point.nodes) {
            for (i, component) in u.iter_mut().enumerate() {
                *component += shape * displacement[3 * node as usize + i];
            }
        }
        sum += value(point.point, point.normal, u) * point.area;
        area += point.area;
    }
    sum / area
}

pub fn sample(mesh: &Mesh, displacement: &[f64], point: Point) -> Result<Sample, String> {
    mesh.sample(displacement, point)
        .ok_or_else(|| format!("No cell contains the point {point:?}."))
}

pub fn stress(sample: &Sample) -> [[f64; 3]; 3] {
    let lambda = YOUNG * POISSON / ((1.0 + POISSON) * (1.0 - 2.0 * POISSON));
    let mu = YOUNG / (2.0 * (1.0 + POISSON));
    let h = sample.gradient;
    let trace = h[0][0] + h[1][1] + h[2][2];
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            mu * (h[i][j] + h[j][i]) + if i == j { lambda * trace } else { 0.0 }
        })
    })
}
