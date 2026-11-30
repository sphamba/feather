use crate::fem::quadrature::{TET10_POINTS, TET10_WEIGHTS};
use crate::fem::shape::tet10_derivatives;

pub fn det3(m: [[f64; 3]; 3]) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

pub fn inv3(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let det = det3(m);
    [
        [
            (m[1][1] * m[2][2] - m[1][2] * m[2][1]) / det,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) / det,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) / det,
        ],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) / det,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) / det,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) / det,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) / det,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) / det,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) / det,
        ],
    ]
}

fn jacobian(positions: &[[f64; 3]; 10], natural: [f64; 3]) -> [[f64; 3]; 3] {
    let derivatives = tet10_derivatives(natural[0], natural[1], natural[2]);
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

pub fn tet10_det_j(positions: &[[f64; 3]; 10], natural: [f64; 3]) -> f64 {
    det3(jacobian(positions, natural))
}

pub fn tet10_gradients(positions: &[[f64; 3]; 10], natural: [f64; 3]) -> ([[f64; 3]; 10], f64) {
    let derivatives = tet10_derivatives(natural[0], natural[1], natural[2]);
    let j = jacobian(positions, natural);
    let det_j = det3(j);
    let inv_j = inv3(j);
    let mut gradients = [[0.0; 3]; 10];
    for (gradient, derivative) in gradients.iter_mut().zip(derivatives) {
        for physical in 0..3 {
            for coordinate in 0..3 {
                gradient[physical] += inv_j[coordinate][physical] * derivative[coordinate];
            }
        }
    }
    (gradients, det_j)
}

pub fn strain_displacement<const DOF: usize>(gradients: &[[f64; 3]]) -> [[f64; DOF]; 6] {
    assert_eq!(gradients.len() * 3, DOF);
    let mut b = [[0.0; DOF]; 6];
    for (node, &[x, y, z]) in gradients.iter().enumerate() {
        let column = 3 * node;
        b[0][column] = x;
        b[1][column + 1] = y;
        b[2][column + 2] = z;
        b[3][column + 1] = z;
        b[3][column + 2] = y;
        b[4][column] = z;
        b[4][column + 2] = x;
        b[5][column] = y;
        b[5][column + 1] = x;
    }
    b
}

pub fn tet10_b(gradients: &[[f64; 3]; 10]) -> [[f64; 30]; 6] {
    strain_displacement::<30>(gradients)
}

pub fn tet10_stiffness(positions: &[[f64; 3]; 10], d: &[[f64; 6]; 6]) -> [[f64; 30]; 30] {
    let mut stiffness = [[0.0; 30]; 30];
    for (&natural, weight) in TET10_POINTS.iter().zip(TET10_WEIGHTS) {
        let (gradients, det_j) = tet10_gradients(positions, natural);
        let b = tet10_b(&gradients);
        let factor = det_j * weight;
        for row in 0..30 {
            for column in 0..30 {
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

pub fn tet10_stresses(
    positions: &[[f64; 3]; 10],
    d: &[[f64; 6]; 6],
    displacement: &[f64; 30],
) -> [[f64; 6]; 4] {
    let mut stresses = [[0.0; 6]; 4];
    for (&natural, stress) in TET10_POINTS.iter().zip(&mut stresses) {
        let (gradients, _) = tet10_gradients(positions, natural);
        let b = tet10_b(&gradients);
        for i in 0..6 {
            for j in 0..6 {
                for column in 0..30 {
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

    const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
    const CORNERS: [[f64; 3]; 5] = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 1.0, -1.0],
    ];
    const TETS: [[usize; 4]; 2] = [[0, 1, 2, 3], [2, 1, 0, 4]];

    fn two_tets(moved: bool) -> [[[f64; 3]; 10]; 2] {
        TETS.map(|tet| {
            let mut positions = [[0.0; 3]; 10];
            for corner in 0..4 {
                positions[corner] = CORNERS[tet[corner]];
            }
            for (local, &[a, b]) in EDGES.iter().enumerate() {
                let pa = CORNERS[tet[a]];
                let pb = CORNERS[tet[b]];
                positions[local + 4] = std::array::from_fn(|i| 0.5 * (pa[i] + pb[i]));
                if moved && tet[a] < 3 && tet[b] < 3 {
                    let offset = match (tet[a].min(tet[b]), tet[a].max(tet[b])) {
                        (0, 1) => [0.02, -0.015, 0.025],
                        (1, 2) => [-0.012, 0.018, 0.01],
                        _ => [0.015, 0.01, -0.02],
                    };
                    for i in 0..3 {
                        positions[local + 4][i] += offset[i];
                    }
                }
            }
            positions
        })
    }

    #[test]
    fn matrix_inverse_and_reference_determinant() {
        let m = [[2.0, -1.0, 0.5], [0.25, 3.0, 1.0], [-0.5, 0.75, 4.0]];
        let inverse = inv3(m);
        let columns: [[f64; 3]; 3] =
            std::array::from_fn(|j| std::array::from_fn(|k| inverse[k][j]));
        for (i, row) in m.iter().enumerate() {
            for (j, column) in columns.iter().enumerate() {
                let value: f64 = row.iter().zip(column).map(|(a, b)| a * b).sum();
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!((value - expected).abs() < 2e-15);
            }
        }
        let positions = two_tets(false)[0];
        assert!((tet10_det_j(&positions, [0.2, 0.1, 0.3]) - 1.0).abs() < 2e-15);
    }

    #[test]
    fn stiffness_is_symmetric_with_rank_24() {
        let d = isotropic_d(2000.0, 0.3);
        let k = tet10_stiffness(&two_tets(false)[0], &d);
        let scale = k.iter().flatten().fold(0.0_f64, |a, &b| a.max(b.abs()));
        for i in 0..30 {
            for j in 0..30 {
                assert!((k[i][j] - k[j][i]).abs() <= scale * 1e-12);
            }
        }

        let mut a = k;
        let tolerance = scale * 1e-10;
        let mut rank = 0;
        for column in 0..30 {
            let pivot = (rank..30)
                .max_by(|&i, &j| a[i][column].abs().total_cmp(&a[j][column].abs()))
                .unwrap();
            if a[pivot][column].abs() <= tolerance {
                continue;
            }
            a.swap(rank, pivot);
            for row in rank + 1..30 {
                let factor = a[row][column] / a[rank][column];
                a[row][column] = 0.0;
                for j in column + 1..30 {
                    a[row][j] -= factor * a[rank][j];
                }
            }
            rank += 1;
        }
        assert_eq!(rank, 24);
    }

    #[test]
    fn two_tet_patch_test_with_straight_and_moved_midside_nodes() {
        let a = [
            [0.002, -0.001, 0.0015],
            [0.0007, 0.0012, -0.0008],
            [-0.0013, 0.0009, 0.0018],
        ];
        let c = [0.02, -0.01, 0.005];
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

        for moved in [false, true] {
            for positions in two_tets(moved) {
                let mut displacement = [0.0; 30];
                for (node, position) in positions.iter().enumerate() {
                    for i in 0..3 {
                        displacement[3 * node + i] =
                            c[i] + (0..3).map(|j| a[i][j] * position[j]).sum::<f64>();
                    }
                }
                let stresses = tet10_stresses(&positions, &d, &displacement);
                for stress in stresses {
                    for component in 0..6 {
                        assert!(
                            (stress[component] - expected[component]).abs() < 2e-11,
                            "moved={moved}, component={component}: {} != {}",
                            stress[component],
                            expected[component]
                        );
                    }
                }
            }
        }
    }
}
