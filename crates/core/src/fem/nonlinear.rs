use std::fmt;
use std::sync::OnceLock;

use crate::fem::SkinRegions;
use crate::fem::assembly::BsrMatrix;
use crate::fem::contact::{ActiveSet, ActiveSetUpdate, ContactSolution, MAX_ACTIVE_SET_STEPS};
use crate::fem::elastic::{core_material, core_modulus, core_strength_scale, wall_material};
use crate::fem::element::{det3, tet10_gradients};
use crate::fem::geometric::{
    add_element, tet10_geometric_stiffness, tri6_membrane_geometric_stiffness,
};
use crate::fem::loads::{
    Load, dead_load_vector, follower_moment_vector, follower_pressure_face_tangent,
    follower_pressure_vector, moment_face_tangent,
};
use crate::fem::material::{
    ElastoPlastic, MaterialHistory, NeoHookean, PlasticKinematics, neo_hookean_plane_stress,
    neo_hookean_point, plastic_plane_stress, plastic_point,
};
use crate::fem::membrane::{
    TRI6_MEMBRANE_POINTS, TRI6_MEMBRANE_WEIGHTS, tri6_membrane_self_weight,
};
use crate::fem::quadrature::{TET10_POINTS, TET10_WEIGHTS};
use crate::fem::shape::tri6_derivatives;
use crate::fem::supports::{Supports, project_constraints};
use crate::geometry::{Geometry, cross, dot, sub, unit};
use crate::mesh::{Lock, Point};
use crate::par::{ColoredPtr, color_elements, for_chunks, for_chunks_mut, scatter_colored};
use crate::solver::{log_progress, pcg, pmg::Multigrid};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NonlinearError {
    InvalidReference { point: usize },
    InvalidDeformation { point: usize, determinant: f64 },
    PlaneStress { point: usize },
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
            Self::PlaneStress { point } => write!(
                f,
                "The membrane plane-stress solve did not converge at quadrature point {point}."
            ),
        }
    }
}

impl std::error::Error for NonlinearError {}

#[derive(Clone, Copy, Debug)]
pub struct NonlinearQuadratureState {
    /// For TRI6, the columns are the two in-plane tangents and the current unit normal.
    pub deformation_gradient: [[f64; 3]; 3],
    /// Second Piola-Kirchhoff stress in the global reference frame.
    pub second_piola: [[f64; 3]; 3],
    /// Cauchy stress in the global current frame.
    pub cauchy: [[f64; 3]; 3],
    pub max_principal_strain: f64,
    pub equivalent_plastic_strain: f64,
}

pub struct Tet10Nonlinear {
    pub internal_force: [f64; 30],
    pub tangent: [[f64; 30]; 30],
    pub quadrature: [NonlinearQuadratureState; 4],
    pub history: [MaterialHistory; 4],
    pub max_principal_strain: f64,
}

pub struct Tri6MembraneNonlinear {
    pub internal_force: [f64; 18],
    pub tangent: [[f64; 18]; 18],
    pub quadrature: [NonlinearQuadratureState; 6],
    pub history: [MaterialHistory; 6],
    pub max_principal_strain: f64,
}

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

fn tet10_nonlinear_b(deformation: [[f64; 3]; 3], gradients: [[f64; 3]; 10]) -> [[f64; 30]; 6] {
    let mut b = [[0.0; 30]; 6];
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

pub fn tet10_nonlinear(
    reference: &[Point; 10],
    displacement: &[f64; 30],
    d: &[[f64; 6]; 6],
) -> Result<Tet10Nonlinear, NonlinearError> {
    let mut internal_force = [0.0; 30];
    let mut tangent = [[0.0; 30]; 30];
    let mut quadrature = [NonlinearQuadratureState {
        deformation_gradient: [[0.0; 3]; 3],
        second_piola: [[0.0; 3]; 3],
        cauchy: [[0.0; 3]; 3],
        max_principal_strain: 0.0,
        equivalent_plastic_strain: 0.0,
    }; 4];
    let mut second_piola = [[0.0; 6]; 4];
    let mut max_principal_strain = f64::NEG_INFINITY;

    for (point, (&natural, weight)) in TET10_POINTS.iter().zip(TET10_WEIGHTS).enumerate() {
        let (gradients, det_j) = tet10_gradients(reference, natural);
        if !det_j.is_finite() || det_j <= 0.0 {
            return Err(NonlinearError::InvalidReference { point });
        }
        let mut deformation = [[0.0; 3]; 3];
        for (i, row) in deformation.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                *value = if i == j { 1.0 } else { 0.0 };
                for node in 0..10 {
                    *value += displacement[3 * node + i] * gradients[node][j];
                }
            }
        }
        let determinant = det3(deformation);
        if !determinant.is_finite() || determinant <= 0.0 {
            return Err(NonlinearError::InvalidDeformation { point, determinant });
        }

        let strain = green_strain(deformation);
        let point_max_strain = maximum_absolute_eigenvalue(strain);
        max_principal_strain = max_principal_strain.max(point_max_strain);
        let mut strain = tensor_voigt(strain);
        for value in &mut strain[3..] {
            *value *= 2.0;
        }
        let stress: [f64; 6] = std::array::from_fn(|i| (0..6).map(|j| d[i][j] * strain[j]).sum());
        let b = tet10_nonlinear_b(deformation, gradients);
        let factor = det_j * weight;
        for row in 0..30 {
            internal_force[row] += factor * (0..6).map(|i| b[i][row] * stress[i]).sum::<f64>();
            for column in 0..30 {
                tangent[row][column] += factor
                    * (0..6)
                        .flat_map(|i| (0..6).map(move |j| (i, j)))
                        .map(|(i, j)| b[i][row] * d[i][j] * b[j][column])
                        .sum::<f64>();
            }
        }
        second_piola[point] = stress;
        let stress_tensor = stress_tensor(stress);
        quadrature[point] = NonlinearQuadratureState {
            deformation_gradient: deformation,
            second_piola: stress_tensor,
            cauchy: cauchy_stress(deformation, stress_tensor, determinant),
            max_principal_strain: point_max_strain,
            equivalent_plastic_strain: 0.0,
        };
    }

    let geometric = tet10_geometric_stiffness(reference, &second_piola);
    for row in 0..30 {
        for column in 0..30 {
            tangent[row][column] += geometric[row][column];
        }
    }
    Ok(Tet10Nonlinear {
        internal_force,
        tangent,
        quadrature,
        history: [MaterialHistory::default(); 4],
        max_principal_strain,
    })
}

pub fn tet10_large_strain(
    reference: &[Point; 10],
    displacement: &[f64; 30],
    law: NeoHookean,
) -> Result<Tet10Nonlinear, NonlinearError> {
    let mut internal_force = [0.0; 30];
    let mut tangent = [[0.0; 30]; 30];
    let mut quadrature = [NonlinearQuadratureState {
        deformation_gradient: [[0.0; 3]; 3],
        second_piola: [[0.0; 3]; 3],
        cauchy: [[0.0; 3]; 3],
        max_principal_strain: 0.0,
        equivalent_plastic_strain: 0.0,
    }; 4];
    let mut second_piola = [[0.0; 6]; 4];
    let mut max_principal_strain = f64::NEG_INFINITY;

    for (point, (&natural, weight)) in TET10_POINTS.iter().zip(TET10_WEIGHTS).enumerate() {
        let (gradients, det_j) = tet10_gradients(reference, natural);
        if !det_j.is_finite() || det_j <= 0.0 {
            return Err(NonlinearError::InvalidReference { point });
        }
        let mut deformation = [[0.0; 3]; 3];
        for (i, row) in deformation.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                *value = if i == j { 1.0 } else { 0.0 };
                for node in 0..10 {
                    *value += displacement[3 * node + i] * gradients[node][j];
                }
            }
        }
        let determinant = det3(deformation);
        if !determinant.is_finite() || determinant <= 0.0 {
            return Err(NonlinearError::InvalidDeformation { point, determinant });
        }

        let strain = green_strain(deformation);
        let point_max_strain = maximum_absolute_eigenvalue(strain);
        max_principal_strain = max_principal_strain.max(point_max_strain);
        let response = neo_hookean_point(deformation, law, MaterialHistory::default());
        let stress = tensor_voigt(response.second_piola);
        let b = tet10_nonlinear_b(deformation, gradients);
        let factor = det_j * weight;
        for row in 0..30 {
            internal_force[row] += factor * (0..6).map(|i| b[i][row] * stress[i]).sum::<f64>();
            for column in 0..30 {
                tangent[row][column] += factor
                    * (0..6)
                        .flat_map(|i| (0..6).map(move |j| (i, j)))
                        .map(|(i, j)| b[i][row] * response.tangent[i][j] * b[j][column])
                        .sum::<f64>();
            }
        }
        second_piola[point] = stress;
        quadrature[point] = NonlinearQuadratureState {
            deformation_gradient: deformation,
            second_piola: response.second_piola,
            cauchy: cauchy_stress(deformation, response.second_piola, determinant),
            max_principal_strain: point_max_strain,
            equivalent_plastic_strain: 0.0,
        };
    }

    let geometric = tet10_geometric_stiffness(reference, &second_piola);
    for row in 0..30 {
        for column in 0..30 {
            tangent[row][column] += geometric[row][column];
        }
    }
    Ok(Tet10Nonlinear {
        internal_force,
        tangent,
        quadrature,
        history: [MaterialHistory::default(); 4],
        max_principal_strain,
    })
}

pub fn tet10_plastic(
    reference: &[Point; 10],
    displacement: &[f64; 30],
    law: ElastoPlastic,
    kinematics: PlasticKinematics,
    committed: [MaterialHistory; 4],
) -> Result<Tet10Nonlinear, NonlinearError> {
    let mut internal_force = [0.0; 30];
    let mut tangent = [[0.0; 30]; 30];
    let mut quadrature = [NonlinearQuadratureState {
        deformation_gradient: [[0.0; 3]; 3],
        second_piola: [[0.0; 3]; 3],
        cauchy: [[0.0; 3]; 3],
        max_principal_strain: 0.0,
        equivalent_plastic_strain: 0.0,
    }; 4];
    let mut history = committed;
    let mut second_piola = [[0.0; 6]; 4];
    let mut max_principal_strain = f64::NEG_INFINITY;
    let small = kinematics == PlasticKinematics::SmallStrain;

    for (point, (&natural, weight)) in TET10_POINTS.iter().zip(TET10_WEIGHTS).enumerate() {
        let (gradients, det_j) = tet10_gradients(reference, natural);
        if !det_j.is_finite() || det_j <= 0.0 {
            return Err(NonlinearError::InvalidReference { point });
        }
        let mut deformation = [[0.0; 3]; 3];
        for (i, row) in deformation.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                *value = if i == j { 1.0 } else { 0.0 };
                for node in 0..10 {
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
        let response = plastic_point(deformation, kinematics, law, committed[point]);
        history[point] = response.history;
        let stress = tensor_voigt(response.second_piola);
        let b_deformation = if small { IDENTITY_3 } else { deformation };
        let b = tet10_nonlinear_b(b_deformation, gradients);
        let factor = det_j * weight;
        for row in 0..30 {
            internal_force[row] += factor * (0..6).map(|i| b[i][row] * stress[i]).sum::<f64>();
            for column in 0..30 {
                tangent[row][column] += factor
                    * (0..6)
                        .flat_map(|i| (0..6).map(move |j| (i, j)))
                        .map(|(i, j)| b[i][row] * response.tangent[i][j] * b[j][column])
                        .sum::<f64>();
            }
        }
        second_piola[point] = stress;
        quadrature[point] = NonlinearQuadratureState {
            deformation_gradient: deformation,
            second_piola: response.second_piola,
            cauchy: response
                .kirchhoff
                .map(|row| row.map(|value| value / if small { 1.0 } else { determinant })),
            max_principal_strain: point_max_strain,
            equivalent_plastic_strain: response.history.equivalent_plastic_strain,
        };
    }

    if !small {
        let geometric = tet10_geometric_stiffness(reference, &second_piola);
        for row in 0..30 {
            for column in 0..30 {
                tangent[row][column] += geometric[row][column];
            }
        }
    }
    Ok(Tet10Nonlinear {
        internal_force,
        tangent,
        quadrature,
        history,
        max_principal_strain,
    })
}

const IDENTITY_3: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

struct Tri6Reference {
    gradients: [[f64; 2]; 6],
    tangents: [[f64; 3]; 2],
    frame: [[f64; 3]; 3],
    area: f64,
}

fn tri6_reference(positions: &[Point; 6], natural: [f64; 2]) -> Tri6Reference {
    let derivatives = tri6_derivatives(natural[0], natural[1]);
    let mut tangents = [[0.0; 3]; 2];
    for (position, derivative) in positions.iter().zip(derivatives) {
        for axis in 0..2 {
            for component in 0..3 {
                tangents[axis][component] += position[component] * derivative[axis];
            }
        }
    }
    let normal_vector = cross(tangents[0], tangents[1]);
    let area = dot(normal_vector, normal_vector).sqrt();
    if !area.is_finite() || area <= 0.0 {
        return Tri6Reference {
            gradients: [[0.0; 2]; 6],
            tangents,
            frame: [[0.0; 3]; 3],
            area,
        };
    }
    let e1 = unit(tangents[0]);
    let normal = unit(normal_vector);
    let e2 = cross(normal, e1);
    let frame = [e1, e2, normal];
    let j = [
        [dot(tangents[0], e1), dot(tangents[1], e1)],
        [dot(tangents[0], e2), dot(tangents[1], e2)],
    ];
    let determinant = j[0][0] * j[1][1] - j[0][1] * j[1][0];
    let inverse = [
        [j[1][1] / determinant, -j[0][1] / determinant],
        [-j[1][0] / determinant, j[0][0] / determinant],
    ];
    let gradients = derivatives.map(|derivative| {
        std::array::from_fn(|axis| {
            inverse[0][axis] * derivative[0] + inverse[1][axis] * derivative[1]
        })
    });
    Tri6Reference {
        gradients,
        tangents,
        frame,
        area,
    }
}

fn membrane_stress_tensor(stress: [f64; 3], frame: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let local = [
        [stress[0], stress[2], 0.0],
        [stress[2], stress[1], 0.0],
        [0.0, 0.0, 0.0],
    ];
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            (0..3)
                .flat_map(|a| (0..3).map(move |b| (a, b)))
                .map(|(a, b)| frame[a][i] * local[a][b] * frame[b][j])
                .sum()
        })
    })
}

pub fn tri6_membrane_nonlinear(
    reference: &[Point; 6],
    displacement: &[f64; 18],
    c: &[[f64; 3]; 3],
    thickness: f64,
) -> Result<Tri6MembraneNonlinear, NonlinearError> {
    let mut internal_force = [0.0; 18];
    let mut tangent = [[0.0; 18]; 18];
    let mut quadrature = [NonlinearQuadratureState {
        deformation_gradient: [[0.0; 3]; 3],
        second_piola: [[0.0; 3]; 3],
        cauchy: [[0.0; 3]; 3],
        max_principal_strain: 0.0,
        equivalent_plastic_strain: 0.0,
    }; 6];
    let mut geometric_stresses = [[0.0; 6]; 6];
    let mut max_principal_strain = f64::NEG_INFINITY;

    for (point, (&natural, weight)) in TRI6_MEMBRANE_POINTS
        .iter()
        .zip(TRI6_MEMBRANE_WEIGHTS)
        .enumerate()
    {
        let reference_point = tri6_reference(reference, natural);
        if !reference_point.area.is_finite() || reference_point.area <= 0.0 {
            return Err(NonlinearError::InvalidReference { point });
        }
        let derivatives = tri6_derivatives(natural[0], natural[1]);
        let mut current_tangents = reference_point.tangents;
        for node in 0..6 {
            for axis in 0..2 {
                for component in 0..3 {
                    current_tangents[axis][component] +=
                        displacement[3 * node + component] * derivatives[node][axis];
                }
            }
        }
        let current_area = dot(
            cross(current_tangents[0], current_tangents[1]),
            cross(current_tangents[0], current_tangents[1]),
        )
        .sqrt();
        if !current_area.is_finite() || current_area <= 0.0 {
            return Err(NonlinearError::InvalidDeformation {
                point,
                determinant: current_area / reference_point.area,
            });
        }
        let current_normal = unit(cross(current_tangents[0], current_tangents[1]));
        let [e1, e2, _] = reference_point.frame;
        let mut deformation = [
            [e1[0], e2[0], current_normal[0]],
            [e1[1], e2[1], current_normal[1]],
            [e1[2], e2[2], current_normal[2]],
        ];
        for component in 0..3 {
            for axis in 0..2 {
                for node in 0..6 {
                    deformation[component][axis] +=
                        displacement[3 * node + component] * reference_point.gradients[node][axis];
                }
            }
        }
        let determinant = det3(deformation);
        if !determinant.is_finite() || determinant <= 0.0 {
            return Err(NonlinearError::InvalidDeformation { point, determinant });
        }

        let e00 = 0.5 * ((0..3).map(|i| deformation[i][0].powi(2)).sum::<f64>() - 1.0);
        let e11 = 0.5 * ((0..3).map(|i| deformation[i][1].powi(2)).sum::<f64>() - 1.0);
        let e01 = 0.5
            * (0..3)
                .map(|i| deformation[i][0] * deformation[i][1])
                .sum::<f64>();
        let radius = 0.5 * ((e00 - e11).powi(2) + 4.0 * e01.powi(2)).sqrt();
        let center = 0.5 * (e00 + e11);
        let point_max_strain = (center + radius).abs().max((center - radius).abs());
        max_principal_strain = max_principal_strain.max(point_max_strain);
        let strain = [e00, e11, 2.0 * e01];
        let stress: [f64; 3] = std::array::from_fn(|i| (0..3).map(|j| c[i][j] * strain[j]).sum());
        let mut b = [[0.0; 18]; 3];
        for (node, &[g0, g1]) in reference_point.gradients.iter().enumerate() {
            for (component, deformation_row) in deformation.iter().enumerate() {
                let column = 3 * node + component;
                b[0][column] = deformation_row[0] * g0;
                b[1][column] = deformation_row[1] * g1;
                b[2][column] = deformation_row[0] * g1 + deformation_row[1] * g0;
            }
        }
        let factor = thickness * reference_point.area * weight;
        for row in 0..18 {
            internal_force[row] += factor * (0..3).map(|i| b[i][row] * stress[i]).sum::<f64>();
            for column in 0..18 {
                tangent[row][column] += factor
                    * (0..3)
                        .flat_map(|i| (0..3).map(move |j| (i, j)))
                        .map(|(i, j)| b[i][row] * c[i][j] * b[j][column])
                        .sum::<f64>();
            }
        }
        let global_stress = membrane_stress_tensor(stress, reference_point.frame);
        geometric_stresses[point] = tensor_voigt(global_stress);
        let local_stress = [
            [stress[0], stress[2], 0.0],
            [stress[2], stress[1], 0.0],
            [0.0, 0.0, 0.0],
        ];
        quadrature[point] = NonlinearQuadratureState {
            deformation_gradient: deformation,
            second_piola: global_stress,
            cauchy: cauchy_stress(deformation, local_stress, determinant),
            max_principal_strain: point_max_strain,
            equivalent_plastic_strain: 0.0,
        };
    }

    let geometric = tri6_membrane_geometric_stiffness(reference, &geometric_stresses, thickness);
    for row in 0..18 {
        for column in 0..18 {
            tangent[row][column] += geometric[row][column];
        }
    }
    Ok(Tri6MembraneNonlinear {
        internal_force,
        tangent,
        quadrature,
        history: [MaterialHistory::default(); 6],
        max_principal_strain,
    })
}

pub fn tri6_membrane_large_strain(
    reference: &[Point; 6],
    displacement: &[f64; 18],
    law: NeoHookean,
    thickness: f64,
) -> Result<Tri6MembraneNonlinear, NonlinearError> {
    let mut internal_force = [0.0; 18];
    let mut tangent = [[0.0; 18]; 18];
    let mut quadrature = [NonlinearQuadratureState {
        deformation_gradient: [[0.0; 3]; 3],
        second_piola: [[0.0; 3]; 3],
        cauchy: [[0.0; 3]; 3],
        max_principal_strain: 0.0,
        equivalent_plastic_strain: 0.0,
    }; 6];
    let mut geometric_stresses = [[0.0; 6]; 6];
    let mut max_principal_strain = f64::NEG_INFINITY;

    for (point, (&natural, weight)) in TRI6_MEMBRANE_POINTS
        .iter()
        .zip(TRI6_MEMBRANE_WEIGHTS)
        .enumerate()
    {
        let reference_point = tri6_reference(reference, natural);
        if !reference_point.area.is_finite() || reference_point.area <= 0.0 {
            return Err(NonlinearError::InvalidReference { point });
        }
        let derivatives = tri6_derivatives(natural[0], natural[1]);
        let mut current_tangents = reference_point.tangents;
        for node in 0..6 {
            for axis in 0..2 {
                for component in 0..3 {
                    current_tangents[axis][component] +=
                        displacement[3 * node + component] * derivatives[node][axis];
                }
            }
        }
        let current_normal_vector = cross(current_tangents[0], current_tangents[1]);
        let current_area = dot(current_normal_vector, current_normal_vector).sqrt();
        if !current_area.is_finite() || current_area <= 0.0 {
            return Err(NonlinearError::InvalidDeformation {
                point,
                determinant: current_area / reference_point.area,
            });
        }
        let current_normal = unit(current_normal_vector);
        let [e1, e2, _] = reference_point.frame;
        let mut deformation = [
            [e1[0], e2[0], current_normal[0]],
            [e1[1], e2[1], current_normal[1]],
            [e1[2], e2[2], current_normal[2]],
        ];
        for component in 0..3 {
            for axis in 0..2 {
                for node in 0..6 {
                    deformation[component][axis] +=
                        displacement[3 * node + component] * reference_point.gradients[node][axis];
                }
            }
        }
        let determinant = det3(deformation);
        if !determinant.is_finite() || determinant <= 0.0 {
            return Err(NonlinearError::InvalidDeformation { point, determinant });
        }
        let response = neo_hookean_plane_stress(deformation, law, MaterialHistory::default())
            .map_err(|_| NonlinearError::PlaneStress { point })?;
        deformation = std::array::from_fn(|row| {
            std::array::from_fn(|column| {
                deformation[row][column]
                    * if column == 2 {
                        response.thickness_stretch
                    } else {
                        1.0
                    }
            })
        });
        let determinant = det3(deformation);

        let strain = green_strain(deformation);
        let point_max_strain = maximum_absolute_eigenvalue(strain);
        max_principal_strain = max_principal_strain.max(point_max_strain);
        let local_stress = response.point.second_piola;
        let stress = [local_stress[0][0], local_stress[1][1], local_stress[0][1]];
        let mut b = [[0.0; 18]; 3];
        for (node, &[g0, g1]) in reference_point.gradients.iter().enumerate() {
            for (component, deformation_row) in deformation.iter().enumerate() {
                let column = 3 * node + component;
                b[0][column] = deformation_row[0] * g0;
                b[1][column] = deformation_row[1] * g1;
                b[2][column] = deformation_row[0] * g1 + deformation_row[1] * g0;
            }
        }
        let factor = thickness * reference_point.area * weight;
        for row in 0..18 {
            internal_force[row] += factor * (0..3).map(|i| b[i][row] * stress[i]).sum::<f64>();
            for column in 0..18 {
                tangent[row][column] += factor
                    * (0..3)
                        .flat_map(|i| (0..3).map(move |j| (i, j)))
                        .map(|(i, j)| b[i][row] * response.in_plane_tangent[i][j] * b[j][column])
                        .sum::<f64>();
            }
        }
        let global_stress = membrane_stress_tensor(stress, reference_point.frame);
        geometric_stresses[point] = tensor_voigt(global_stress);
        quadrature[point] = NonlinearQuadratureState {
            deformation_gradient: deformation,
            second_piola: global_stress,
            cauchy: response
                .point
                .kirchhoff
                .map(|row| row.map(|value| value / determinant)),
            max_principal_strain: point_max_strain,
            equivalent_plastic_strain: 0.0,
        };
    }

    let geometric = tri6_membrane_geometric_stiffness(reference, &geometric_stresses, thickness);
    for row in 0..18 {
        for column in 0..18 {
            tangent[row][column] += geometric[row][column];
        }
    }
    Ok(Tri6MembraneNonlinear {
        internal_force,
        tangent,
        quadrature,
        history: [MaterialHistory::default(); 6],
        max_principal_strain,
    })
}

pub fn tri6_membrane_plastic(
    reference: &[Point; 6],
    displacement: &[f64; 18],
    law: ElastoPlastic,
    kinematics: PlasticKinematics,
    thickness: f64,
    committed: [MaterialHistory; 6],
) -> Result<Tri6MembraneNonlinear, NonlinearError> {
    let mut internal_force = [0.0; 18];
    let mut tangent = [[0.0; 18]; 18];
    let mut quadrature = [NonlinearQuadratureState {
        deformation_gradient: [[0.0; 3]; 3],
        second_piola: [[0.0; 3]; 3],
        cauchy: [[0.0; 3]; 3],
        max_principal_strain: 0.0,
        equivalent_plastic_strain: 0.0,
    }; 6];
    let mut history = committed;
    let mut geometric_stresses = [[0.0; 6]; 6];
    let mut max_principal_strain = f64::NEG_INFINITY;
    let small = kinematics == PlasticKinematics::SmallStrain;

    for (point, (&natural, weight)) in TRI6_MEMBRANE_POINTS
        .iter()
        .zip(TRI6_MEMBRANE_WEIGHTS)
        .enumerate()
    {
        let reference_point = tri6_reference(reference, natural);
        if !reference_point.area.is_finite() || reference_point.area <= 0.0 {
            return Err(NonlinearError::InvalidReference { point });
        }
        let derivatives = tri6_derivatives(natural[0], natural[1]);
        let mut current_tangents = reference_point.tangents;
        for node in 0..6 {
            for axis in 0..2 {
                for component in 0..3 {
                    current_tangents[axis][component] +=
                        displacement[3 * node + component] * derivatives[node][axis];
                }
            }
        }
        let current_normal_vector = cross(current_tangents[0], current_tangents[1]);
        let current_area = dot(current_normal_vector, current_normal_vector).sqrt();
        if !current_area.is_finite() || current_area <= 0.0 {
            return Err(NonlinearError::InvalidDeformation {
                point,
                determinant: current_area / reference_point.area,
            });
        }
        let current_normal = unit(current_normal_vector);
        let [e1, e2, reference_normal] = reference_point.frame;
        let reference_orientation = [
            [e1[0], e2[0], reference_normal[0]],
            [e1[1], e2[1], reference_normal[1]],
            [e1[2], e2[2], reference_normal[2]],
        ];
        let current_orientation = [
            [e1[0], e2[0], current_normal[0]],
            [e1[1], e2[1], current_normal[1]],
            [e1[2], e2[2], current_normal[2]],
        ];
        let orientation = if small {
            reference_orientation
        } else {
            current_orientation
        };
        let mut deformation = current_orientation;
        for component in 0..3 {
            for axis in 0..2 {
                for node in 0..6 {
                    deformation[component][axis] +=
                        displacement[3 * node + component] * reference_point.gradients[node][axis];
                }
            }
        }
        let determinant = det3(deformation);
        if !determinant.is_finite() || determinant <= 0.0 {
            return Err(NonlinearError::InvalidDeformation { point, determinant });
        }
        let mut material_deformation = if small {
            std::array::from_fn(|i| {
                std::array::from_fn(|j| (0..3).map(|k| orientation[k][i] * deformation[k][j]).sum())
            })
        } else {
            deformation
        };
        let response =
            plastic_plane_stress(material_deformation, kinematics, law, committed[point])
                .map_err(|_| NonlinearError::PlaneStress { point })?;
        history[point] = response.point.history;
        if small {
            material_deformation = std::array::from_fn(|row| {
                std::array::from_fn(|column| {
                    material_deformation[row][column]
                        * if column == 2 {
                            response.thickness_stretch
                        } else {
                            1.0
                        }
                })
            });
        }
        deformation = std::array::from_fn(|row| {
            std::array::from_fn(|column| {
                deformation[row][column]
                    * if column == 2 {
                        response.thickness_stretch
                    } else {
                        1.0
                    }
            })
        });
        let determinant = det3(deformation);
        let strain = if small {
            std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    0.5 * (material_deformation[i][j] + material_deformation[j][i])
                        - if i == j { 1.0 } else { 0.0 }
                })
            })
        } else {
            green_strain(deformation)
        };
        let point_max_strain = maximum_absolute_eigenvalue(strain);
        max_principal_strain = max_principal_strain.max(point_max_strain);
        let local_stress = response.point.second_piola;
        let stress = [local_stress[0][0], local_stress[1][1], local_stress[0][1]];
        let mut b = [[0.0; 18]; 3];
        let b_deformation = if small { orientation } else { deformation };
        for (node, &[g0, g1]) in reference_point.gradients.iter().enumerate() {
            for (component, deformation_row) in b_deformation.iter().enumerate() {
                let column = 3 * node + component;
                b[0][column] = deformation_row[0] * g0;
                b[1][column] = deformation_row[1] * g1;
                b[2][column] = deformation_row[0] * g1 + deformation_row[1] * g0;
            }
        }
        let factor = thickness * reference_point.area * weight;
        for row in 0..18 {
            internal_force[row] += factor * (0..3).map(|i| b[i][row] * stress[i]).sum::<f64>();
            for column in 0..18 {
                tangent[row][column] += factor
                    * (0..3)
                        .flat_map(|i| (0..3).map(move |j| (i, j)))
                        .map(|(i, j)| b[i][row] * response.in_plane_tangent[i][j] * b[j][column])
                        .sum::<f64>();
            }
        }
        let output_frame = orientation;
        let global_stress = membrane_stress_tensor(stress, output_frame);
        geometric_stresses[point] = tensor_voigt(global_stress);
        let global_kirchhoff = if small {
            std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    (0..3)
                        .flat_map(|a| (0..3).map(move |b| (a, b)))
                        .map(|(a, b)| {
                            orientation[a][i] * response.point.kirchhoff[a][b] * orientation[b][j]
                        })
                        .sum()
                })
            })
        } else {
            response.point.kirchhoff
        };
        quadrature[point] = NonlinearQuadratureState {
            deformation_gradient: deformation,
            second_piola: global_stress,
            cauchy: global_kirchhoff
                .map(|row| row.map(|value| value / if small { 1.0 } else { determinant })),
            max_principal_strain: point_max_strain,
            equivalent_plastic_strain: response.point.history.equivalent_plastic_strain,
        };
    }

    if !small {
        let geometric =
            tri6_membrane_geometric_stiffness(reference, &geometric_stresses, thickness);
        for row in 0..18 {
            for column in 0..18 {
                tangent[row][column] += geometric[row][column];
            }
        }
    }
    Ok(Tri6MembraneNonlinear {
        internal_force,
        tangent,
        quadrature,
        history,
        max_principal_strain,
    })
}

pub struct NonlinearSolution {
    pub contact: ContactSolution,
    pub permanent_displacement: Option<Vec<f64>>,
    pub tet_quadrature: Vec<[NonlinearQuadratureState; 4]>,
    pub skin_quadrature: Vec<[NonlinearQuadratureState; 6]>,
    pub tet_history: Vec<[MaterialHistory; 4]>,
    pub skin_history: Vec<[MaterialHistory; 6]>,
    pub load_fraction: f64,
    pub max_strain: f64,
    pub note: Option<String>,
    pub iterations: u32,
}

struct NonlinearAssembly {
    matrix: BsrMatrix,
    preconditioner_matrix: Option<BsrMatrix>,
    internal_force: Vec<f64>,
    tet_quadrature: Vec<[NonlinearQuadratureState; 4]>,
    skin_quadrature: Vec<[NonlinearQuadratureState; 6]>,
    tet_history: Vec<[MaterialHistory; 4]>,
    skin_history: Vec<[MaterialHistory; 6]>,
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

fn plastic_laws(material: [f64; 5], infill: f64) -> (ElastoPlastic, ElastoPlastic) {
    let core_modulus = core_modulus(material[0], infill);
    let wall_scale = 1.0 - core_modulus / material[0];
    (
        ElastoPlastic {
            young: core_modulus,
            poisson: material[1],
            yield_stress: material[3] * core_strength_scale(infill),
            hardening: material[4],
        },
        ElastoPlastic {
            young: material[0] - core_modulus,
            poisson: material[1],
            yield_stress: material[3] * wall_scale,
            hardening: material[4] * wall_scale,
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn assemble_nonlinear(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    regions: &SkinRegions,
    infill: f64,
    material: [f64; 5],
    large_rotation: bool,
    large_strain: bool,
    plasticity: bool,
    committed_tet: &[[MaterialHistory; 4]],
    committed_skin: &[[MaterialHistory; 6]],
    loads: &[Load],
    load_fraction: f64,
    displacement: &[f64],
) -> Result<NonlinearAssembly, String> {
    let current = deformed_nodes(nodes, displacement);
    let core = core_material(material[0], material[1], infill);
    let skin = wall_material(material[0], material[1], infill);
    let core_modulus = core_modulus(material[0], infill);
    let core_law = NeoHookean {
        young: core_modulus,
        poisson: material[1],
    };
    let skin_law = NeoHookean {
        young: material[0] - core_modulus,
        poisson: material[1],
    };
    let (core_plastic, skin_plastic) = plastic_laws(material, infill);
    let kinematics = if large_strain {
        PlasticKinematics::Multiplicative
    } else if large_rotation {
        PlasticKinematics::GreenLagrange
    } else {
        PlasticKinematics::SmallStrain
    };
    let mut assembly = NonlinearAssembly {
        matrix: BsrMatrix::pattern(nodes.len(), tets),
        preconditioner_matrix: None,
        internal_force: vec![0.0; displacement.len()],
        tet_quadrature: Vec::new(),
        skin_quadrature: Vec::new(),
        tet_history: Vec::new(),
        skin_history: Vec::new(),
        max_strain: 0.0,
    };
    let tet_elements: Vec<_> = (0..tets.len()).map(|_| OnceLock::new()).collect();
    for_chunks(tets.len(), 4096, |range| {
        for index in range {
            let tet = &tets[index];
            let reference: [Point; 10] = std::array::from_fn(|i| nodes[tet[i] as usize]);
            let local: [f64; 30] =
                std::array::from_fn(|i| displacement[3 * tet[i / 3] as usize + i % 3]);
            let element = if plasticity {
                tet10_plastic(
                    &reference,
                    &local,
                    core_plastic,
                    kinematics,
                    committed_tet[index],
                )
            } else if large_strain {
                tet10_large_strain(&reference, &local, core_law)
            } else {
                tet10_nonlinear(&reference, &local, &core)
            }
            .map_err(|error| error.to_string());
            assert!(tet_elements[index].set(element).is_ok());
        }
    });
    let tet_elements = tet_elements
        .into_iter()
        .map(|element| element.into_inner().unwrap())
        .collect::<Result<Vec<Tet10Nonlinear>, String>>()?;

    let skin_elements: Vec<_> = (0..regions.faces.len()).map(|_| OnceLock::new()).collect();
    for_chunks(regions.faces.len(), 4096, |range| {
        for skin_index in range {
            let face = &faces[regions.faces[skin_index]];
            let reference: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
            let local: [f64; 18] =
                std::array::from_fn(|i| displacement[3 * face[i / 3] as usize + i % 3]);
            let element = if plasticity {
                tri6_membrane_plastic(
                    &reference,
                    &local,
                    skin_plastic,
                    kinematics,
                    regions.thickness[skin_index],
                    committed_skin[skin_index],
                )
            } else if large_strain {
                tri6_membrane_large_strain(
                    &reference,
                    &local,
                    skin_law,
                    regions.thickness[skin_index],
                )
            } else {
                tri6_membrane_nonlinear(&reference, &local, &skin, regions.thickness[skin_index])
            }
            .map_err(|error| error.to_string());
            assert!(skin_elements[skin_index].set(element).is_ok());
        }
    });
    let skin_elements = skin_elements
        .into_iter()
        .map(|element| element.into_inner().unwrap())
        .collect::<Result<Vec<Tri6MembraneNonlinear>, String>>()?;

    let row_offsets = &assembly.matrix.row_offsets;
    let columns = &assembly.matrix.columns;
    let matrix_values = ColoredPtr::from_slice(&mut assembly.matrix.values);
    let internal_force = ColoredPtr::from_slice(&mut assembly.internal_force);
    let tet_colors = color_elements(tets);
    // SAFETY: A color has no shared tet nodes. Colors run serially, so force
    // entries and matrix blocks written by concurrent tets are disjoint.
    scatter_colored(&tet_colors, |index| {
        let index = index as usize;
        let tet = &tets[index];
        let element = &tet_elements[index];
        for (local_node, &node) in tet.iter().enumerate() {
            for component in 0..3 {
                unsafe {
                    *internal_force.add(3 * node as usize + component) +=
                        element.internal_force[3 * local_node + component];
                }
            }
        }
        for (local_row, &row) in tet.iter().enumerate() {
            let row = row as usize;
            let start = row_offsets[row];
            let end = row_offsets[row + 1];
            for (local_column, &column) in tet.iter().enumerate() {
                let column = column as usize;
                let offset = start + columns[start..end].binary_search(&column).unwrap();
                let block = unsafe { &mut *matrix_values.add(offset) };
                for i in 0..3 {
                    for j in 0..3 {
                        block[i][j] += element.tangent[3 * local_row + i][3 * local_column + j];
                    }
                }
            }
        }
    });
    let skin_cells: Vec<_> = regions.faces.iter().map(|&index| faces[index]).collect();
    let skin_colors = color_elements(&skin_cells);
    // SAFETY: A color has no shared face nodes. Colors run serially and follow
    // the tet colors, so all concurrent force and matrix writes are disjoint.
    scatter_colored(&skin_colors, |skin_index| {
        let skin_index = skin_index as usize;
        let face = &skin_cells[skin_index];
        let element = &skin_elements[skin_index];
        for (local_node, &node) in face.iter().enumerate() {
            for component in 0..3 {
                unsafe {
                    *internal_force.add(3 * node as usize + component) +=
                        element.internal_force[3 * local_node + component];
                }
            }
        }
        for (local_row, &row) in face.iter().enumerate() {
            let row = row as usize;
            let start = row_offsets[row];
            let end = row_offsets[row + 1];
            for (local_column, &column) in face.iter().enumerate() {
                let column = column as usize;
                let offset = start + columns[start..end].binary_search(&column).unwrap();
                let block = unsafe { &mut *matrix_values.add(offset) };
                for i in 0..3 {
                    for j in 0..3 {
                        block[i][j] += element.tangent[3 * local_row + i][3 * local_column + j];
                    }
                }
            }
        }
    });
    for element in &tet_elements {
        assembly.max_strain = assembly.max_strain.max(element.max_principal_strain.abs());
    }
    for element in &skin_elements {
        assembly.max_strain = assembly.max_strain.max(element.max_principal_strain.abs());
    }
    assembly.tet_quadrature = tet_elements
        .iter()
        .map(|element| element.quadrature)
        .collect();
    assembly.skin_quadrature = skin_elements
        .iter()
        .map(|element| element.quadrature)
        .collect();
    assembly.tet_history = tet_elements.iter().map(|element| element.history).collect();
    assembly.skin_history = skin_elements
        .iter()
        .map(|element| element.history)
        .collect();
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
            let positions: [Point; 6] = std::array::from_fn(|i| current[face[i] as usize]);
            let tangent = follower_pressure_face_tangent(&positions, *p, load_fraction);
            let preconditioner = assembly
                .preconditioner_matrix
                .get_or_insert_with(|| BsrMatrix {
                    row_offsets: assembly.matrix.row_offsets.clone(),
                    columns: assembly.matrix.columns.clone(),
                    values: assembly.matrix.values.clone(),
                    n: assembly.matrix.n,
                });
            add_element(&mut assembly.matrix, face, |row, column| {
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
        let area: f64 = faces
            .iter()
            .zip(face_ids)
            .filter(|(_, id)| selected.contains(id))
            .map(|(face, _)| {
                let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
                0.5 * dot(
                    cross(
                        sub(positions[1], positions[0]),
                        sub(positions[2], positions[0]),
                    ),
                    cross(
                        sub(positions[1], positions[0]),
                        sub(positions[2], positions[0]),
                    ),
                )
                .sqrt()
            })
            .sum();
        for (face, &id) in faces.iter().zip(face_ids) {
            if !selected.contains(&id) {
                continue;
            }
            let reference: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
            let positions: [Point; 6] = std::array::from_fn(|i| current[face[i] as usize]);
            let face_area = 0.5
                * dot(
                    cross(
                        sub(reference[1], reference[0]),
                        sub(reference[2], reference[0]),
                    ),
                    cross(
                        sub(reference[1], reference[0]),
                        sub(reference[2], reference[0]),
                    ),
                )
                .sqrt();
            let tangent = moment_face_tangent(
                &reference,
                &positions,
                m.map(|value| face_area / area * value),
                load_fraction,
            );
            let preconditioner = assembly
                .preconditioner_matrix
                .get_or_insert_with(|| BsrMatrix {
                    row_offsets: assembly.matrix.row_offsets.clone(),
                    columns: assembly.matrix.columns.clone(),
                    values: assembly.matrix.values.clone(),
                    n: assembly.matrix.n,
                });
            add_element(&mut assembly.matrix, face, |row, column| {
                -tangent[row][column]
            });
            add_element(preconditioner, face, |row, column| {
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
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    regions: &SkinRegions,
    infill: f64,
    material: [f64; 5],
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    large_rotation: bool,
    large_strain: bool,
    plasticity: bool,
    progress: &mut dyn FnMut(&str, usize, f64, f64) -> bool,
) -> Result<NonlinearSolution, String> {
    assert_eq!(regions.thickness.len(), regions.faces.len());
    let mut dead = dead_load_vector(
        nodes,
        tets,
        faces,
        face_ids,
        locks,
        geometry,
        1.0,
        material[2] * infill,
        gravity,
        loads,
    );
    tri6_membrane_self_weight(
        nodes,
        faces,
        &regions.faces,
        &regions.thickness,
        material[2] * (1.0 - infill),
        gravity,
        &mut dead,
    );
    let diagonal = {
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for position in nodes {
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
    let displacement_tolerance =
        if plasticity { 1e-5 } else { 1e-6 } * diagonal.max(f64::MIN_POSITIVE);
    let (full_pressure, full_moment) = if large_rotation || large_strain {
        (
            follower_pressure_vector(nodes, faces, face_ids, loads, 1.0),
            follower_moment_vector(nodes, nodes, faces, face_ids, loads, 1.0),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let full_load_norm = dead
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
    let mut cached: Option<NonlinearSolution> = None;
    let mut load_fraction = 0.0_f64;
    let mut step_size = 0.2_f64;
    let mut last_increment = Vec::new();
    let mut last_step_size = 0.0_f64;
    let mut step_number = 0;
    let mut stopped = false;
    let mut outer_iterations: u32;
    let mut permanent = false;
    let mut permanent_step_size: Option<f64> = None;
    let mut permanent_steps = 0;
    let mut loaded: Option<NonlinearSolution> = None;
    let report = progress;
    let mut maximum_progress = 0.0_f64;
    let progress = &mut |stage: &str, iteration: usize, residual: f64, p: f64| {
        maximum_progress = maximum_progress.max(p);
        report(stage, iteration, residual, maximum_progress)
    };

    'steps: while load_fraction < 1.0 || permanent {
        let mut cuts = 0;
        loop {
            let target = if permanent {
                permanent_step_size.map_or(0.0, |step| (load_fraction - step).max(0.0))
            } else {
                (load_fraction + step_size).min(1.0)
            };
            let base = load_fraction;
            let overall_progress = |load_progress: f64| {
                if permanent { 1.0 } else { load_progress }
            };
            let remaining = if permanent {
                1
            } else {
                ((1.0 - load_fraction) / (target - load_fraction)).ceil() as usize
            };
            step_number += 1;
            let stage = if permanent {
                "Permanent deformation".to_string()
            } else {
                format!("Load step {step_number} of {}", step_number + remaining - 1)
            };
            outer_iterations = 0;
            if progress(&stage, 0, f64::NAN, overall_progress(base)) {
                if permanent {
                    let mut loaded = loaded.take().unwrap();
                    loaded.note = Some("The permanent deformation is not available.".to_string());
                    return Ok(loaded);
                }
                let mut solution = match cached {
                    Some(solution) => solution,
                    None => {
                        return Err(
                            "The nonlinear solve was stopped before a load step converged."
                                .to_string(),
                        );
                    }
                };
                solution.iterations = outer_iterations;
                solution.note = Some(format!(
                    "The result is at {:.1} % of the load",
                    100.0 * solution.load_fraction
                ));
                if plasticity {
                    loaded = Some(solution);
                    cached = None;
                    permanent = true;
                    stopped = false;
                    continue 'steps;
                }
                return Ok(solution);
            }
            if permanent && !large_rotation && !large_strain && supports.lift_faces.is_empty() {
                let mut loaded = loaded.take().unwrap();
                let matrix = if regions.faces.is_empty() {
                    BsrMatrix::assemble(
                        nodes,
                        tets,
                        &core_material(material[0], material[1], infill),
                    )
                } else {
                    crate::fem::assembly::assemble_membrane_tangent(
                        nodes,
                        tets,
                        faces,
                        &regions.faces,
                        &regions.thickness,
                        &core_material(material[0], material[1], infill),
                        &wall_material(material[0], material[1], infill),
                    )
                };
                let external = dead
                    .iter()
                    .map(|value| loaded.load_fraction * value)
                    .collect::<Vec<_>>();
                let linear = crate::fem::contact::solve(
                    nodes,
                    tets,
                    faces,
                    face_ids,
                    locks,
                    geometry,
                    matrix,
                    &external,
                    supports,
                    &mut |_, iteration, residual, _| {
                        let _ = progress("Permanent deformation", iteration, residual, 1.0);
                    },
                );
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
                    }
                    Err(_) => {
                        loaded.note =
                            Some("The permanent deformation is not available.".to_string());
                    }
                }
                return Ok(loaded);
            }
            let initial = cached.as_ref().map_or_else(
                || {
                    if permanent {
                        loaded.as_ref().unwrap().contact.displacement.clone()
                    } else {
                        vec![0.0; 3 * nodes.len()]
                    }
                },
                |solution| {
                    let mut displacement = solution.contact.displacement.clone();
                    if plasticity && !permanent && last_step_size > 0.0 {
                        let scale = (target - base) / last_step_size;
                        for (value, increment) in displacement.iter_mut().zip(&last_increment) {
                            *value += scale * increment;
                        }
                    }
                    displacement
                },
            );
            let contact = !supports.lift_faces.is_empty();
            let committed_tet = if permanent {
                loaded.as_ref().unwrap().tet_history.clone()
            } else {
                cached.as_ref().map_or_else(
                    || vec![[MaterialHistory::default(); 4]; tets.len()],
                    |solution| solution.tet_history.clone(),
                )
            };
            let committed_skin = if permanent {
                loaded.as_ref().unwrap().skin_history.clone()
            } else {
                cached.as_ref().map_or_else(
                    || vec![[MaterialHistory::default(); 6]; regions.faces.len()],
                    |solution| solution.skin_history.clone(),
                )
            };
            let active = cached
                .as_ref()
                .map(|solution| solution.contact.active.clone())
                .or_else(|| permanent.then(|| loaded.as_ref().unwrap().contact.active.clone()));
            let result = (|| {
                let mut active_set = match active {
                    Some(active) => ActiveSet::resume(active),
                    None => ActiveSet::new(face_ids, supports),
                };
                let mut displacement = initial;
                let mut newton_iterations = 0;
                let mut initial_changes = None;
                let mut contact_previous_p = 0.0;
                let mut contact_current_p = 0.0;
                for contact_step in 1..=MAX_ACTIVE_SET_STEPS {
                    let directions =
                        active_set.directions(nodes, faces, face_ids, locks, geometry, supports);
                    let projectors = project_constraints(&directions);
                    pcg::project_in_place(&mut displacement, &projectors);
                    let map_progress = |newton_p: f64| {
                        let step_p = if contact {
                            contact_previous_p + (contact_current_p - contact_previous_p) * newton_p
                        } else {
                            newton_p
                        };
                        overall_progress(base + (target - base) * step_p)
                    };
                    let stage = format!("Contact {contact_step}");
                    if contact {
                        outer_iterations = 0;
                        if progress(&stage, 0, f64::NAN, map_progress(0.0)) {
                            stopped = true;
                            return Err("The nonlinear solve was stopped.".to_string());
                        }
                    }
                    let solved = (|| {
                        let mut displacement = displacement;
                        let mut initial_residual = None;
                        let mut correction_norm = f64::INFINITY;
                        let mut newton_previous_p = 0.0;
                        let mut last_displacement = Vec::new();
                        let mut last_correction = Vec::new();
                        let mut last_residual_norm = 0.0;
                        let mut backtracks = 0;
                        let newton_limit = if permanent && permanent_step_size.is_none() {
                            8
                        } else {
                            40
                        };
                        for iteration in 0..=newton_limit {
                            let current = deformed_nodes(nodes, &displacement);
                            let assembly = assemble_nonlinear(
                                nodes,
                                tets,
                                faces,
                                face_ids,
                                regions,
                                infill,
                                material,
                                large_rotation,
                                large_strain,
                                plasticity,
                                &committed_tet,
                                &committed_skin,
                                loads,
                                target,
                                &displacement,
                            )?;
                            let (pressure, moment) = if large_rotation || large_strain {
                                (
                                    follower_pressure_vector(
                                        &current, faces, face_ids, loads, target,
                                    ),
                                    follower_moment_vector(
                                        nodes, &current, faces, face_ids, loads, target,
                                    ),
                                )
                            } else {
                                (vec![0.0; displacement.len()], vec![0.0; displacement.len()])
                            };
                            let mut reaction = assembly.internal_force.clone();
                            let mut residual = vec![0.0; displacement.len()];
                            let mut external_norm_squared = 0.0_f64;
                            for index in 0..residual.len() {
                                let external =
                                    target * dead[index] + pressure[index] + moment[index];
                                reaction[index] -= external;
                                residual[index] = -reaction[index];
                                external_norm_squared += external * external;
                            }
                            pcg::project_in_place(&mut residual, &projectors);
                            let residual_norm = pcg::dot(&residual, &residual).sqrt();
                            let external_norm = external_norm_squared.sqrt();
                            let residual_ratio = if external_norm > 0.0 {
                                residual_norm / external_norm
                            } else {
                                residual_norm
                            };
                            let tolerance_norm = if target == 0.0 {
                                full_load_norm
                            } else {
                                external_norm
                            };
                            let newton_tolerance =
                                if plasticity { 1e-5 } else { 1e-6 } * tolerance_norm;
                            if residual_norm <= newton_tolerance
                                && correction_norm <= displacement_tolerance
                            {
                                let newton_stage = format!("Newton iteration {iteration}");
                                let _ = progress(
                                    &newton_stage,
                                    iteration,
                                    residual_ratio,
                                    map_progress(1.0),
                                );
                                return Ok((assembly, displacement, reaction, iteration));
                            }
                            if iteration == newton_limit {
                                return Err(format!(
                                    "Newton did not converge in {newton_limit} iterations."
                                ));
                            }
                            if (permanent || (plasticity && cached.is_some()))
                                && !last_correction.is_empty()
                                && residual_norm
                                    > if permanent {
                                        last_residual_norm
                                    } else {
                                        2.0 * last_residual_norm
                                    }
                            {
                                if backtracks == 16 {
                                    return Err(
                                        "The Newton line search did not converge.".to_string()
                                    );
                                }
                                displacement.copy_from_slice(&last_displacement);
                                for (value, correction) in
                                    displacement.iter_mut().zip(&mut last_correction)
                                {
                                    *correction *= 0.5;
                                    *value += *correction;
                                }
                                backtracks += 1;
                                continue;
                            }
                            let first_residual = *initial_residual.get_or_insert(residual_norm);
                            let newton_current_p =
                                log_progress(first_residual, residual_norm, newton_tolerance)
                                    .min(1.0 - 1e-12);
                            let newton_iteration = iteration + 1;
                            let newton_stage = format!("Newton iteration {newton_iteration}");
                            outer_iterations = newton_iteration as u32;
                            if progress(
                                &newton_stage,
                                newton_iteration,
                                residual_ratio,
                                map_progress(newton_previous_p),
                            ) {
                                stopped = true;
                                return Err("The nonlinear solve was stopped.".to_string());
                            }
                            let tolerance = if residual_norm == 0.0 || first_residual == 0.0 {
                                1e-8
                            } else {
                                (residual_norm / first_residual).sqrt().min(0.1)
                            };
                            let solver_matrix = assembly
                                .preconditioner_matrix
                                .as_ref()
                                .unwrap_or(&assembly.matrix);
                            let mut preconditioner =
                                Multigrid::new(solver_matrix, tets, &projectors)?;
                            let tolerance = tolerance.max(1e-8);
                            let mut correction_progress = |iteration, residual, p| {
                                let newton_p =
                                    newton_previous_p + (newton_current_p - newton_previous_p) * p;
                                let _ = progress(
                                    &newton_stage,
                                    iteration,
                                    residual,
                                    map_progress(newton_p),
                                );
                            };
                            let correction = if assembly.preconditioner_matrix.is_some() {
                                pcg::solve_nonsymmetric_with_tolerance(
                                    &assembly.matrix,
                                    &residual,
                                    &projectors,
                                    tolerance,
                                    &mut preconditioner,
                                    &mut correction_progress,
                                )?
                            } else {
                                pcg::solve_from_with_tolerance(
                                    &assembly.matrix,
                                    &residual,
                                    &projectors,
                                    &[],
                                    tolerance,
                                    &mut preconditioner,
                                    &mut correction_progress,
                                )?
                            };
                            newton_previous_p = newton_current_p;
                            correction_norm = pcg::dot(&correction, &correction).sqrt();
                            if !correction_norm.is_finite() {
                                return Err(
                                    "The displacement correction is not finite.".to_string()
                                );
                            }
                            if plasticity {
                                last_displacement.clone_from(&displacement);
                                last_correction.clone_from(&correction);
                                last_residual_norm = residual_norm;
                                backtracks = 0;
                            }
                            for (value, correction) in displacement.iter_mut().zip(correction) {
                                *value += correction;
                            }
                        }
                        unreachable!()
                    })()?;
                    let (assembly, next_displacement, reaction, iterations) = solved;
                    newton_iterations += iterations;
                    displacement = next_displacement;
                    match active_set.update(
                        nodes,
                        faces,
                        face_ids,
                        locks,
                        geometry,
                        supports,
                        &displacement,
                        &reaction,
                    )? {
                        ActiveSetUpdate::Converged {
                            active,
                            gaps,
                            forces,
                        } => {
                            if contact {
                                let _ = progress(
                                    &stage,
                                    iterations,
                                    f64::NAN,
                                    overall_progress(target),
                                );
                            }
                            return Ok((
                                assembly,
                                displacement,
                                active,
                                gaps,
                                forces,
                                projectors,
                                newton_iterations,
                            ));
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
            })();
            match result {
                Ok((assembly, displacement, active, gaps, forces, projectors, iterations)) => {
                    load_fraction = target;
                    let solution = NonlinearSolution {
                        contact: ContactSolution {
                            displacement,
                            active,
                            gaps,
                            forces,
                            matrix: assembly.matrix,
                            projectors,
                        },
                        permanent_displacement: None,
                        tet_quadrature: assembly.tet_quadrature,
                        skin_quadrature: assembly.skin_quadrature,
                        tet_history: assembly.tet_history,
                        skin_history: assembly.skin_history,
                        load_fraction,
                        max_strain: assembly.max_strain,
                        note: None,
                        iterations: outer_iterations,
                    };
                    if permanent {
                        if target == 0.0 {
                            let mut loaded = loaded.take().unwrap();
                            loaded.permanent_displacement = Some(solution.contact.displacement);
                            return Ok(loaded);
                        }
                        permanent_steps += 1;
                        if permanent_steps == 4 {
                            let mut loaded = loaded.take().unwrap();
                            loaded.note =
                                Some("The permanent deformation is not available.".to_string());
                            return Ok(loaded);
                        }
                        permanent_step_size = Some(load_fraction);
                        cached = Some(solution);
                        break;
                    }
                    let remaining = 1.0 - load_fraction;
                    let step = target - base;
                    if plasticity && remaining > 0.0 {
                        step_size = 0.5_f64.min(remaining);
                    } else if iterations < 5 && remaining > 0.0 {
                        step_size = (1.5 * step).min(remaining);
                    } else {
                        step_size = step.min(remaining);
                    }
                    if remaining == 0.0 {
                        if !contact {
                            let stage = format!("Newton iteration {iterations}");
                            let _ =
                                progress(&stage, iterations, f64::NAN, overall_progress(target));
                        }
                        if plasticity {
                            loaded = Some(solution);
                            cached = None;
                            permanent = true;
                            stopped = false;
                            continue 'steps;
                        }
                        return Ok(solution);
                    }
                    if plasticity {
                        last_increment = solution.contact.displacement.clone();
                        if let Some(previous) = &cached {
                            for (value, previous) in last_increment
                                .iter_mut()
                                .zip(&previous.contact.displacement)
                            {
                                *value -= previous;
                            }
                        }
                        last_step_size = step;
                    }
                    cached = Some(solution);
                    break;
                }
                Err(error) => {
                    if permanent {
                        if stopped || permanent_steps >= 4 || cuts == 2 {
                            let mut loaded = loaded.take().unwrap();
                            loaded.note =
                                Some("The permanent deformation is not available.".to_string());
                            return Ok(loaded);
                        }
                        if permanent_step_size.is_some() {
                            cuts += 1;
                            permanent_step_size = Some(0.5 * (load_fraction - target));
                        } else {
                            permanent_step_size = Some(0.5 * load_fraction);
                        }
                        step_number -= 1;
                        continue;
                    }
                    if stopped {
                        let mut solution = match cached {
                            Some(solution) => solution,
                            None => return Err(error),
                        };
                        solution.iterations = outer_iterations;
                        solution.note = Some(format!(
                            "The result is at {:.1} % of the load",
                            100.0 * solution.load_fraction
                        ));
                        if plasticity {
                            loaded = Some(solution);
                            cached = None;
                            permanent = true;
                            stopped = false;
                            continue 'steps;
                        }
                        return Ok(solution);
                    }
                    if cuts == 5 {
                        let mut solution = match cached {
                            Some(solution) => solution,
                            None => {
                                return Err(format!(
                                    "The nonlinear solve did not converge at {:.1} % of the load: {error}",
                                    100.0 * load_fraction
                                ));
                            }
                        };
                        solution.iterations = outer_iterations;
                        solution.note = Some(format!(
                            "The solve stopped at {:.1} % of the load. The part can snap through or buckle at this load.",
                            100.0 * solution.load_fraction
                        ));
                        if plasticity {
                            loaded = Some(solution);
                            cached = None;
                            permanent = true;
                            stopped = false;
                            continue 'steps;
                        }
                        return Ok(solution);
                    }
                    cuts += 1;
                    step_number -= 1;
                    step_size = 0.5 * (target - load_fraction);
                }
            }
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fem::elastic::{isotropic_d, plane_stress};

    const TET_EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
    const ROTATION: [[f64; 3]; 3] = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];

    #[test]
    fn wall_yield_and_hardening_share_the_membrane_scale() {
        use crate::fem::material::radial_return;

        let material = [2000.0, 0.3, 0.0, 20.0, 400.0];
        let infill = 0.5;
        let wall_scale = 1.0 - core_modulus(material[0], infill) / material[0];
        let (core, wall) = plastic_laws(material, infill);
        assert_eq!(core.hardening, material[4]);
        assert!((wall.hardening - material[4] * wall_scale).abs() < 1e-12);
        assert!((wall.yield_stress - material[3] * wall_scale).abs() < 1e-12);
        assert!((wall.young - material[0] * wall_scale).abs() < 1e-12);
        let trial = [[30.0, 0.0, 0.0], [0.0, -15.0, 0.0], [0.0, 0.0, -15.0]];
        let shear = wall.young / (2.0 * (1.0 + wall.poisson));
        let equivalent = 0.02;
        let returned = radial_return(trial, shear, wall.yield_stress, wall.hardening, equivalent);
        let updated_q = (1.5
            * returned
                .deviatoric
                .iter()
                .flatten()
                .map(|v| v * v)
                .sum::<f64>())
        .sqrt();
        let expected = wall.yield_stress + wall.hardening * (equivalent + returned.increment);
        eprintln!(
            "wall/core scaling: wall scale {wall_scale:.12}, core H {}, wall H {}, wall return q {updated_q:.12}, hardening curve {expected:.12}",
            core.hardening, wall.hardening
        );
        assert!(returned.increment > 0.0);
        assert!((updated_q - expected).abs() < 1e-10);
    }

    fn tet10() -> [Point; 10] {
        let corners = [
            [0.1, -0.2, 0.3],
            [1.4, -0.1, 0.2],
            [0.0, 1.3, 0.4],
            [0.2, 0.0, 1.5],
        ];
        std::array::from_fn(|node| {
            if node < 4 {
                corners[node]
            } else {
                let [a, b] = TET_EDGES[node - 4];
                std::array::from_fn(|i| {
                    0.5 * (corners[a][i] + corners[b][i])
                        + if node == 5 && i == 2 { 0.04 } else { 0.0 }
                })
            }
        })
    }

    fn cube_tets() -> [[Point; 10]; 6] {
        let nodes: [Point; 8] = std::array::from_fn(|node| {
            [
                (node & 1) as f64,
                ((node >> 1) & 1) as f64,
                ((node >> 2) & 1) as f64,
            ]
        });
        let tets = [
            [0, 1, 3, 7],
            [0, 3, 2, 7],
            [0, 2, 6, 7],
            [0, 6, 4, 7],
            [0, 4, 5, 7],
            [0, 5, 1, 7],
        ];
        tets.map(|tet| {
            std::array::from_fn(|node| {
                if node < 4 {
                    nodes[tet[node]]
                } else {
                    let [a, b] = TET_EDGES[node - 4];
                    std::array::from_fn(|i| 0.5 * (nodes[tet[a]][i] + nodes[tet[b]][i]))
                }
            })
        })
    }

    fn tri6() -> [Point; 6] {
        let corners = [[0.1, -0.2, 0.3], [1.7, 0.1, 0.0], [0.0, 1.4, 0.5]];
        std::array::from_fn(|node| {
            if node < 3 {
                corners[node]
            } else {
                let a = corners[node - 3];
                let b = corners[(node - 2) % 3];
                std::array::from_fn(|i| {
                    0.5 * (a[i] + b[i]) + if node == 4 && i == 2 { -0.03 } else { 0.0 }
                })
            }
        })
    }

    fn rigid_displacement<const N: usize>(positions: &[Point]) -> [f64; N] {
        let translation = [0.3, -0.7, 0.2];
        std::array::from_fn(|index| {
            let node = index / 3;
            let component = index % 3;
            translation[component] - positions[node][component]
                + (0..3)
                    .map(|j| ROTATION[component][j] * positions[node][j])
                    .sum::<f64>()
        })
    }

    fn assert_small(values: &[f64], tolerance: f64) {
        assert!(
            values.iter().all(|value| value.abs() < tolerance),
            "maximum = {}",
            values.iter().fold(0.0_f64, |a, b| a.max(b.abs()))
        );
    }

    #[test]
    fn tet10_ninety_degree_rotation_has_no_stress_or_internal_force() {
        let d = isotropic_d(2100.0, 0.28);
        for positions in cube_tets() {
            let displacement = rigid_displacement(&positions);
            let result = tet10_nonlinear(&positions, &displacement, &d).unwrap();
            assert_small(&result.internal_force, 1e-9);
            assert!(result.max_principal_strain.abs() < 1e-12);
            for state in result.quadrature {
                assert_small(&state.second_piola.concat(), 1e-9);
                assert_small(&state.cauchy.concat(), 1e-9);
                assert!((det3(state.deformation_gradient) - 1.0).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn tri6_ninety_degree_rotation_has_no_stress_or_internal_force() {
        let positions = tri6();
        let displacement = rigid_displacement(&positions);
        let result =
            tri6_membrane_nonlinear(&positions, &displacement, &plane_stress(2100.0, 0.28), 0.4)
                .unwrap();
        assert_small(&result.internal_force, 1e-9);
        assert!(result.max_principal_strain.abs() < 1e-12);
        for state in result.quadrature {
            assert_small(&state.second_piola.concat(), 1e-9);
            assert_small(&state.cauchy.concat(), 1e-9);
            assert!((det3(state.deformation_gradient) - 1.0).abs() < 1e-12);
            let normal_norm = (0..3)
                .map(|i| state.deformation_gradient[i][2].powi(2))
                .sum::<f64>();
            assert!((normal_norm - 1.0).abs() < 1e-12);
        }
    }

    fn deformed_tet10(positions: &[Point; 10]) -> [f64; 30] {
        std::array::from_fn(|index| {
            let node = index / 3;
            let component = index % 3;
            let p = positions[node];
            let stretch = [
                [0.08, -0.025, 0.015],
                [0.035, 0.06, -0.02],
                [-0.01, 0.04, 0.07],
            ];
            let perturbation = 0.002 * ((17 * index + 3) % 11) as f64;
            (0..3).map(|j| ROTATION[component][j] * p[j]).sum::<f64>() - p[component]
                + (0..3).map(|j| stretch[component][j] * p[j]).sum::<f64>()
                + perturbation
        })
    }

    fn deformed_tri6(positions: &[Point; 6]) -> [f64; 18] {
        std::array::from_fn(|index| {
            let node = index / 3;
            let component = index % 3;
            let p = positions[node];
            let stretch = [
                [0.07, -0.02, 0.012],
                [0.03, 0.05, -0.015],
                [-0.008, 0.025, 0.06],
            ];
            let perturbation = 0.001 * ((13 * index + 5) % 9) as f64;
            (0..3).map(|j| ROTATION[component][j] * p[j]).sum::<f64>() - p[component]
                + (0..3).map(|j| stretch[component][j] * p[j]).sum::<f64>()
                + perturbation
        })
    }

    #[test]
    fn tet10_full_tangent_matches_central_finite_difference() {
        let positions = tet10();
        let d = isotropic_d(2100.0, 0.28);
        let displacement = deformed_tet10(&positions);
        let result = tet10_nonlinear(&positions, &displacement, &d).unwrap();
        let scale = result
            .tangent
            .iter()
            .flatten()
            .fold(0.0_f64, |a, b| a.max(b.abs()));
        let step = 1e-6;
        let mut worst = 0.0_f64;
        for column in 0..30 {
            let mut plus = displacement;
            let mut minus = displacement;
            plus[column] += step;
            minus[column] -= step;
            let f_plus = tet10_nonlinear(&positions, &plus, &d)
                .unwrap()
                .internal_force;
            let f_minus = tet10_nonlinear(&positions, &minus, &d)
                .unwrap()
                .internal_force;
            for row in 0..30 {
                let numerical = (f_plus[row] - f_minus[row]) / (2.0 * step);
                worst = worst.max((result.tangent[row][column] - numerical).abs() / scale);
            }
        }
        eprintln!("TET10 relative tangent error {worst:.6e}");
        assert!(worst < 1e-5, "relative tangent error = {worst}");
    }

    #[test]
    fn tri6_full_tangent_matches_central_finite_difference() {
        let positions = tri6();
        let c = plane_stress(2100.0, 0.28);
        let displacement = deformed_tri6(&positions);
        let result = tri6_membrane_nonlinear(&positions, &displacement, &c, 0.4).unwrap();
        let scale = result
            .tangent
            .iter()
            .flatten()
            .fold(0.0_f64, |a, b| a.max(b.abs()));
        let step = 1e-6;
        let mut worst = 0.0_f64;
        for column in 0..18 {
            let mut plus = displacement;
            let mut minus = displacement;
            plus[column] += step;
            minus[column] -= step;
            let f_plus = tri6_membrane_nonlinear(&positions, &plus, &c, 0.4)
                .unwrap()
                .internal_force;
            let f_minus = tri6_membrane_nonlinear(&positions, &minus, &c, 0.4)
                .unwrap()
                .internal_force;
            for row in 0..18 {
                let numerical = (f_plus[row] - f_minus[row]) / (2.0 * step);
                worst = worst.max((result.tangent[row][column] - numerical).abs() / scale);
            }
        }
        eprintln!("TRI6 relative tangent error {worst:.6e}");
        assert!(worst < 1e-5, "relative tangent error = {worst}");
    }

    #[cfg(feature = "threads")]
    fn assembly_fingerprint(assembly: &NonlinearAssembly) -> u64 {
        let mut hash = 0xcbf29ce484222325_u64;
        let mut add = |value: f64| {
            hash = (hash ^ value.to_bits()).wrapping_mul(0x100000001b3);
        };
        for &value in &assembly.internal_force {
            add(value);
        }
        for block in &assembly.matrix.values {
            for row in block {
                for &value in row {
                    add(value);
                }
            }
        }
        for state in assembly
            .tet_quadrature
            .iter()
            .flatten()
            .chain(assembly.skin_quadrature.iter().flatten())
        {
            for tensor in [
                &state.deformation_gradient,
                &state.second_piola,
                &state.cauchy,
            ] {
                for row in tensor {
                    for &value in row {
                        add(value);
                    }
                }
            }
            add(state.max_principal_strain);
        }
        add(assembly.max_strain);
        hash
    }

    #[cfg(feature = "threads")]
    #[test]
    fn large_strain_assembly_is_deterministic_above_the_parallel_threshold() {
        use crate::par::{SERIAL_LIMIT, color_elements};
        use std::time::Instant;

        let count = SERIAL_LIMIT + 17;
        let reference = tet10();
        let local_displacement = deformed_tet10(&reference);
        let mut nodes = Vec::with_capacity(10 * count);
        let mut tets = Vec::with_capacity(count);
        let mut faces = Vec::with_capacity(count);
        let mut displacement = Vec::with_capacity(30 * count);
        for element in 0..count as u32 {
            let base = 10 * element;
            nodes.extend(reference);
            tets.push(std::array::from_fn(|local| base + local as u32));
            faces.push(std::array::from_fn(|local| {
                base + [0_u32, 1, 2, 4, 5, 6][local]
            }));
            displacement.extend(local_displacement);
        }
        let regions = SkinRegions {
            faces: (0..count).collect(),
            thickness: vec![0.2; count],
        };
        let tet_colors = color_elements(&tets);
        let skin_colors = color_elements(&faces);
        assert_eq!(tet_colors.len(), 1);
        assert_eq!(skin_colors.len(), 1);
        assert!(tet_colors[0].len() >= SERIAL_LIMIT);
        assert!(skin_colors[0].len() >= SERIAL_LIMIT);
        assert!(3 * nodes.len() >= SERIAL_LIMIT);
        let face_ids = vec![0; faces.len()];
        let run = |threads| {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            let start = Instant::now();
            let assembly = pool
                .install(|| {
                    assemble_nonlinear(
                        &nodes,
                        &tets,
                        &faces,
                        &face_ids,
                        &regions,
                        0.5,
                        [2000.0, 0.3, 0.0, 1.0e300, 0.0],
                        true,
                        true,
                        false,
                        &vec![[MaterialHistory::default(); 4]; tets.len()],
                        &vec![[MaterialHistory::default(); 6]; regions.faces.len()],
                        &[],
                        1.0,
                        &displacement,
                    )
                })
                .unwrap();
            (assembly, start.elapsed())
        };
        let (baseline, elapsed) = run(1);
        let expected = assembly_fingerprint(&baseline);
        eprintln!(
            "parallel LS7: 1 thread, {count} TET10 + {count} TRI6, threshold {SERIAL_LIMIT}, fingerprint {expected:016x}, {:.3} ms",
            elapsed.as_secs_f64() * 1000.0
        );
        for threads in [2, 4, 8] {
            let (actual, elapsed) = run(threads);
            let force_difference = actual
                .internal_force
                .iter()
                .zip(&baseline.internal_force)
                .fold(0.0_f64, |maximum, (a, b)| maximum.max((a - b).abs()));
            let tangent_difference = actual
                .matrix
                .values
                .iter()
                .flatten()
                .flatten()
                .zip(baseline.matrix.values.iter().flatten().flatten())
                .fold(0.0_f64, |maximum, (a, b)| maximum.max((a - b).abs()));
            assert_eq!(actual.tet_quadrature.len(), baseline.tet_quadrature.len());
            assert_eq!(actual.skin_quadrature.len(), baseline.skin_quadrature.len());
            let mut quadrature_difference = 0.0_f64;
            let actual_states = actual
                .tet_quadrature
                .iter()
                .flatten()
                .chain(actual.skin_quadrature.iter().flatten());
            let baseline_states = baseline
                .tet_quadrature
                .iter()
                .flatten()
                .chain(baseline.skin_quadrature.iter().flatten());
            for (actual, baseline) in actual_states.zip(baseline_states) {
                for (actual_tensor, baseline_tensor) in [
                    (&actual.deformation_gradient, &baseline.deformation_gradient),
                    (&actual.second_piola, &baseline.second_piola),
                    (&actual.cauchy, &baseline.cauchy),
                ] {
                    for (actual_row, baseline_row) in actual_tensor.iter().zip(baseline_tensor) {
                        for (a, b) in actual_row.iter().zip(baseline_row) {
                            quadrature_difference = quadrature_difference.max((a - b).abs());
                        }
                    }
                }
                quadrature_difference = quadrature_difference
                    .max((actual.max_principal_strain - baseline.max_principal_strain).abs());
            }
            let fingerprint = assembly_fingerprint(&actual);
            eprintln!(
                "parallel LS7: {threads} threads, fingerprint {fingerprint:016x}, force diff {force_difference}, tangent diff {tangent_difference}, quadrature diff {quadrature_difference}, {:.3} ms",
                elapsed.as_secs_f64() * 1000.0
            );
            assert_eq!(actual.internal_force, baseline.internal_force);
            assert_eq!(actual.matrix.row_offsets, baseline.matrix.row_offsets);
            assert_eq!(actual.matrix.columns, baseline.matrix.columns);
            assert_eq!(actual.matrix.values, baseline.matrix.values);
            assert_eq!(quadrature_difference, 0.0);
            assert_eq!(actual.max_strain, baseline.max_strain);
            assert_eq!(fingerprint, expected);
        }
    }
}
