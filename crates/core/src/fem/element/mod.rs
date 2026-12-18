pub mod prism;
pub mod pyramid;
pub mod quadrature;
pub mod shape;

use crate::fem::element::quadrature::{TET10_POINTS, TET10_WEIGHTS};
use crate::fem::element::shape::tet10_derivatives;
use crate::mesh::Point;

type Values<const N: usize> = fn(f64, f64, f64) -> [f64; N];
type Gradients<const N: usize> = fn(&[Point; N], [f64; 3]) -> ([[f64; 3]; N], f64);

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

pub(crate) fn jacobian<const N: usize>(
    positions: &[Point; N],
    derivatives: [[f64; 3]; N],
) -> [[f64; 3]; 3] {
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

pub(crate) fn shape_gradients<const N: usize>(
    positions: &[Point; N],
    derivatives: [[f64; 3]; N],
) -> ([[f64; 3]; N], f64) {
    let j = jacobian(positions, derivatives);
    let det_j = det3(j);
    let inv_j = inv3(j);
    let mut gradients = [[0.0; 3]; N];
    for (gradient, derivative) in gradients.iter_mut().zip(derivatives) {
        for physical in 0..3 {
            for coordinate in 0..3 {
                gradient[physical] += inv_j[coordinate][physical] * derivative[coordinate];
            }
        }
    }
    (gradients, det_j)
}

pub fn tet10_det_j(positions: &[[f64; 3]; 10], natural: [f64; 3]) -> f64 {
    det3(jacobian(
        positions,
        tet10_derivatives(natural[0], natural[1], natural[2]),
    ))
}

pub fn tet10_gradients(positions: &[[f64; 3]; 10], natural: [f64; 3]) -> ([[f64; 3]; 10], f64) {
    shape_gradients(
        positions,
        tet10_derivatives(natural[0], natural[1], natural[2]),
    )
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

pub(crate) fn solid_stiffness<const N: usize, const Q: usize, const D: usize>(
    positions: &[Point; N],
    d: &[[f64; 6]; 6],
    points: &[[f64; 3]; Q],
    weights: &[f64; Q],
    gradients: Gradients<N>,
) -> [[f64; D]; D] {
    let mut stiffness = [[0.0; D]; D];
    for (&natural, weight) in points.iter().zip(weights) {
        let (gradients, det_j) = gradients(positions, natural);
        let b = strain_displacement::<D>(&gradients);
        add_btcb(&mut stiffness, &b, d, det_j * weight, true);
    }
    stiffness
}

/// Adds `factor * B^T C B` to `target` as `B^T (C B)`. With `symmetric`, `C` must be symmetric:
/// the function computes the upper triangle and adds it to the two triangles.
pub(crate) fn add_btcb<const D: usize>(
    target: &mut [[f64; D]; D],
    b: &[[f64; D]; 6],
    c: &[[f64; 6]; 6],
    factor: f64,
    symmetric: bool,
) {
    if crate::util::simd::KERNEL {
        add_btcb_lanes(target, b, c, factor, symmetric);
    } else {
        add_btcb_scalar(target, b, c, factor, symmetric);
    }
}

fn add_btcb_scalar<const D: usize>(
    target: &mut [[f64; D]; D],
    b: &[[f64; D]; 6],
    c: &[[f64; 6]; 6],
    factor: f64,
    symmetric: bool,
) {
    let mut cb = [[0.0; D]; 6];
    for (cb, c) in cb.iter_mut().zip(c) {
        for (column, cb) in cb.iter_mut().enumerate() {
            let mut value = 0.0;
            for (c, b) in c.iter().zip(b) {
                value += c * b[column];
            }
            *cb = factor * value;
        }
    }
    for row in 0..D {
        for column in if symmetric { row } else { 0 }..D {
            let mut value = 0.0;
            for (b, cb) in b.iter().zip(&cb) {
                value += b[row] * cb[column];
            }
            add_entry(target, row, column, value, symmetric);
        }
    }
}

/// Same products and the same order of the sums as `add_btcb_scalar`, for two columns at a time.
fn add_btcb_lanes<const D: usize>(
    target: &mut [[f64; D]; D],
    b: &[[f64; D]; 6],
    c: &[[f64; 6]; 6],
    factor: f64,
    symmetric: bool,
) {
    use crate::util::simd::F64x2;
    let factor_pair = F64x2::splat(factor);
    let b_pairs: [&[[f64; 2]]; 6] = std::array::from_fn(|j| b[j].as_chunks::<2>().0);
    let mut cb = [[0.0; D]; 6];
    for (cb, c) in cb.iter_mut().zip(c) {
        let c_pair = c.map(F64x2::splat);
        let (pairs, last) = cb.as_chunks_mut::<2>();
        for (pair, cb) in pairs.iter_mut().enumerate() {
            let mut value = F64x2::splat(0.0);
            for (c, b) in c_pair.iter().zip(&b_pairs) {
                value = value + *c * F64x2::load(&b[pair]);
            }
            (factor_pair * value).store(cb);
        }
        if let [cb] = last {
            let mut value = 0.0;
            for (c, b) in c.iter().zip(b) {
                value += c * b[D - 1];
            }
            *cb = factor * value;
        }
    }
    let cb_pairs: [&[[f64; 2]]; 6] = std::array::from_fn(|i| cb[i].as_chunks::<2>().0);
    for row in 0..D {
        let b_row: [F64x2; 6] = std::array::from_fn(|i| F64x2::splat(b[i][row]));
        let first = if symmetric { row / 2 } else { 0 };
        for pair in first..D / 2 {
            let mut value = F64x2::splat(0.0);
            for (b, cb) in b_row.iter().zip(&cb_pairs) {
                value = value + *b * F64x2::load(&cb[pair]);
            }
            if symmetric {
                for (lane, value) in value.lanes().into_iter().enumerate() {
                    let column = 2 * pair + lane;
                    if column >= row {
                        add_entry(target, row, column, value, true);
                    }
                }
            } else {
                let target = &mut target[row].as_chunks_mut::<2>().0[pair];
                (F64x2::load(target) + value).store(target);
            }
        }
        if D % 2 == 1 {
            let mut value = 0.0;
            for (b, cb) in b.iter().zip(&cb) {
                value += b[row] * cb[D - 1];
            }
            add_entry(target, row, D - 1, value, symmetric);
        }
    }
}

#[inline(always)]
fn add_entry<const D: usize>(
    target: &mut [[f64; D]; D],
    row: usize,
    column: usize,
    value: f64,
    symmetric: bool,
) {
    target[row][column] += value;
    if symmetric && column != row {
        target[column][row] += value;
    }
}

pub fn tet10_stiffness(positions: &[[f64; 3]; 10], d: &[[f64; 6]; 6]) -> [[f64; 30]; 30] {
    solid_stiffness(positions, d, &TET10_POINTS, &TET10_WEIGHTS, tet10_gradients)
}

pub(crate) fn solid_self_weight<const N: usize, const Q: usize, const D: usize>(
    positions: &[Point; N],
    density: f64,
    gravity: [f64; 3],
    points: &[[f64; 3]; Q],
    weights: &[f64; Q],
    values: Values<N>,
    gradients: Gradients<N>,
) -> [f64; D] {
    let mut force = [0.0; D];
    for (&natural, weight) in points.iter().zip(weights) {
        let values = values(natural[0], natural[1], natural[2]);
        let (_, det_j) = gradients(positions, natural);
        let factor = density * det_j * weight;
        for node in 0..N {
            for component in 0..3 {
                force[3 * node + component] += values[node] * factor * gravity[component];
            }
        }
    }
    force
}

pub(crate) fn solid_mass<const N: usize, const Q: usize, const D: usize>(
    positions: &[Point; N],
    density: f64,
    points: &[[f64; 3]; Q],
    weights: &[f64; Q],
    values: Values<N>,
    gradients: Gradients<N>,
) -> [[f64; D]; D] {
    let mut mass = [[0.0; D]; D];
    for (&natural, weight) in points.iter().zip(weights) {
        let values = values(natural[0], natural[1], natural[2]);
        let (_, det_j) = gradients(positions, natural);
        let factor = density * det_j * weight;
        for a in 0..N {
            for b in 0..N {
                let value = values[a] * values[b] * factor;
                for component in 0..3 {
                    mass[3 * a + component][3 * b + component] += value;
                }
            }
        }
    }
    mass
}

pub(crate) fn solid_stresses<const N: usize, const Q: usize, const D: usize>(
    positions: &[Point; N],
    d: &[[f64; 6]; 6],
    displacement: &[f64; D],
    points: &[[f64; 3]; Q],
    gradients: Gradients<N>,
) -> [[f64; 6]; Q] {
    let mut stresses = [[0.0; 6]; Q];
    for (&natural, stress) in points.iter().zip(&mut stresses) {
        let (gradients, _) = gradients(positions, natural);
        let b = strain_displacement::<D>(&gradients);
        for i in 0..6 {
            for j in 0..6 {
                for column in 0..D {
                    stress[i] += d[i][j] * b[j][column] * displacement[column];
                }
            }
        }
    }
    stresses
}

pub fn tet10_stresses(
    positions: &[[f64; 3]; 10],
    d: &[[f64; 6]; 6],
    displacement: &[f64; 30],
) -> [[f64; 6]; 4] {
    solid_stresses(positions, d, displacement, &TET10_POINTS, tet10_gradients)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fem::analysis::elastic::isotropic_d;

    fn btcb_inputs<const D: usize>() -> ([[f64; D]; 6], [[f64; D]; D]) {
        let b = std::array::from_fn(|i| {
            std::array::from_fn(|column| ((7 * i + 3 * column) % 11) as f64 / 3.0 - 1.5)
        });
        let target =
            std::array::from_fn(|row| std::array::from_fn(|column| (row * column) as f64 / 9.0));
        (b, target)
    }

    fn nonsymmetric_c() -> [[f64; 6]; 6] {
        let mut c = isotropic_d(2000.0, 0.3);
        c[0][4] += 37.0;
        c[5][1] -= 21.0;
        c
    }

    fn lane_btcb_matches_scalar<const D: usize>() {
        let (b, start) = btcb_inputs::<D>();
        for (c, symmetric) in [(isotropic_d(2000.0, 0.3), true), (nonsymmetric_c(), false)] {
            let mut scalar = start;
            let mut lanes = start;
            add_btcb_scalar(&mut scalar, &b, &c, 0.37, symmetric);
            add_btcb_lanes(&mut lanes, &b, &c, 0.37, symmetric);
            assert_eq!(lanes, scalar);
        }
    }

    #[test]
    fn lane_btcb_is_identical_to_scalar_for_even_and_odd_sizes() {
        lane_btcb_matches_scalar::<30>();
        lane_btcb_matches_scalar::<39>();
        lane_btcb_matches_scalar::<45>();
    }

    fn btcb_matches_triple_product<const D: usize>() {
        let (b, start) = btcb_inputs::<D>();
        for (c, symmetric) in [(isotropic_d(2000.0, 0.3), true), (nonsymmetric_c(), false)] {
            let mut expected = start;
            for (row, expected) in expected.iter_mut().enumerate() {
                for (column, expected) in expected.iter_mut().enumerate() {
                    let mut value = 0.0;
                    for i in 0..6 {
                        for j in 0..6 {
                            value += b[i][row] * c[i][j] * b[j][column];
                        }
                    }
                    *expected += 0.37 * value;
                }
            }
            let scale = expected
                .iter()
                .flatten()
                .fold(0.0_f64, |m, v| m.max(v.abs()));
            for add in [add_btcb_scalar::<D>, add_btcb_lanes::<D>] {
                let mut actual = start;
                add(&mut actual, &b, &c, 0.37, symmetric);
                for (actual, expected) in actual.iter().flatten().zip(expected.iter().flatten()) {
                    assert!((actual - expected).abs() <= 1e-12 * scale);
                }
            }
        }
    }

    #[test]
    fn btcb_matches_the_triple_product() {
        btcb_matches_triple_product::<30>();
        btcb_matches_triple_product::<39>();
        btcb_matches_triple_product::<45>();
    }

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
