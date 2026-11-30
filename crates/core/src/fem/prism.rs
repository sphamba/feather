use crate::fem::element::{det3, inv3, strain_displacement};
use crate::fem::quadrature::{PENTA15_POINTS, PENTA15_WEIGHTS};
use crate::fem::shape::{tri6_derivatives, tri6_values};
use crate::mesh::Point;

const TRI6_NATURAL_NODES: [[f64; 3]; 6] = [
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.5, 0.5, 0.0],
    [0.0, 0.5, 0.5],
    [0.5, 0.0, 0.5],
];
const AXIAL_SHIFT: f64 = 0.645497224367902814196568256798;
const OUTER_AXIAL: [f64; 3] = [5.0 / 6.0 + AXIAL_SHIFT, -2.0 / 3.0, 5.0 / 6.0 - AXIAL_SHIFT];
const INNER_AXIAL: [f64; 3] = [5.0 / 6.0 - AXIAL_SHIFT, -2.0 / 3.0, 5.0 / 6.0 + AXIAL_SHIFT];
const MIDDLE_AXIAL: [f64; 3] = [0.0, 1.0, 0.0];

const fn recovery_matrix() -> [[f64; 9]; 15] {
    let mut result = [[0.0; 9]; 15];
    let mut node = 0;
    while node < 15 {
        let triangle_node = if node < 6 || node >= 12 {
            node % 3
        } else {
            3 + node % 3
        };
        let axial = if node < 3 || (node >= 6 && node < 9) {
            OUTER_AXIAL
        } else if node < 6 || (node >= 9 && node < 12) {
            INNER_AXIAL
        } else {
            MIDDLE_AXIAL
        };
        let mut triangle_point = 0;
        while triangle_point < 3 {
            let triangle_weight =
                2.0 * TRI6_NATURAL_NODES[triangle_node][triangle_point] - 1.0 / 3.0;
            let mut axial_point = 0;
            while axial_point < 3 {
                result[node][3 * axial_point + triangle_point] =
                    triangle_weight * axial[axial_point];
                axial_point += 1;
            }
            triangle_point += 1;
        }
        node += 1;
    }
    result
}

/// Fit a linear triangle field and a quadratic axial field, docs/wall-prisms.md section 4.4.
pub const PENTA15_RECOVERY: [[f64; 9]; 15] = recovery_matrix();

pub fn penta15_values(xi: f64, eta: f64, z: f64) -> [f64; 15] {
    let c = [1.0 - xi - eta, xi, eta];
    let h = [(1.0 - z) / 2.0, (1.0 + z) / 2.0];
    let v = 1.0 - z * z;
    let triangle = tri6_values(xi, eta);
    let mut values = [0.0; 15];
    for face in 0..2 {
        for i in 0..3 {
            values[i + 3 * face] = triangle[i] * h[face] - c[i] * v / 2.0;
            values[i + 6 + 3 * face] = triangle[i + 3] * h[face];
        }
    }
    for i in 0..3 {
        values[i + 12] = c[i] * v;
    }
    values
}

pub fn penta15_derivatives(xi: f64, eta: f64, z: f64) -> [[f64; 3]; 15] {
    let c = [1.0 - xi - eta, xi, eta];
    let dc = [[-1.0, -1.0], [1.0, 0.0], [0.0, 1.0]];
    let h = [(1.0 - z) / 2.0, (1.0 + z) / 2.0];
    let dh = [-0.5, 0.5];
    let v = 1.0 - z * z;
    let dv = -2.0 * z;
    let triangle = tri6_values(xi, eta);
    let triangle_derivatives = tri6_derivatives(xi, eta);
    let mut derivatives = [[0.0; 3]; 15];
    for face in 0..2 {
        for i in 0..3 {
            let corner = i + 3 * face;
            let side = i + 6 + 3 * face;
            for coordinate in 0..2 {
                derivatives[corner][coordinate] =
                    triangle_derivatives[i][coordinate] * h[face] - dc[i][coordinate] * v / 2.0;
                derivatives[side][coordinate] = triangle_derivatives[i + 3][coordinate] * h[face];
            }
            derivatives[corner][2] = triangle[i] * dh[face] - c[i] * dv / 2.0;
            derivatives[side][2] = triangle[i + 3] * dh[face];
        }
    }
    for i in 0..3 {
        for coordinate in 0..2 {
            derivatives[i + 12][coordinate] = dc[i][coordinate] * v;
        }
        derivatives[i + 12][2] = c[i] * dv;
    }
    derivatives
}

fn jacobian(positions: &[Point; 15], natural: [f64; 3]) -> [[f64; 3]; 3] {
    let derivatives = penta15_derivatives(natural[0], natural[1], natural[2]);
    let mut j = [[0.0; 3]; 3];
    for (position, derivative) in positions.iter().zip(derivatives) {
        for physical in 0..3 {
            for coordinate in 0..3 {
                j[physical][coordinate] += position[physical] * derivative[coordinate];
            }
        }
    }
    j
}

pub fn penta15_det_j(positions: &[Point; 15], natural: [f64; 3]) -> f64 {
    // The outer wall normal is opposite to the reference through-thickness axis.
    -det3(jacobian(positions, natural))
}

pub fn penta15_gradients(positions: &[Point; 15], natural: [f64; 3]) -> ([[f64; 3]; 15], f64) {
    let derivatives = penta15_derivatives(natural[0], natural[1], natural[2]);
    let j = jacobian(positions, natural);
    let det_j = -det3(j);
    let inv_j = inv3(j);
    let mut gradients = [[0.0; 3]; 15];
    for (gradient, derivative) in gradients.iter_mut().zip(derivatives) {
        for physical in 0..3 {
            for coordinate in 0..3 {
                gradient[physical] += inv_j[coordinate][physical] * derivative[coordinate];
            }
        }
    }
    (gradients, det_j)
}

pub fn penta15_stiffness(positions: &[Point; 15], d: &[[f64; 6]; 6]) -> [[f64; 45]; 45] {
    let mut stiffness = [[0.0; 45]; 45];
    for (&natural, weight) in PENTA15_POINTS.iter().zip(PENTA15_WEIGHTS) {
        let (gradients, det_j) = penta15_gradients(positions, natural);
        let b = strain_displacement::<45>(&gradients);
        let factor = det_j * weight;
        for row in 0..45 {
            for column in 0..45 {
                let mut value = 0.0;
                for i in 0..6 {
                    for j in 0..6 {
                        value += b[i][row] * d[i][j] * b[j][column];
                    }
                }
                stiffness[row][column] += factor * value;
            }
        }
    }
    stiffness
}

pub fn penta15_self_weight(positions: &[Point; 15], density: f64, gravity: [f64; 3]) -> [f64; 45] {
    let mut force = [0.0; 45];
    for (&natural, weight) in PENTA15_POINTS.iter().zip(PENTA15_WEIGHTS) {
        let values = penta15_values(natural[0], natural[1], natural[2]);
        let factor = density * penta15_det_j(positions, natural) * weight;
        for node in 0..15 {
            for component in 0..3 {
                force[3 * node + component] += values[node] * factor * gravity[component];
            }
        }
    }
    force
}

pub fn penta15_stresses(
    positions: &[Point; 15],
    d: &[[f64; 6]; 6],
    displacement: &[f64; 45],
) -> [[f64; 6]; 9] {
    let mut stresses = [[0.0; 6]; 9];
    for (&natural, stress) in PENTA15_POINTS.iter().zip(&mut stresses) {
        let (gradients, _) = penta15_gradients(positions, natural);
        let b = strain_displacement::<45>(&gradients);
        for i in 0..6 {
            for j in 0..6 {
                for column in 0..45 {
                    stress[i] += d[i][j] * b[j][column] * displacement[column];
                }
            }
        }
    }
    stresses
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fem::elastic::isotropic_d;

    const NATURAL_NODES: [[f64; 3]; 15] = [
        [0.0, 0.0, -1.0],
        [1.0, 0.0, -1.0],
        [0.0, 1.0, -1.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [0.5, 0.0, -1.0],
        [0.5, 0.5, -1.0],
        [0.0, 0.5, -1.0],
        [0.5, 0.0, 1.0],
        [0.5, 0.5, 1.0],
        [0.0, 0.5, 1.0],
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    ];

    fn close(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} != {expected}"
        );
    }

    fn straight_prism(outer: [Point; 3], inner: [Point; 3]) -> [Point; 15] {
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

    fn reference_prism() -> [Point; 15] {
        straight_prism(
            [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
            [[0.0, 0.0, 2.0], [0.0, 1.0, 2.0], [1.0, 0.0, 2.0]],
        )
    }

    fn distorted_prism() -> [Point; 15] {
        straight_prism(
            [[0.1, -0.05, 0.2], [1.3, 0.1, -0.1], [0.2, 1.1, 0.3]],
            [[0.2, -0.1, 2.0], [1.4, 0.2, 2.2], [0.35, 1.0, 1.9]],
        )
    }

    fn affine_displacement(positions: &[Point; 15], a: [[f64; 3]; 3]) -> [f64; 45] {
        let c = [0.02, -0.01, 0.005];
        let mut displacement = [0.0; 45];
        for (node, position) in positions.iter().enumerate() {
            for i in 0..3 {
                displacement[3 * node + i] =
                    c[i] + (0..3).map(|j| a[i][j] * position[j]).sum::<f64>();
            }
        }
        displacement
    }

    #[test]
    fn partition_of_unity_and_derivative_sums() {
        for &(xi, eta, z) in &[(0.17, 0.23, -0.4), (0.31, 0.07, 0.6), (0.2, 0.3, 0.0)] {
            close(penta15_values(xi, eta, z).iter().sum(), 1.0, 3e-15);
            let derivatives = penta15_derivatives(xi, eta, z);
            for component in 0..3 {
                close(derivatives.iter().map(|d| d[component]).sum(), 0.0, 3e-15);
            }
        }
    }

    #[test]
    fn derivatives_match_central_finite_differences() {
        let h = 1e-6;
        for &(xi, eta, z) in &[(0.17, 0.23, -0.4), (0.31, 0.07, 0.6)] {
            let p = [xi, eta, z];
            let derivatives = penta15_derivatives(xi, eta, z);
            for component in 0..3 {
                let mut plus = p;
                let mut minus = p;
                plus[component] += h;
                minus[component] -= h;
                let a = penta15_values(plus[0], plus[1], plus[2]);
                let b = penta15_values(minus[0], minus[1], minus[2]);
                for node in 0..15 {
                    close(
                        derivatives[node][component],
                        (a[node] - b[node]) / (2.0 * h),
                        3e-9,
                    );
                }
            }
        }
    }

    fn factorial(n: u32) -> f64 {
        (1..=n).product::<u32>() as f64
    }

    #[test]
    fn quadrature_integrates_reference_monomials_exactly() {
        for a in 0..=2 {
            for b in 0..=2 - a {
                for c in 0..=5 {
                    let integral: f64 = PENTA15_POINTS
                        .iter()
                        .zip(PENTA15_WEIGHTS)
                        .map(|(p, w)| w * p[0].powi(a as i32) * p[1].powi(b as i32) * p[2].powi(c))
                        .sum();
                    let axial = if c % 2 == 0 {
                        2.0 / (c + 1) as f64
                    } else {
                        0.0
                    };
                    let exact = factorial(a) * factorial(b) / factorial(a + b + 2) * axial;
                    close(integral, exact, 5e-15);
                }
            }
        }
    }

    #[test]
    fn stiffness_is_symmetric_with_rank_39_and_six_rigid_modes() {
        let positions = reference_prism();
        let k = penta15_stiffness(&positions, &isotropic_d(2000.0, 0.3));
        let scale = k.iter().flatten().fold(0.0_f64, |a, &b| a.max(b.abs()));
        for i in 0..45 {
            for j in 0..45 {
                close(k[i][j], k[j][i], scale * 1e-12);
            }
        }

        let mut a = k;
        let tolerance = scale * 1e-10;
        let mut rank = 0;
        for column in 0..45 {
            let pivot = (rank..45)
                .max_by(|&i, &j| a[i][column].abs().total_cmp(&a[j][column].abs()))
                .unwrap();
            if a[pivot][column].abs() <= tolerance {
                continue;
            }
            a.swap(rank, pivot);
            for row in rank + 1..45 {
                let factor = a[row][column] / a[rank][column];
                a[row][column] = 0.0;
                for j in column + 1..45 {
                    a[row][j] -= factor * a[rank][j];
                }
            }
            rank += 1;
        }
        assert_eq!(rank, 39);

        for mode in 0..6 {
            let mut displacement = [0.0; 45];
            for (node, position) in positions.iter().enumerate() {
                if mode < 3 {
                    displacement[3 * node + mode] = 1.0;
                } else {
                    let rotation = match mode - 3 {
                        0 => [0.0, -position[2], position[1]],
                        1 => [position[2], 0.0, -position[0]],
                        _ => [-position[1], position[0], 0.0],
                    };
                    for i in 0..3 {
                        displacement[3 * node + i] = rotation[i];
                    }
                }
            }
            for row in &k {
                let force: f64 = row
                    .iter()
                    .zip(displacement.iter())
                    .map(|(value, displacement)| value * displacement)
                    .sum();
                close(force, 0.0, scale * 1e-9);
            }
        }
    }

    #[test]
    fn constant_strain_patch_on_distorted_straight_prism() {
        let a = [
            [0.002, -0.001, 0.0015],
            [0.0007, 0.0012, -0.0008],
            [-0.0013, 0.0009, 0.0018],
        ];
        let strain = [
            a[0][0],
            a[1][1],
            a[2][2],
            a[1][2] + a[2][1],
            a[0][2] + a[2][0],
            a[0][1] + a[1][0],
        ];
        let d = isotropic_d(2100.0, 0.28);
        let expected: [f64; 6] = std::array::from_fn(|i| (0..6).map(|j| d[i][j] * strain[j]).sum());
        let positions = distorted_prism();
        let displacement = affine_displacement(&positions, a);
        for stress in penta15_stresses(&positions, &d, &displacement) {
            for component in 0..6 {
                close(stress[component], expected[component], 3e-11);
            }
        }
    }

    #[test]
    fn uniaxial_stress_response_has_no_lateral_stress() {
        let young = 2000.0;
        let poisson = 0.3;
        let strain = 0.002;
        let positions = reference_prism();
        let displacement = affine_displacement(
            &positions,
            [
                [-poisson * strain, 0.0, 0.0],
                [0.0, -poisson * strain, 0.0],
                [0.0, 0.0, strain],
            ],
        );
        for stress in penta15_stresses(&positions, &isotropic_d(young, poisson), &displacement) {
            for (component, &actual) in stress.iter().enumerate() {
                let expected = if component == 2 { young * strain } else { 0.0 };
                close(actual, expected, 2e-11);
            }
        }
    }

    #[test]
    fn self_weight_resultant_is_density_gravity_volume() {
        let density = 1.2e-9;
        let gravity = [10.0, -20.0, 9810.0];
        let force = penta15_self_weight(&reference_prism(), density, gravity);
        for component in 0..3 {
            let resultant: f64 = (0..15).map(|node| force[3 * node + component]).sum();
            close(resultant, density * gravity[component], 2e-18);
        }
    }

    fn fitted_field(point: [f64; 3]) -> f64 {
        1.2 - 0.7 * point[0] + 0.4 * point[1] + 0.9 * point[2] - 0.3 * point[2].powi(2)
    }

    #[test]
    fn recovery_reproduces_fitted_field_at_all_nodes() {
        let values = PENTA15_POINTS.map(fitted_field);
        for (node, natural) in NATURAL_NODES.iter().enumerate() {
            let recovered: f64 = (0..9)
                .map(|point| PENTA15_RECOVERY[node][point] * values[point])
                .sum();
            close(recovered, fitted_field(*natural), 3e-15);
        }
    }
}
