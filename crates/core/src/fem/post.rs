use crate::fem::elastic::{core_material, isotropic_d, plane_stress};
use crate::fem::membrane::{TRI6_MEMBRANE_POINTS, tri6_membrane_stresses};
use crate::fem::nonlinear::NonlinearQuadratureState;
use crate::fem::quadrature::{TET10_POINTS, TET10_WEIGHTS};
use crate::fem::shape::{tet10_values, tri6_values};
use crate::fem::{
    SkinRegions,
    element::{tet10_det_j, tet10_stresses},
};
use crate::mesh::Point;

const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
#[cfg(test)]
const TRI6_NATURAL_NODES: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [1.0, 0.0],
    [0.0, 1.0],
    [0.5, 0.0],
    [0.5, 0.5],
    [0.0, 0.5],
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Region {
    Skin = 0,
    Core = 1,
    Solid = 2,
}

type NonlinearStates<'a> = (
    &'a [[NonlinearQuadratureState; 4]],
    &'a [[NonlinearQuadratureState; 6]],
);

pub struct Post {
    pub deformation: Vec<f64>,
    pub stress: Vec<f64>,
    pub stress_components: Vec<[f64; 6]>,
    pub regions: Vec<Region>,
    pub max_deformation: f64,
    pub max_deformation_at: Point,
    pub max_von_mises: f64,
    pub max_von_mises_at: Point,
    pub deformation_gradients: Vec<[[f64; 3]; 3]>,
}

fn tensor_voigt(tensor: [[f64; 3]; 3]) -> [f64; 6] {
    [
        tensor[0][0],
        tensor[1][1],
        tensor[2][2],
        tensor[1][2],
        tensor[0][2],
        tensor[0][1],
    ]
}

fn von_mises(stress: [f64; 6]) -> f64 {
    (0.5 * ((stress[0] - stress[1]).powi(2)
        + (stress[1] - stress[2]).powi(2)
        + (stress[2] - stress[0]).powi(2))
        + 3.0 * (stress[3].powi(2) + stress[4].powi(2) + stress[5].powi(2)))
    .sqrt()
}

fn corner_values(quadrature: [f64; 4]) -> [f64; 4] {
    // The four values fit a linear barycentric field, docs/fem_linear.md section 10.
    let a = TET10_POINTS[0][0];
    let b = 1.0 - 3.0 * a;
    let sum = quadrature.iter().sum::<f64>();
    quadrature.map(|value| (value - a * sum) / (b - a))
}

fn triangle_extrapolation() -> [[f64; 6]; 6] {
    let values = TRI6_MEMBRANE_POINTS.map(|point| tri6_values(point[0], point[1]));
    let mut augmented: [[f64; 12]; 6] = std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            if column < 6 {
                values[row][column]
            } else {
                if row == column - 6 { 1.0 } else { 0.0 }
            }
        })
    });
    for pivot in 0..6 {
        let best = (pivot..6)
            .max_by(|&a, &b| {
                augmented[a][pivot]
                    .abs()
                    .total_cmp(&augmented[b][pivot].abs())
            })
            .unwrap();
        augmented.swap(pivot, best);
        let divisor = augmented[pivot][pivot];
        for value in &mut augmented[pivot] {
            *value /= divisor;
        }
        for row in 0..6 {
            if row == pivot {
                continue;
            }
            let factor = augmented[row][pivot];
            for column in pivot..12 {
                augmented[row][column] -= factor * augmented[pivot][column];
            }
        }
    }
    std::array::from_fn(|row| std::array::from_fn(|column| augmented[row][6 + column]))
}

fn extrapolate(values: [f64; 6], inverse: &[[f64; 6]; 6]) -> [f64; 6] {
    std::array::from_fn(|node| {
        (0..6)
            .map(|point| inverse[node][point] * values[point])
            .sum()
    })
}

pub fn post_process(
    nodes: &[Point],
    tets: &[[u32; 10]],
    displacement: &[f64],
    material: [f64; 3],
) -> Post {
    post_process_impl(
        nodes,
        tets,
        &[],
        &SkinRegions::solid(tets.len()),
        displacement,
        material,
        1.0,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn post_process_skin(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    regions: &SkinRegions,
    displacement: &[f64],
    material: [f64; 3],
    infill: f64,
) -> Post {
    post_process_impl(
        nodes,
        tets,
        faces,
        regions,
        displacement,
        material,
        infill,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn post_process_nonlinear(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    regions: &SkinRegions,
    displacement: &[f64],
    material: [f64; 3],
    infill: f64,
    tet_quadrature: &[[NonlinearQuadratureState; 4]],
    skin_quadrature: &[[NonlinearQuadratureState; 6]],
) -> Post {
    post_process_impl(
        nodes,
        tets,
        faces,
        regions,
        displacement,
        material,
        infill,
        Some((tet_quadrature, skin_quadrature)),
    )
}

#[allow(clippy::too_many_arguments)]
fn post_process_impl(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    regions: &SkinRegions,
    displacement: &[f64],
    material: [f64; 3],
    infill: f64,
    nonlinear: Option<NonlinearStates<'_>>,
) -> Post {
    assert_eq!(displacement.len(), 3 * nodes.len());
    assert_eq!(regions.solid_tets.len(), tets.len());
    let solid_d = isotropic_d(material[0], material[1]);
    let core_d = core_material(material[0], material[1], infill);
    let mut deformation = Vec::with_capacity(nodes.len());
    let mut max_deformation = 0.0_f64;
    let mut max_deformation_at = [0.0; 3];
    for (node, &position) in nodes.iter().enumerate() {
        let value = (0..3)
            .map(|component| displacement[3 * node + component].powi(2))
            .sum::<f64>()
            .sqrt();
        if value > max_deformation {
            max_deformation = value;
            max_deformation_at = position;
        }
        deformation.push(value);
    }

    let mut sums = [vec![0.0; nodes.len()], vec![0.0; nodes.len()]];
    let mut component_sums = [vec![[0.0; 6]; nodes.len()], vec![[0.0; 6]; nodes.len()]];
    let gradient_nodes = if nonlinear.is_some() { nodes.len() } else { 0 };
    let mut gradient_sums = [
        vec![[[0.0; 3]; 3]; gradient_nodes],
        vec![[[0.0; 3]; 3]; gradient_nodes],
    ];
    let mut weights = [vec![0.0; nodes.len()], vec![0.0; nodes.len()]];
    let mut max_von_mises = 0.0_f64;
    let mut max_von_mises_at = [0.0; 3];
    for (index, tet) in tets.iter().enumerate() {
        let region = usize::from(regions.solid_tets[index]);
        let d = if regions.solid_tets[index] {
            &solid_d
        } else {
            &core_d
        };
        let positions: [Point; 10] = std::array::from_fn(|i| nodes[tet[i] as usize]);
        let local_displacement: [f64; 30] =
            std::array::from_fn(|i| displacement[3 * tet[i / 3] as usize + i % 3]);
        let tensors = if let Some((tet_quadrature, _)) = nonlinear {
            tet_quadrature[index].map(|state| tensor_voigt(state.cauchy))
        } else {
            tet10_stresses(&positions, d, &local_displacement)
        };
        let gradients = nonlinear.map(|(tet_quadrature, _)| {
            tet_quadrature[index].map(|state| state.deformation_gradient)
        });
        let quadrature = tensors.map(von_mises);
        let values = corner_values(quadrature);
        let component_values: [[f64; 4]; 6] =
            std::array::from_fn(|component| corner_values(tensors.map(|stress| stress[component])));
        let gradient_values: Option<[[[f64; 4]; 3]; 3]> = gradients.map(|values| {
            std::array::from_fn(|row| {
                std::array::from_fn(|column| {
                    corner_values(values.map(|gradient| gradient[row][column]))
                })
            })
        });
        let mut volume = 0.0;
        for (index, (&natural, weight)) in TET10_POINTS.iter().zip(TET10_WEIGHTS).enumerate() {
            volume += tet10_det_j(&positions, natural) * weight;
            if quadrature[index] > max_von_mises {
                max_von_mises = quadrature[index];
                let shape = tet10_values(natural[0], natural[1], natural[2]);
                max_von_mises_at = std::array::from_fn(|component| {
                    positions
                        .iter()
                        .zip(shape)
                        .map(|(position, value)| value * position[component])
                        .sum()
                });
            }
        }
        for corner in 0..4 {
            let node = tet[corner] as usize;
            sums[region][node] += volume * values[corner];
            for component in 0..6 {
                component_sums[region][node][component] +=
                    volume * component_values[component][corner];
            }
            if let Some(values) = &gradient_values {
                for row in 0..3 {
                    for column in 0..3 {
                        gradient_sums[region][node][row][column] +=
                            volume * values[row][column][corner];
                    }
                }
            }
            weights[region][node] += volume;
        }
        for (local, &[a, b]) in EDGES.iter().enumerate() {
            let node = tet[local + 4] as usize;
            sums[region][node] += volume * 0.5 * (values[a] + values[b]);
            for component in 0..6 {
                component_sums[region][node][component] += volume
                    * 0.5
                    * (component_values[component][a] + component_values[component][b]);
            }
            if let Some(values) = &gradient_values {
                for row in 0..3 {
                    for column in 0..3 {
                        gradient_sums[region][node][row][column] +=
                            volume * 0.5 * (values[row][column][a] + values[row][column][b]);
                    }
                }
            }
            weights[region][node] += volume;
        }
    }

    let extrapolation = triangle_extrapolation();
    let mut skin_sums = vec![[0.0; 6]; nodes.len()];
    let mut skin_gradient_sums = vec![[[0.0; 3]; 3]; gradient_nodes];
    let mut skin_counts = vec![0_usize; nodes.len()];
    let skin_c = plane_stress(material[0], material[1]);
    for (skin_index, &index) in regions.faces.iter().enumerate() {
        let face = &faces[index];
        let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
        let local_displacement: [f64; 18] =
            std::array::from_fn(|i| displacement[3 * face[i / 3] as usize + i % 3]);
        let tensors = if let Some((_, skin_quadrature)) = nonlinear {
            skin_quadrature[skin_index].map(|state| tensor_voigt(state.cauchy))
        } else {
            tri6_membrane_stresses(&positions, &local_displacement, &skin_c)
        };
        let gradients = nonlinear.map(|(_, skin_quadrature)| {
            skin_quadrature[skin_index].map(|state| state.deformation_gradient)
        });
        for (point, &natural) in TRI6_MEMBRANE_POINTS.iter().enumerate() {
            let value = von_mises(tensors[point]);
            if value > max_von_mises {
                max_von_mises = value;
                let shape = tri6_values(natural[0], natural[1]);
                max_von_mises_at = std::array::from_fn(|component| {
                    positions
                        .iter()
                        .zip(shape)
                        .map(|(position, value)| value * position[component])
                        .sum()
                });
            }
        }
        for component in 0..6 {
            let nodal = extrapolate(
                std::array::from_fn(|point| tensors[point][component]),
                &extrapolation,
            );
            for (local, &node) in face.iter().enumerate() {
                skin_sums[node as usize][component] += nodal[local];
            }
        }
        if let Some(values) = gradients {
            for row in 0..3 {
                for column in 0..3 {
                    let nodal = extrapolate(
                        std::array::from_fn(|point| values[point][row][column]),
                        &extrapolation,
                    );
                    for (local, node) in face.iter().enumerate() {
                        skin_gradient_sums[*node as usize][row][column] += nodal[local];
                    }
                }
            }
        }
        for node in face {
            skin_counts[*node as usize] += 1;
        }
    }

    let mut regions_at_nodes = vec![Region::Core; nodes.len()];
    let mut stress_components = vec![[0.0; 6]; nodes.len()];
    let mut stress = vec![0.0; nodes.len()];
    let mut deformation_gradients =
        vec![[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]; gradient_nodes];
    for node in 0..nodes.len() {
        if skin_counts[node] > 0 {
            regions_at_nodes[node] = Region::Skin;
            stress_components[node] = skin_sums[node].map(|value| value / skin_counts[node] as f64);
            if nonlinear.is_some() {
                deformation_gradients[node] = skin_gradient_sums[node]
                    .map(|row| row.map(|value| value / skin_counts[node] as f64));
            }
            stress[node] = von_mises(stress_components[node]).max(0.0);
            continue;
        }
        let region = if weights[1][node] > 0.0 { 1 } else { 0 };
        regions_at_nodes[node] = if region == 1 {
            Region::Solid
        } else {
            Region::Core
        };
        let weight = weights[region][node];
        if weight > 0.0 {
            stress_components[node] = component_sums[region][node].map(|value| value / weight);
            if nonlinear.is_some() {
                deformation_gradients[node] =
                    gradient_sums[region][node].map(|row| row.map(|value| value / weight));
            }
            stress[node] = (sums[region][node] / weight).max(0.0);
        }
    }

    Post {
        deformation,
        stress,
        stress_components,
        regions: regions_at_nodes,
        max_deformation,
        max_deformation_at,
        max_von_mises,
        max_von_mises_at,
        deformation_gradients,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn constant_stress_patch_has_the_same_nodal_von_mises_everywhere() {
        let mut nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
        ];
        let source = [[0, 1, 2, 3], [0, 2, 1, 4]];
        let mut edges = BTreeMap::new();
        let mut tets = Vec::new();
        for tet in source {
            let mut quadratic = [0; 10];
            quadratic[..4].copy_from_slice(&tet);
            for (local, &[a, b]) in EDGES.iter().enumerate() {
                let (a, b) = (tet[a], tet[b]);
                let key = (a.min(b), a.max(b));
                let node = *edges.entry(key).or_insert_with(|| {
                    let index = nodes.len() as u32;
                    nodes.push(std::array::from_fn(|component| {
                        0.5 * (nodes[a as usize][component] + nodes[b as usize][component])
                    }));
                    index
                });
                quadratic[local + 4] = node;
            }
            tets.push(quadratic);
        }

        let displacement = nodes
            .iter()
            .flat_map(|p| {
                [
                    0.002 * p[0] + 0.00125 * p[1] - 0.0006 * p[2],
                    0.00125 * p[0] - 0.001 * p[1] + 0.00105 * p[2],
                    -0.0006 * p[0] + 0.00105 * p[1] + 0.0015 * p[2],
                ]
            })
            .collect::<Vec<_>>();
        let result = post_process(&nodes, &tets, &displacement, [2000.0, 0.3, 0.0]);
        assert!(result.max_von_mises > 0.0);
        for &stress in &result.stress {
            assert!(
                (stress - result.max_von_mises).abs() < 2e-11,
                "{stress} != {}",
                result.max_von_mises
            );
        }
    }

    #[test]
    fn quadrature_field_is_recovered_at_all_triangle_nodes() {
        let inverse = triangle_extrapolation();
        let values = TRI6_MEMBRANE_POINTS.map(|point| {
            1.0 + 2.0 * point[0] - point[1] + 3.0 * point[0] * point[1] - 2.0 * point[0].powi(2)
                + 4.0 * point[1].powi(2)
        });
        let nodal = extrapolate(values, &inverse);
        for (node, point) in TRI6_NATURAL_NODES.iter().enumerate() {
            let expected = 1.0 + 2.0 * point[0] - point[1] + 3.0 * point[0] * point[1]
                - 2.0 * point[0].powi(2)
                + 4.0 * point[1].powi(2);
            assert!(
                (nodal[node] - expected).abs() < 2e-13,
                "node {node}: {} != {expected}",
                nodal[node]
            );
        }
    }
}
