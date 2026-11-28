use crate::fem::assembly::{BsrMatrix, add_element_serial, add_elements};
use crate::fem::element::tet10_gradients;
use crate::fem::membrane::{TRI6_MEMBRANE_POINTS, TRI6_MEMBRANE_WEIGHTS};
use crate::fem::quadrature::{TET10_POINTS, TET10_WEIGHTS};
use crate::fem::shape::tri6_derivatives;
use crate::geometry::{cross, dot, unit};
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

pub fn tet10_geometric_stiffness(
    positions: &[Point; 10],
    stresses: &[[f64; 6]; 4],
) -> [[f64; 30]; 30] {
    let mut stiffness = [[0.0; 30]; 30];
    for (point, (&natural, weight)) in TET10_POINTS.iter().zip(TET10_WEIGHTS).enumerate() {
        let (gradients, det_j) = tet10_gradients(positions, natural);
        let stress = stress_tensor(stresses[point]);
        let factor = det_j * weight;
        for a in 0..10 {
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

fn tri6_global_gradients(positions: &[Point; 6], natural: [f64; 2]) -> ([[f64; 3]; 6], f64) {
    let derivatives = tri6_derivatives(natural[0], natural[1]);
    let mut tangents = [[0.0; 3]; 2];
    for (position, derivative) in positions.iter().zip(derivatives) {
        for coordinate in 0..2 {
            for component in 0..3 {
                tangents[coordinate][component] += position[component] * derivative[coordinate];
            }
        }
    }
    let normal_vector = cross(tangents[0], tangents[1]);
    let area = dot(normal_vector, normal_vector).sqrt();
    let e1 = unit(tangents[0]);
    let normal = unit(normal_vector);
    let e2 = cross(normal, e1);
    let j = [
        [dot(tangents[0], e1), dot(tangents[1], e1)],
        [dot(tangents[0], e2), dot(tangents[1], e2)],
    ];
    let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
    let inverse = [
        [j[1][1] / det, -j[0][1] / det],
        [-j[1][0] / det, j[0][0] / det],
    ];
    let mut gradients = [[0.0; 3]; 6];
    for (node, derivative) in derivatives.iter().enumerate() {
        let local: [f64; 2] = std::array::from_fn(|axis| {
            inverse[0][axis] * derivative[0] + inverse[1][axis] * derivative[1]
        });
        for component in 0..3 {
            gradients[node][component] = local[0] * e1[component] + local[1] * e2[component];
        }
    }
    (gradients, area)
}

pub fn tri6_membrane_geometric_stiffness(
    positions: &[Point; 6],
    stresses: &[[f64; 6]; 6],
    thickness: f64,
) -> [[f64; 18]; 18] {
    let mut stiffness = [[0.0; 18]; 18];
    for (point, (&natural, weight)) in TRI6_MEMBRANE_POINTS
        .iter()
        .zip(TRI6_MEMBRANE_WEIGHTS)
        .enumerate()
    {
        let (gradients, area) = tri6_global_gradients(positions, natural);
        let stress = stress_tensor(stresses[point]);
        let factor = thickness * area * weight;
        for a in 0..6 {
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
    faces: &[[u32; 6]],
    skin_faces: &[usize],
    skin_stresses: &[[[f64; 6]; 6]],
    thickness: &[f64],
) -> BsrMatrix {
    assert_eq!(tet_stresses.len(), tets.len());
    assert_eq!(skin_stresses.len(), skin_faces.len());
    assert_eq!(thickness.len(), skin_faces.len());
    let mut tet_stiffness = vec![[[0.0; 30]; 30]; tets.len()];
    for_chunks_mut(&mut tet_stiffness, 4096, |start, output| {
        for (local, output) in output.iter_mut().enumerate() {
            let index = start + local;
            let tet = &tets[index];
            let positions: [Point; 10] = std::array::from_fn(|i| nodes[tet[i] as usize]);
            *output = tet10_geometric_stiffness(&positions, &tet_stresses[index]);
        }
    });

    let skin: Vec<&[u32; 6]> = skin_faces.iter().map(|&index| &faces[index]).collect();
    let mut skin_stiffness = vec![[[0.0; 18]; 18]; skin.len()];
    for_chunks_mut(&mut skin_stiffness, 4096, |start, output| {
        for (local, output) in output.iter_mut().enumerate() {
            let index = start + local;
            let face = skin[index];
            let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
            *output = tri6_membrane_geometric_stiffness(
                &positions,
                &skin_stresses[index],
                thickness[index],
            );
        }
    });

    let mut matrix = BsrMatrix::pattern(nodes.len(), tets);
    add_elements(&mut matrix, tets, |index, row, column| {
        tet_stiffness[index][row][column]
    });
    add_elements(&mut matrix, &skin, |index, row, column| {
        skin_stiffness[index][row][column]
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

    #[test]
    fn tri6_uniform_stress_matches_direct_energy_integral() {
        let origin = [0.2, -0.4, 0.7];
        let tangent0 = [2.0, 0.4, -0.2];
        let tangent1 = [-0.3, 1.5, 0.8];
        let corners = [
            origin,
            std::array::from_fn(|i| origin[i] + tangent0[i]),
            std::array::from_fn(|i| origin[i] + tangent1[i]),
        ];
        let positions: [Point; 6] = std::array::from_fn(|node| {
            if node < 3 {
                corners[node]
            } else {
                let a = corners[node - 3];
                let b = corners[(node - 2) % 3];
                std::array::from_fn(|i| 0.5 * (a[i] + b[i]))
            }
        });
        let e1 = unit(tangent0);
        let normal = unit(cross(tangent0, tangent1));
        let e2 = cross(normal, e1);
        let h = [[0.002, -0.001], [0.0007, 0.0015], [-0.0012, 0.0004]];
        let offset = [0.03, -0.02, 0.01];
        let displacement: [f64; 18] = std::array::from_fn(|index| {
            let node = index / 3;
            let component = index % 3;
            let local: [f64; 2] = [e1, e2].map(|direction| {
                (0..3)
                    .map(|i| (positions[node][i] - origin[i]) * direction[i])
                    .sum()
            });
            offset[component] + h[component][0] * local[0] + h[component][1] * local[1]
        });
        let thickness = 0.37;
        let stiffness = tri6_membrane_geometric_stiffness(&positions, &[STRESS; 6], thickness);
        assert_symmetric(&stiffness);

        let global_gradients: [[f64; 3]; 3] = std::array::from_fn(|component| {
            std::array::from_fn(|i| h[component][0] * e1[i] + h[component][1] * e2[i])
        });
        let stress = stress_tensor(STRESS);
        let density: f64 = (0..3)
            .flat_map(|component| (0..3).flat_map(move |i| (0..3).map(move |j| (component, i, j))))
            .map(|(component, i, j)| {
                global_gradients[component][i] * stress[i][j] * global_gradients[component][j]
            })
            .sum();
        let area = 0.5 * dot(cross(tangent0, tangent1), cross(tangent0, tangent1)).sqrt();
        let direct = thickness * area * density;
        let actual = quadratic_form(&stiffness, &displacement);
        assert!((actual - direct).abs() < 1e-10, "{actual} != {direct}");
    }

    #[test]
    fn assembly_adds_tet_and_optional_skin_stiffness() {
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
        let tet = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
        let face: [u32; 6] = [0, 2, 1, 6, 5, 4];
        let positions: [Point; 10] = nodes.clone().try_into().unwrap();
        let skin_positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
        let skin_stress = [-40.0, 25.0, 0.0, 0.0, 0.0, 12.0];
        let solid = assemble_geometric(&nodes, &[tet], &[[STRESS; 4]], &[], &[], &[], &[]);
        let combined = assemble_geometric(
            &nodes,
            &[tet],
            &[[STRESS; 4]],
            &[face],
            &[0],
            &[[skin_stress; 6]],
            &[0.4],
        );
        let tet_stiffness = tet10_geometric_stiffness(&positions, &[STRESS; 4]);
        let skin_stiffness =
            tri6_membrane_geometric_stiffness(&skin_positions, &[skin_stress; 6], 0.4);
        let mut expected = tet_stiffness;
        for a in 0..6 {
            for b in 0..6 {
                for i in 0..3 {
                    for j in 0..3 {
                        expected[3 * face[a] as usize + i][3 * face[b] as usize + j] +=
                            skin_stiffness[3 * a + i][3 * b + j];
                    }
                }
            }
        }
        for row in 0..10 {
            for column in 0..10 {
                for i in 0..3 {
                    for j in 0..3 {
                        let expected_solid = tet_stiffness[3 * row + i][3 * column + j];
                        let expected_combined = expected[3 * row + i][3 * column + j];
                        assert_eq!(solid.block(row, column).unwrap()[i][j], expected_solid);
                        assert_eq!(
                            combined.block(row, column).unwrap()[i][j],
                            expected_combined
                        );
                    }
                }
            }
        }
    }
}
