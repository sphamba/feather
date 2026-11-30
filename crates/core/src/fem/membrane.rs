use crate::fem::quadrature::{TRI6_POINTS, TRI6_WEIGHTS};
use crate::fem::shape::{tri6_derivatives, tri6_values};
use crate::geometry::{cross, dot, unit};
use crate::mesh::Point;

const TRI_A: f64 = 0.445948490915965;
const TRI_B: f64 = 0.091576213509771;
pub const TRI6_MEMBRANE_POINTS: [[f64; 2]; 6] = [
    [TRI_A, TRI_A],
    [1.0 - 2.0 * TRI_A, TRI_A],
    [TRI_A, 1.0 - 2.0 * TRI_A],
    [TRI_B, TRI_B],
    [1.0 - 2.0 * TRI_B, TRI_B],
    [TRI_B, 1.0 - 2.0 * TRI_B],
];
pub const TRI6_MEMBRANE_WEIGHTS: [f64; 6] = [
    0.223381589678011 / 2.0,
    0.223381589678011 / 2.0,
    0.223381589678011 / 2.0,
    0.109951743655322 / 2.0,
    0.109951743655322 / 2.0,
    0.109951743655322 / 2.0,
];

struct Kinematics {
    b: [[f64; 18]; 3],
    frame: [[f64; 3]; 3],
    area: f64,
}

fn kinematics(positions: &[Point; 6], natural: [f64; 2]) -> Kinematics {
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
    let frame = [e1, e2, normal];
    let j = [
        [dot(tangents[0], e1), dot(tangents[1], e1)],
        [dot(tangents[0], e2), dot(tangents[1], e2)],
    ];
    let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
    let inverse = [
        [j[1][1] / det, -j[0][1] / det],
        [-j[1][0] / det, j[0][0] / det],
    ];
    let mut b = [[0.0; 18]; 3];
    for (node, derivative) in derivatives.iter().enumerate() {
        let local: [f64; 2] = std::array::from_fn(|axis| {
            inverse[0][axis] * derivative[0] + inverse[1][axis] * derivative[1]
        });
        for component in 0..3 {
            b[0][3 * node + component] = local[0] * e1[component];
            b[1][3 * node + component] = local[1] * e2[component];
            b[2][3 * node + component] = local[1] * e1[component] + local[0] * e2[component];
        }
    }
    Kinematics { b, frame, area }
}

pub fn tri6_membrane_stiffness(
    positions: &[Point; 6],
    c: &[[f64; 3]; 3],
    thickness: f64,
) -> [[f64; 18]; 18] {
    let mut stiffness = [[0.0; 18]; 18];
    for (&natural, weight) in TRI6_MEMBRANE_POINTS.iter().zip(TRI6_MEMBRANE_WEIGHTS) {
        let kinematics = kinematics(positions, natural);
        let b = kinematics.b;
        let factor = thickness * kinematics.area * weight;
        for row in 0..18 {
            for column in 0..18 {
                let mut value = 0.0;
                for i in 0..3 {
                    for j in 0..3 {
                        value += b[i][row] * c[i][j] * b[j][column];
                    }
                }
                stiffness[row][column] += factor * value;
            }
        }
    }
    stiffness
}

pub fn tri6_membrane_stresses(
    positions: &[Point; 6],
    displacement: &[f64; 18],
    c: &[[f64; 3]; 3],
) -> [[f64; 6]; 6] {
    TRI6_MEMBRANE_POINTS.map(|natural| {
        let kinematics = kinematics(positions, natural);
        let strain: [f64; 3] = std::array::from_fn(|row| {
            (0..18)
                .map(|column| kinematics.b[row][column] * displacement[column])
                .sum()
        });
        let local: [f64; 3] =
            std::array::from_fn(|row| (0..3).map(|column| c[row][column] * strain[column]).sum());
        let [e1, e2, _] = kinematics.frame;
        let tensor: [[f64; 3]; 3] = std::array::from_fn(|row| {
            std::array::from_fn(|column| {
                local[0] * e1[row] * e1[column]
                    + local[1] * e2[row] * e2[column]
                    + local[2] * (e1[row] * e2[column] + e2[row] * e1[column])
            })
        });
        [
            tensor[0][0],
            tensor[1][1],
            tensor[2][2],
            tensor[1][2],
            tensor[0][2],
            tensor[0][1],
        ]
    })
}

pub fn tri6_membrane_self_weight(
    nodes: &[Point],
    faces: &[[u32; 6]],
    membrane_faces: &[usize],
    thickness: &[f64],
    density: f64,
    gravity: [f64; 3],
    f: &mut [f64],
) {
    assert_eq!(thickness.len(), membrane_faces.len());
    if density == 0.0 || gravity == [0.0; 3] {
        return;
    }
    for (&index, &thickness) in membrane_faces.iter().zip(thickness) {
        let face = &faces[index];
        let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
        for (&natural, weight) in TRI6_POINTS.iter().zip(TRI6_WEIGHTS) {
            let values = tri6_values(natural[0], natural[1]);
            let kinematics = kinematics(&positions, natural);
            let factor = density * thickness * kinematics.area * weight;
            for (local, &node) in face.iter().enumerate() {
                for component in 0..3 {
                    f[3 * node as usize + component] += values[local] * factor * gravity[component];
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fem::elastic::plane_stress;

    fn element(curved_edges: bool) -> [Point; 6] {
        let corners = [[0.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 0.0, 2.0]];
        let e2 = [0.0, 0.0, 1.0];
        std::array::from_fn(|node| {
            if node < 3 {
                corners[node]
            } else {
                let a = corners[node - 3];
                let b = corners[(node - 2) % 3];
                std::array::from_fn(|component| {
                    0.5 * (a[component] + b[component])
                        + if curved_edges {
                            0.1 * (node - 2) as f64 * e2[component]
                        } else {
                            0.0
                        }
                })
            }
        })
    }

    #[test]
    fn linear_displacement_gives_constant_plane_stress() {
        let c = plane_stress(2000.0, 0.3);
        let strain = [0.002, -0.001, 0.0008];
        let expected: [f64; 3] = std::array::from_fn(|i| (0..3).map(|j| c[i][j] * strain[j]).sum());
        for curved in [false, true] {
            let positions = element(curved);
            let displacement: [Point; 6] = std::array::from_fn(|node| {
                let p = positions[node];
                let e1 = unit([1.0, 1.0, 0.0]);
                let e2 = [0.0, 0.0, 1.0];
                let s1 = dot(p, e1);
                let s2 = dot(p, e2);
                let u1 = strain[0] * s1 + 0.5 * strain[2] * s2;
                let u2 = 0.5 * strain[2] * s1 + strain[1] * s2;
                std::array::from_fn(|component| {
                    (if component == 1 { 0.03 } else { 0.0 })
                        + u1 * e1[component]
                        + u2 * e2[component]
                })
            });
            let displacement: [f64; 18] = displacement.concat().try_into().unwrap();
            for stress in tri6_membrane_stresses(&positions, &displacement, &c) {
                let e1 = unit([1.0, 1.0, 0.0]);
                let e2 = [0.0, 0.0, 1.0];
                let tensor = |row: usize, column: usize| match (row, column) {
                    (0, 0) => stress[0],
                    (1, 1) => stress[1],
                    (2, 2) => stress[2],
                    (0, 2) | (2, 0) => stress[4],
                    (1, 2) | (2, 1) => stress[3],
                    (0, 1) | (1, 0) => stress[5],
                    _ => unreachable!(),
                };
                let local: [f64; 2] = [e1, e2].map(|direction| {
                    (0..3)
                        .flat_map(|row| (0..3).map(move |column| (row, column)))
                        .map(|(row, column)| {
                            direction[row] * tensor(row, column) * direction[column]
                        })
                        .sum()
                });
                let shear = (0..3)
                    .flat_map(|row| (0..3).map(move |column| (row, column)))
                    .map(|(row, column)| e1[row] * tensor(row, column) * e2[column])
                    .sum::<f64>();
                for (actual, expected) in [local[0], local[1], shear].into_iter().zip(expected) {
                    assert!((actual - expected).abs() < 1e-10, "{actual} != {expected}");
                }
            }
        }
    }

    #[test]
    fn rigid_motion_has_no_stress_or_stiffness_work() {
        let positions = element(true);
        let displacement: [f64; 18] = positions
            .iter()
            .flat_map(|&p| cross([0.002, -0.003, 0.001], p))
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let c = plane_stress(2000.0, 0.3);
        assert!(
            tri6_membrane_stresses(&positions, &displacement, &c)
                .iter()
                .flatten()
                .all(|value| value.abs() < 1e-10)
        );
        let stiffness = tri6_membrane_stiffness(&positions, &c, 0.4);
        for (row, values) in stiffness.iter().enumerate() {
            let work: f64 = (0..18)
                .map(|column| values[column] * displacement[column])
                .sum();
            assert!(work.abs() < 1e-8, "row {row}: {work}");
        }
    }
}
