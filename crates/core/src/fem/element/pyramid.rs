use crate::fem::element::quadrature::{PYRA5_POINTS, PYRA5_WEIGHTS, PYRA13_POINTS, PYRA13_WEIGHTS};
use crate::fem::element::{
    det3, jacobian, shape_gradients, solid_self_weight, solid_stiffness, solid_stresses,
    strain_displacement,
};
use crate::mesh::Point;

const S: [f64; 4] = [-1.0, 1.0, 1.0, -1.0];
const T: [f64; 4] = [-1.0, -1.0, 1.0, 1.0];

pub fn pyra13_values(x: f64, y: f64, z: f64) -> [f64; 13] {
    if z == 1.0 {
        let mut values = [0.0; 13];
        values[4] = 1.0;
        return values;
    }
    let q = 1.0 - z;
    let a = q - x;
    let b = q + x;
    let c = q - y;
    let d = q + y;
    let mut values = [0.0; 13];
    for i in 0..4 {
        let corner = (S[i] * x + T[i] * y - 1.0) / 4.0;
        values[i] = corner * (1.0 + S[i] * x + T[i] * y - z + S[i] * T[i] * x * y / q);
    }
    values[4] = z * (2.0 * z - 1.0);
    values[5] = a * c * b / (2.0 * q);
    values[6] = b * c * d / (2.0 * q);
    values[7] = a * b * d / (2.0 * q);
    values[8] = a * c * d / (2.0 * q);
    for i in 0..4 {
        values[9 + i] = z * (q + S[i] * x) * (q + T[i] * y) / q;
    }
    values
}

/// Reference derivatives of the Bedrosian element, docs/design/0025-wall-pyramids.md section 7.1.
/// The apex has no unique derivative and is outside the domain of this function.
pub fn pyra13_derivatives(x: f64, y: f64, z: f64) -> [[f64; 3]; 13] {
    assert!(z < 1.0, "PYRA13 derivatives are singular at the apex");
    let q = 1.0 - z;
    let mut derivatives = [[0.0; 3]; 13];
    for i in 0..4 {
        let corner = (S[i] * x + T[i] * y - 1.0) / 4.0;
        let p = 1.0 + S[i] * x + T[i] * y - z;
        let r = S[i] * T[i] * x * y / q;
        derivatives[i][0] = S[i] / 4.0 * (p + r) + corner * (S[i] + S[i] * T[i] * y / q);
        derivatives[i][1] = T[i] / 4.0 * (p + r) + corner * (T[i] + S[i] * T[i] * x / q);
        derivatives[i][2] = corner * (-1.0 + S[i] * T[i] * x * y / (q * q));
    }
    derivatives[4][2] = 4.0 * z - 1.0;

    let factors = [
        [q - x, q - y, q + x],
        [q + x, q - y, q + y],
        [q - x, q + x, q + y],
        [q - x, q - y, q + y],
    ];
    let da = [-1.0, 0.0, -1.0];
    let db = [1.0, 0.0, -1.0];
    let dc = [0.0, -1.0, -1.0];
    let dd = [0.0, 1.0, -1.0];
    let factor_derivatives = [[da, dc, db], [db, dc, dd], [da, db, dd], [da, dc, dd]];
    for i in 0..4 {
        let f = factors[i];
        let df = factor_derivatives[i];
        let value = f[0] * f[1] * f[2] / (2.0 * q);
        for coordinate in 0..3 {
            derivatives[5 + i][coordinate] = (df[0][coordinate] * f[1] * f[2]
                + f[0] * df[1][coordinate] * f[2]
                + f[0] * f[1] * df[2][coordinate])
                / (2.0 * q);
        }
        derivatives[5 + i][2] += value / q;
    }
    for i in 0..4 {
        let a = q + S[i] * x;
        let b = q + T[i] * y;
        derivatives[9 + i] = [
            z * S[i] * b / q,
            z * T[i] * a / q,
            a * b / (q * q) - z * (a + b) / q,
        ];
    }
    derivatives
}

pub fn pyra5_values(x: f64, y: f64, z: f64) -> [f64; 5] {
    if z == 1.0 {
        return [0.0, 0.0, 0.0, 0.0, 1.0];
    }
    let q = 1.0 - z;
    let mut values = [0.0; 5];
    for i in 0..4 {
        values[i] = (q + S[i] * x) * (q + T[i] * y) / (4.0 * q);
    }
    values[4] = z;
    values
}

pub fn pyra5_derivatives(x: f64, y: f64, z: f64) -> [[f64; 3]; 5] {
    assert!(z < 1.0, "PYRA5 derivatives are singular at the apex");
    let q = 1.0 - z;
    let mut derivatives = [[0.0; 3]; 5];
    for i in 0..4 {
        let a = q + S[i] * x;
        let b = q + T[i] * y;
        derivatives[i] = [
            S[i] * b / (4.0 * q),
            T[i] * a / (4.0 * q),
            -(a + b) / (4.0 * q) + a * b / (4.0 * q * q),
        ];
    }
    derivatives[4][2] = 1.0;
    derivatives
}

pub fn pyra13_det_j(positions: &[Point; 13], natural: [f64; 3]) -> f64 {
    det3(jacobian(
        positions,
        pyra13_derivatives(natural[0], natural[1], natural[2]),
    ))
}

pub fn pyra13_gradients(positions: &[Point; 13], natural: [f64; 3]) -> ([[f64; 3]; 13], f64) {
    shape_gradients(
        positions,
        pyra13_derivatives(natural[0], natural[1], natural[2]),
    )
}

pub fn pyra5_det_j(positions: &[Point; 5], natural: [f64; 3]) -> f64 {
    det3(jacobian(
        positions,
        pyra5_derivatives(natural[0], natural[1], natural[2]),
    ))
}

pub fn pyra5_gradients(positions: &[Point; 5], natural: [f64; 3]) -> ([[f64; 3]; 5], f64) {
    shape_gradients(
        positions,
        pyra5_derivatives(natural[0], natural[1], natural[2]),
    )
}

pub fn pyra13_b(gradients: &[[f64; 3]; 13]) -> [[f64; 39]; 6] {
    strain_displacement::<39>(gradients)
}

pub fn pyra5_b(gradients: &[[f64; 3]; 5]) -> [[f64; 15]; 6] {
    strain_displacement::<15>(gradients)
}

pub fn pyra13_stiffness(positions: &[Point; 13], d: &[[f64; 6]; 6]) -> [[f64; 39]; 39] {
    solid_stiffness(
        positions,
        d,
        &PYRA13_POINTS,
        &PYRA13_WEIGHTS,
        pyra13_gradients,
    )
}

pub fn pyra5_stiffness(positions: &[Point; 5], d: &[[f64; 6]; 6]) -> [[f64; 15]; 15] {
    solid_stiffness(positions, d, &PYRA5_POINTS, &PYRA5_WEIGHTS, pyra5_gradients)
}

pub fn pyra13_self_weight(positions: &[Point; 13], density: f64, gravity: [f64; 3]) -> [f64; 39] {
    solid_self_weight(
        positions,
        density,
        gravity,
        &PYRA13_POINTS,
        &PYRA13_WEIGHTS,
        pyra13_values,
        pyra13_gradients,
    )
}

pub fn pyra5_self_weight(positions: &[Point; 5], density: f64, gravity: [f64; 3]) -> [f64; 15] {
    solid_self_weight(
        positions,
        density,
        gravity,
        &PYRA5_POINTS,
        &PYRA5_WEIGHTS,
        pyra5_values,
        pyra5_gradients,
    )
}

pub fn pyra13_stresses(
    positions: &[Point; 13],
    d: &[[f64; 6]; 6],
    displacement: &[f64; 39],
) -> [[f64; 6]; 36] {
    solid_stresses(positions, d, displacement, &PYRA13_POINTS, pyra13_gradients)
}

pub fn pyra5_stresses(
    positions: &[Point; 5],
    d: &[[f64; 6]; 6],
    displacement: &[f64; 15],
) -> [[f64; 6]; 27] {
    solid_stresses(positions, d, displacement, &PYRA5_POINTS, pyra5_gradients)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fem::analysis::elastic::isotropic_d;
    use crate::fem::analysis::geometric::pyra13_geometric_stiffness;
    use crate::fem::analysis::nonlinear::{
        SolidNonlinear, pyra13_large_strain, pyra13_nonlinear, pyra13_plastic,
    };
    use crate::fem::element::prism::penta15_values;
    use crate::fem::element::shape::tet10_values;
    use crate::fem::model::material::{
        ElastoPlastic, MaterialHistory, NeoHookean, PlasticKinematics,
    };

    const PYRA13_NODES: [[f64; 3]; 13] = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [-1.0, 0.0, 0.0],
        [-0.5, -0.5, 0.5],
        [0.5, -0.5, 0.5],
        [0.5, 0.5, 0.5],
        [-0.5, 0.5, 0.5],
    ];
    const PYRA5_NODES: [[f64; 3]; 5] = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    const MAP: [[f64; 3]; 3] = [[1.2, 0.1, 0.05], [-0.08, 1.1, 0.12], [0.03, -0.04, 1.4]];
    const OFFSET: [f64; 3] = [0.2, -0.1, 0.3];
    const STRAIN_GRADIENT: [[f64; 3]; 3] = [
        [0.002, -0.001, 0.0015],
        [0.0007, 0.0012, -0.0008],
        [-0.0013, 0.0009, 0.0018],
    ];

    fn close(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} != {expected}"
        );
    }

    fn affine_positions<const N: usize>(nodes: [[f64; 3]; N]) -> [Point; N] {
        nodes.map(|point| {
            std::array::from_fn(|i| OFFSET[i] + (0..3).map(|j| MAP[i][j] * point[j]).sum::<f64>())
        })
    }

    fn affine_displacement<const D: usize>(positions: &[Point], a: [[f64; 3]; 3]) -> [f64; D] {
        std::array::from_fn(|index| {
            let node = index / 3;
            let component = index % 3;
            0.02 * (component + 1) as f64
                + (0..3)
                    .map(|j| a[component][j] * positions[node][j])
                    .sum::<f64>()
        })
    }

    fn check_shapes<const N: usize>(
        values: fn(f64, f64, f64) -> [f64; N],
        derivatives: fn(f64, f64, f64) -> [[f64; 3]; N],
        nodes: &[[f64; 3]; N],
    ) {
        for (i, &node) in nodes.iter().enumerate() {
            let actual = values(node[0], node[1], node[2]);
            for (j, &value) in actual.iter().enumerate() {
                close(value, if i == j { 1.0 } else { 0.0 }, 3e-15);
            }
        }
        for &[x, y, z] in &[[0.17, -0.23, 0.2], [-0.31, 0.07, 0.6], [0.02, -0.03, 0.85]] {
            close(values(x, y, z).iter().sum(), 1.0, 5e-15);
            let actual = derivatives(x, y, z);
            for component in 0..3 {
                close(actual.iter().map(|d| d[component]).sum(), 0.0, 2e-14);
            }
            let h = 1e-6;
            let p = [x, y, z];
            for coordinate in 0..3 {
                let mut plus = p;
                let mut minus = p;
                plus[coordinate] += h;
                minus[coordinate] -= h;
                let a = values(plus[0], plus[1], plus[2]);
                let b = values(minus[0], minus[1], minus[2]);
                for node in 0..N {
                    close(
                        actual[node][coordinate],
                        (a[node] - b[node]) / (2.0 * h),
                        5e-9,
                    );
                }
            }
        }
        close(values(0.0, 0.0, 1.0)[4], 1.0, 0.0);
    }

    #[test]
    fn shapes_have_nodal_limits_partition_of_unity_and_finite_difference_derivatives() {
        check_shapes(pyra13_values, pyra13_derivatives, &PYRA13_NODES);
        check_shapes(pyra5_values, pyra5_derivatives, &PYRA5_NODES);
    }

    fn factorial(n: u32) -> f64 {
        (1..=n).product::<u32>() as f64
    }

    fn check_monomials<const Q: usize>(points: &[[f64; 3]; Q], weights: &[f64; Q]) {
        close(weights.iter().sum(), 4.0 / 3.0, 3e-15);
        assert!(points.iter().all(|point| point[2] > 0.0 && point[2] < 1.0));
        for a in 0..=2 {
            for b in 0..=2 - a {
                for c in 0..=2 - a - b {
                    let integral: f64 = points
                        .iter()
                        .zip(weights)
                        .map(|(p, w)| {
                            w * p[0].powi(a as i32) * p[1].powi(b as i32) * p[2].powi(c as i32)
                        })
                        .sum();
                    let axis = |n| {
                        if n % 2 == 0 {
                            2.0 / (n + 1) as f64
                        } else {
                            0.0
                        }
                    };
                    let exact = factorial(a + b + 2) * factorial(c) / factorial(a + b + c + 3)
                        * axis(a)
                        * axis(b);
                    close(integral, exact, 8e-15);
                }
            }
        }
    }

    #[test]
    fn duffy_rules_integrate_section_7_monomials_exactly() {
        check_monomials(&PYRA13_POINTS, &PYRA13_WEIGHTS);
        check_monomials(&PYRA5_POINTS, &PYRA5_WEIGHTS);
    }

    fn gauss_legendre(n: usize) -> (Vec<f64>, Vec<f64>) {
        let mut points = vec![0.0; n];
        let mut weights = vec![0.0; n];
        for i in 0..n {
            let mut x = (std::f64::consts::PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
            let mut derivative = 0.0;
            for _ in 0..20 {
                let mut p0 = 1.0;
                let mut p1 = x;
                for k in 2..=n {
                    let k = k as f64;
                    let p2 = ((2.0 * k - 1.0) * x * p1 - (k - 1.0) * p0) / k;
                    p0 = p1;
                    p1 = p2;
                }
                derivative = n as f64 * (x * p1 - p0) / (x * x - 1.0);
                let step = p1 / derivative;
                x -= step;
                if step.abs() < 1e-15 {
                    break;
                }
            }
            points[i] = x;
            weights[i] = 2.0 / ((1.0 - x * x) * derivative * derivative);
        }
        (points, weights)
    }

    fn reference_mass<const N: usize>(values: fn(f64, f64, f64) -> [f64; N]) -> [[f64; N]; N] {
        let (g, w) = gauss_legendre(6);
        let mut mass = [[0.0; N]; N];
        for k in 0..6 {
            let z = (1.0 + g[k]) / 2.0;
            let h = 1.0 - z;
            for j in 0..6 {
                for i in 0..6 {
                    let n = values(h * g[i], h * g[j], z);
                    let factor = 0.5 * w[i] * w[j] * w[k] * h * h;
                    for row in 0..N {
                        for column in 0..N {
                            mass[row][column] += factor * n[row] * n[column];
                        }
                    }
                }
            }
        }
        mass
    }

    fn check_mass<const N: usize, const Q: usize>(
        values: fn(f64, f64, f64) -> [f64; N],
        points: &[[f64; 3]; Q],
        weights: &[f64; Q],
    ) {
        let expected = reference_mass(values);
        let mut actual = [[0.0; N]; N];
        for (&point, &weight) in points.iter().zip(weights) {
            let n = values(point[0], point[1], point[2]);
            for row in 0..N {
                for column in 0..N {
                    actual[row][column] += weight * n[row] * n[column];
                }
            }
        }
        for row in 0..N {
            for column in 0..N {
                close(actual[row][column], expected[row][column], 8e-14);
            }
        }
    }

    #[test]
    fn duffy_rules_integrate_consistent_mass_exactly() {
        check_mass(pyra13_values, &PYRA13_POINTS, &PYRA13_WEIGHTS);
        check_mass(pyra5_values, &PYRA5_POINTS, &PYRA5_WEIGHTS);
    }

    fn rank<const D: usize>(mut a: [[f64; D]; D], tolerance: f64) -> usize {
        let mut rank = 0;
        for column in 0..D {
            let pivot = (rank..D)
                .max_by(|&i, &j| a[i][column].abs().total_cmp(&a[j][column].abs()))
                .unwrap();
            if a[pivot][column].abs() <= tolerance {
                continue;
            }
            a.swap(rank, pivot);
            for row in rank + 1..D {
                let factor = a[row][column] / a[rank][column];
                a[row][column] = 0.0;
                for j in column + 1..D {
                    a[row][j] -= factor * a[rank][j];
                }
            }
            rank += 1;
        }
        rank
    }

    fn check_stiffness<const D: usize>(stiffness: [[f64; D]; D], expected_rank: usize) {
        let scale = stiffness
            .iter()
            .flatten()
            .fold(0.0_f64, |a, &b| a.max(b.abs()));
        for row in 0..D {
            for column in 0..D {
                close(
                    stiffness[row][column],
                    stiffness[column][row],
                    scale * 1e-12,
                );
            }
        }
        assert_eq!(rank(stiffness, scale * 1e-10), expected_rank);
    }

    #[test]
    fn stiffness_is_symmetric_and_has_only_six_rigid_modes() {
        let d = isotropic_d(2000.0, 0.3);
        check_stiffness(pyra13_stiffness(&affine_positions(PYRA13_NODES), &d), 33);
        check_stiffness(pyra5_stiffness(&affine_positions(PYRA5_NODES), &d), 9);
    }

    fn check_patch<const Q: usize, const D: usize>(
        positions: &[Point],
        stresses: [[f64; 6]; Q],
        displacement: [f64; D],
    ) {
        assert_eq!(displacement.len(), positions.len() * 3);
        let a = STRAIN_GRADIENT;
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
        for stress in stresses {
            for component in 0..6 {
                close(stress[component], expected[component], 5e-11);
            }
        }
    }

    #[test]
    fn constant_strain_patch_is_exact_on_affine_pyramids() {
        let positions = affine_positions(PYRA13_NODES);
        let displacement = affine_displacement::<39>(&positions, STRAIN_GRADIENT);
        let stresses = pyra13_stresses(&positions, &isotropic_d(2100.0, 0.28), &displacement);
        check_patch(&positions, stresses, displacement);
        let positions = affine_positions(PYRA5_NODES);
        let displacement = affine_displacement::<15>(&positions, STRAIN_GRADIENT);
        let stresses = pyra5_stresses(&positions, &isotropic_d(2100.0, 0.28), &displacement);
        check_patch(&positions, stresses, displacement);
    }

    #[test]
    fn self_weight_resultants_are_density_gravity_volume() {
        let density = 1.2e-9;
        let gravity = [10.0, -20.0, 9810.0];
        let volume = 4.0 / 3.0 * det3(MAP);
        let force13 = pyra13_self_weight(&affine_positions(PYRA13_NODES), density, gravity);
        let force5 = pyra5_self_weight(&affine_positions(PYRA5_NODES), density, gravity);
        for component in 0..3 {
            close(
                (0..13).map(|node| force13[3 * node + component]).sum(),
                density * gravity[component] * volume,
                2e-17,
            );
            close(
                (0..5).map(|node| force5[3 * node + component]).sum(),
                density * gravity[component] * volume,
                2e-18,
            );
        }
    }

    #[test]
    fn face_traces_match_penta15_and_tet10() {
        for &(x, y) in &[(-0.7, -0.2), (0.15, 0.6), (0.8, -0.4)] {
            let pyramid = pyra13_values(x, y, 0.0);
            let prism = penta15_values((x + 1.0) / 2.0, 0.0, y);
            let pyramid_nodes = [0, 1, 2, 3, 5, 6, 7, 8];
            let prism_nodes = [0, 1, 4, 3, 6, 13, 9, 12];
            let linear = [
                (1.0 - x) * (1.0 - y) / 4.0,
                (1.0 + x) * (1.0 - y) / 4.0,
                (1.0 + x) * (1.0 + y) / 4.0,
                (1.0 - x) * (1.0 + y) / 4.0,
            ];
            let pyramid5 = pyra5_values(x, y, 0.0);
            for i in 0..8 {
                assert!(
                    (pyramid[pyramid_nodes[i]] - prism[prism_nodes[i]]).abs() <= 5e-15,
                    "base ({x}, {y}), local {i}: {} != {}",
                    pyramid[pyramid_nodes[i]],
                    prism[prism_nodes[i]]
                );
            }
            for i in 0..4 {
                close(pyramid5[i], linear[i], 3e-15);
            }
        }

        let pyramid_nodes = [
            [0, 1, 4, 5, 10, 9],
            [1, 2, 4, 6, 11, 10],
            [2, 3, 4, 7, 12, 11],
            [3, 0, 4, 8, 9, 12],
        ];
        let tet_nodes = [0, 1, 2, 4, 5, 6];
        for face in 0..4 {
            for &(xi, z) in &[(0.2, 0.15), (0.3, 0.5), (0.05, 0.8)] {
                let q = 1.0 - z;
                let along = 2.0 * xi + z - 1.0;
                let (x, y) = match face {
                    0 => (along, -q),
                    1 => (q, along),
                    2 => (-along, q),
                    _ => (-q, -along),
                };
                let pyramid = pyra13_values(x, y, z);
                let tet = tet10_values(xi, z, 0.0);
                let pyramid5 = pyra5_values(x, y, z);
                let linear = [1.0 - xi - z, xi, z];
                for i in 0..6 {
                    assert!(
                        (pyramid[pyramid_nodes[face][i]] - tet[tet_nodes[i]]).abs() <= 8e-15,
                        "face {face}, xi {xi}, z {z}, local {i}: {} != {}",
                        pyramid[pyramid_nodes[face][i]],
                        tet[tet_nodes[i]]
                    );
                }
                for i in 0..3 {
                    close(pyramid5[pyramid_nodes[face][i]], linear[i], 4e-15);
                }
            }
        }
    }

    fn stress_tensor(stress: [f64; 6]) -> [[f64; 3]; 3] {
        [
            [stress[0], stress[5], stress[4]],
            [stress[5], stress[1], stress[3]],
            [stress[4], stress[3], stress[2]],
        ]
    }

    fn fixed_stress_force(positions: &[Point; 13], displacement: &[f64; 39]) -> [f64; 39] {
        let stress = stress_tensor([120.0, -80.0, 45.0, 30.0, -25.0, 15.0]);
        let mut force = [0.0; 39];
        for (&natural, &weight) in PYRA13_POINTS.iter().zip(&PYRA13_WEIGHTS) {
            let (gradients, det_j) = pyra13_gradients(positions, natural);
            let deformation: [[f64; 3]; 3] = std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    (if i == j { 1.0 } else { 0.0 })
                        + (0..13)
                            .map(|node| displacement[3 * node + i] * gradients[node][j])
                            .sum::<f64>()
                })
            });
            for node in 0..13 {
                for component in 0..3 {
                    force[3 * node + component] += weight
                        * det_j
                        * (0..3)
                            .flat_map(|i| (0..3).map(move |j| (i, j)))
                            .map(|(i, j)| {
                                deformation[component][i] * stress[i][j] * gradients[node][j]
                            })
                            .sum::<f64>();
                }
            }
        }
        force
    }

    #[test]
    fn geometric_stiffness_matches_fixed_stress_force_finite_differences() {
        let positions = affine_positions(PYRA13_NODES);
        let initial = affine_displacement::<39>(&positions, STRAIN_GRADIENT);
        let stresses = [[120.0, -80.0, 45.0, 30.0, -25.0, 15.0]; 36];
        let stiffness = pyra13_geometric_stiffness(&positions, &stresses);
        let scale = stiffness
            .iter()
            .flatten()
            .fold(0.0_f64, |a, &b| a.max(b.abs()));
        let step = 1e-7;
        let mut worst = 0.0_f64;
        for column in 0..39 {
            let mut plus = initial;
            let mut minus = initial;
            plus[column] += step;
            minus[column] -= step;
            let a = fixed_stress_force(&positions, &plus);
            let b = fixed_stress_force(&positions, &minus);
            for row in 0..39 {
                let numerical = (a[row] - b[row]) / (2.0 * step);
                worst = worst.max((stiffness[row][column] - numerical).abs() / scale);
            }
        }
        assert!(worst < 2e-8, "relative geometric tangent error = {worst}");
    }

    fn nonlinear_displacement(positions: &[Point], deformation: [[f64; 3]; 3]) -> [f64; 39] {
        let mut displacement: [f64; 39] = std::array::from_fn(|index| {
            let node = index / 3;
            let component = index % 3;
            (0..3)
                .map(|j| deformation[component][j] * positions[node][j])
                .sum::<f64>()
                - positions[node][component]
        });
        for (index, value) in displacement.iter_mut().enumerate() {
            *value += 0.0002 * ((17 * index + 3) % 11) as f64;
        }
        displacement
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
    fn nonlinear_tangents_match_finite_differences_for_each_material_law() {
        let positions = affine_positions(PYRA13_NODES);
        let displacement = nonlinear_displacement(
            &positions,
            [
                [1.025, -0.018, 0.012],
                [0.025, 0.985, -0.014],
                [-0.009, 0.022, 1.03],
            ],
        );
        check_tangent(displacement, |u| {
            pyra13_nonlinear(&positions, u, &isotropic_d(2100.0, 0.28)).unwrap()
        });
        check_tangent(displacement, |u| {
            pyra13_large_strain(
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
                pyra13_plastic(
                    &positions,
                    u,
                    ElastoPlastic {
                        young: 2100.0,
                        poisson: 0.28,
                        yield_stress: 2.0,
                        hardening: 80.0,
                    },
                    kinematics,
                    [MaterialHistory::default(); 36],
                )
                .unwrap()
            });
        }
    }
}
