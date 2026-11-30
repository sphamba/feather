use crate::fem::assembly::{BsrMatrix, add_element_serial, add_elements};
use crate::fem::element::tet10_gradients;
use crate::fem::prism::penta15_gradients;
use crate::fem::pyramid::pyra13_gradients;
use crate::fem::quadrature::{
    PENTA15_POINTS, PENTA15_WEIGHTS, PYRA13_POINTS, PYRA13_WEIGHTS, TET10_POINTS, TET10_WEIGHTS,
};
use crate::mesh::Point;
use crate::par::for_chunks_mut;

fn stress_tensor(stress: [f64; 6]) -> [[f64; 3]; 3] {
    [
        [stress[0], stress[5], stress[4]],
        [stress[5], stress[1], stress[3]],
        [stress[4], stress[3], stress[2]],
    ]
}

fn stress_gradient_product(
    gradients: &[[f64; 3]],
    stress: &[[f64; 3]; 3],
    a: usize,
    b: usize,
) -> f64 {
    let mut value = 0.0;
    for i in 0..3 {
        for j in 0..3 {
            value += gradients[a][i] * stress[i][j] * gradients[b][j];
        }
    }
    value
}

type Gradients<const N: usize> = fn(&[Point; N], [f64; 3]) -> ([[f64; 3]; N], f64);

fn solid_geometric_stiffness<const N: usize, const Q: usize, const D: usize>(
    positions: &[Point; N],
    stresses: &[[f64; 6]; Q],
    points: &[[f64; 3]; Q],
    weights: &[f64; Q],
    gradients: Gradients<N>,
) -> [[f64; D]; D] {
    let mut stiffness = [[0.0; D]; D];
    for (point, (&natural, weight)) in points.iter().zip(weights).enumerate() {
        let (gradients, det_j) = gradients(positions, natural);
        let stress = stress_tensor(stresses[point]);
        let factor = det_j * weight;
        for a in 0..N {
            for b in 0..=a {
                let value = factor * stress_gradient_product(&gradients, &stress, a, b);
                for i in 0..3 {
                    stiffness[3 * a + i][3 * b + i] += value;
                    if a != b {
                        stiffness[3 * b + i][3 * a + i] += value;
                    }
                }
            }
        }
    }
    stiffness
}

pub fn tet10_geometric_stiffness(
    positions: &[Point; 10],
    stresses: &[[f64; 6]; 4],
) -> [[f64; 30]; 30] {
    solid_geometric_stiffness(
        positions,
        stresses,
        &TET10_POINTS,
        &TET10_WEIGHTS,
        tet10_gradients,
    )
}

pub fn penta15_geometric_stiffness(
    positions: &[Point; 15],
    stresses: &[[f64; 6]; 9],
) -> [[f64; 45]; 45] {
    solid_geometric_stiffness(
        positions,
        stresses,
        &PENTA15_POINTS,
        &PENTA15_WEIGHTS,
        penta15_gradients,
    )
}

pub fn pyra13_geometric_stiffness(
    positions: &[Point; 13],
    stresses: &[[f64; 6]; 36],
) -> [[f64; 39]; 39] {
    solid_geometric_stiffness(
        positions,
        stresses,
        &PYRA13_POINTS,
        &PYRA13_WEIGHTS,
        pyra13_gradients,
    )
}

pub(crate) fn add_element<const N: usize>(
    matrix: &mut BsrMatrix,
    cell: &[u32; N],
    stiffness: impl Fn(usize, usize) -> f64,
) {
    add_element_serial(matrix, cell, stiffness);
}

pub fn assemble_geometric(
    nodes: &[Point],
    tets: &[[u32; 10]],
    tet_stresses: &[[[f64; 6]; 4]],
    prisms: &[[u32; 15]],
    prism_stresses: &[[[f64; 6]; 9]],
    pyramids: &[[u32; 13]],
    pyramid_stresses: &[[[f64; 6]; 36]],
) -> BsrMatrix {
    assert_eq!(tet_stresses.len(), tets.len());
    assert_eq!(prism_stresses.len(), prisms.len());
    assert_eq!(pyramid_stresses.len(), pyramids.len());
    let mut tet_stiffness = vec![[[0.0; 30]; 30]; tets.len()];
    for_chunks_mut(&mut tet_stiffness, 4096, |start, output| {
        for (local, output) in output.iter_mut().enumerate() {
            let index = start + local;
            let positions = tets[index].map(|node| nodes[node as usize]);
            *output = tet10_geometric_stiffness(&positions, &tet_stresses[index]);
        }
    });
    let mut prism_stiffness = vec![[[0.0; 45]; 45]; prisms.len()];
    for_chunks_mut(&mut prism_stiffness, 4096, |start, output| {
        for (local, output) in output.iter_mut().enumerate() {
            let index = start + local;
            let positions = prisms[index].map(|node| nodes[node as usize]);
            *output = penta15_geometric_stiffness(&positions, &prism_stresses[index]);
        }
    });
    let mut pyramid_stiffness = vec![[[0.0; 39]; 39]; pyramids.len()];
    for_chunks_mut(&mut pyramid_stiffness, 4096, |start, output| {
        for (local, output) in output.iter_mut().enumerate() {
            let index = start + local;
            let positions = pyramids[index].map(|node| nodes[node as usize]);
            *output = pyra13_geometric_stiffness(&positions, &pyramid_stresses[index]);
        }
    });
    let mut matrix = BsrMatrix::mixed_pattern(nodes.len(), tets, prisms, pyramids);
    add_elements(&mut matrix, tets, |index, row, column| {
        tet_stiffness[index][row][column]
    });
    add_elements(&mut matrix, prisms, |index, row, column| {
        prism_stiffness[index][row][column]
    });
    add_elements(&mut matrix, pyramids, |index, row, column| {
        pyramid_stiffness[index][row][column]
    });
    matrix
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRESS: [f64; 6] = [120.0, -80.0, 45.0, 30.0, -25.0, 15.0];

    fn quadratic_form<const N: usize>(stiffness: &[[f64; N]; N], u: &[f64; N]) -> f64 {
        (0..N)
            .flat_map(|row| (0..N).map(move |column| (row, column)))
            .map(|(row, column)| u[row] * stiffness[row][column] * u[column])
            .sum()
    }

    fn assert_symmetric<const N: usize>(stiffness: &[[f64; N]; N]) {
        for row in 0..N {
            for column in 0..N {
                assert_eq!(stiffness[row][column], stiffness[column][row]);
            }
        }
    }

    #[test]
    fn tet10_uniform_stress_matches_direct_energy_integral() {
        let corners = [
            [0.1, -0.2, 0.3],
            [2.1, -0.2, 0.3],
            [0.1, 1.3, 0.3],
            [0.1, -0.2, 1.05],
        ];
        let positions: [Point; 10] = std::array::from_fn(|node| {
            if node < 4 {
                corners[node]
            } else {
                let edges = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
                let [a, b] = edges[node - 4];
                std::array::from_fn(|i| 0.5 * (corners[a][i] + corners[b][i]))
            }
        });
        let a = [
            [0.003, -0.001, 0.0015],
            [0.0007, 0.002, -0.0008],
            [-0.0013, 0.0009, 0.0018],
        ];
        let offset = [0.02, -0.01, 0.005];
        let displacement: [f64; 30] = std::array::from_fn(|index| {
            let node = index / 3;
            let component = index % 3;
            offset[component]
                + (0..3)
                    .map(|i| a[component][i] * positions[node][i])
                    .sum::<f64>()
        });
        let stiffness = tet10_geometric_stiffness(&positions, &[STRESS; 4]);
        assert_symmetric(&stiffness);

        let stress = stress_tensor(STRESS);
        let density: f64 = (0..3)
            .flat_map(|component| (0..3).flat_map(move |i| (0..3).map(move |j| (component, i, j))))
            .map(|(component, i, j)| a[component][i] * stress[i][j] * a[component][j])
            .sum();
        let volume = 2.0 * 1.5 * 0.75 / 6.0;
        let direct = volume * density;
        let actual = quadratic_form(&stiffness, &displacement);
        assert!((actual - direct).abs() < 1e-10, "{actual} != {direct}");
    }
}
