use std::sync::OnceLock;

use crate::fem::elastic::{core_material, core_modulus, plane_stress};
use crate::fem::membrane::{TRI6_MEMBRANE_POINTS, tri6_membrane_stresses};
use crate::fem::nonlinear::NonlinearQuadratureState;
use crate::fem::prism::{PENTA15_RECOVERY, penta15_det_j, penta15_stresses, penta15_values};
use crate::fem::quadrature::{PENTA15_POINTS, PENTA15_WEIGHTS, TET10_POINTS, TET10_WEIGHTS};
use crate::fem::shape::{tet10_values, tri6_values};
use crate::fem::{
    SkinRegions,
    element::{tet10_det_j, tet10_stresses},
};
use crate::mesh::Point;
use crate::par::{
    ColoredPtr, color_elements, for_chunks, for_chunks_mut, map_reduce, scatter_colored,
};

struct TetPost {
    region: usize,
    values: [f64; 4],
    plastic_values: [f64; 4],
    component_values: [[f64; 4]; 6],
    gradient_values: Option<[[[f64; 4]; 3]; 3]>,
    volume: f64,
    max_von_mises: f64,
    max_von_mises_at: Point,
}

struct PrismPost {
    values: [f64; 15],
    component_values: [[f64; 15]; 6],
    volume: f64,
    max_von_mises: f64,
    max_von_mises_at: Point,
}

struct SkinPost {
    components: [[f64; 6]; 6],
    plastic_values: [f64; 6],
    gradients: Option<[[[f64; 6]; 3]; 3]>,
    max_von_mises: f64,
    max_von_mises_at: Point,
}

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
    Wall = 0,
    Core = 1,
}

type NonlinearStates<'a> = (
    &'a [[NonlinearQuadratureState; 4]],
    &'a [[NonlinearQuadratureState; 6]],
);

pub struct Post {
    pub deformation: Vec<f64>,
    pub stress: Vec<f64>,
    pub stress_components: Vec<[f64; 6]>,
    pub core_stress_components: Vec<[f64; 6]>,
    pub regions: Vec<Region>,
    pub max_deformation: f64,
    pub max_deformation_at: Point,
    pub max_von_mises: f64,
    pub max_von_mises_at: Point,
    pub deformation_gradients: Vec<[[f64; 3]; 3]>,
    pub core_deformation_gradients: Vec<[[f64; 3]; 3]>,
    pub plastic_strain: Vec<f64>,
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
    post_process_mixed(
        nodes,
        tets,
        &[],
        &vec![true; tets.len()],
        displacement,
        material,
        1.0,
    )
}

pub fn post_process_mixed(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    raw_tets: &[bool],
    displacement: &[f64],
    material: [f64; 3],
    infill: f64,
) -> Post {
    post_process_impl(
        nodes,
        tets,
        prisms,
        raw_tets,
        &[],
        &SkinRegions::solid(),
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
        &[],
        &vec![false; tets.len()],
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
    prisms: &[[u32; 15]],
    raw_tets: &[bool],
    faces: &[[u32; 6]],
    regions: &SkinRegions,
    displacement: &[f64],
    material: [f64; 3],
    infill: f64,
    nonlinear: Option<NonlinearStates<'_>>,
) -> Post {
    assert_eq!(displacement.len(), 3 * nodes.len());
    assert_eq!(regions.thickness.len(), regions.faces.len());
    assert_eq!(raw_tets.len(), tets.len());
    let core_d = core_material(material[0], material[1], infill);
    let raw_d = crate::fem::elastic::isotropic_d(material[0], material[1]);
    let mut deformation = vec![0.0; nodes.len()];
    for_chunks_mut(&mut deformation, 4096, |start, values| {
        for (node, value) in values.iter_mut().enumerate() {
            let node = start + node;
            *value = (0..3)
                .map(|component| displacement[3 * node + component].powi(2))
                .sum::<f64>()
                .sqrt();
        }
    });
    let (max_deformation, max_deformation_at) = map_reduce(
        deformation.len(),
        4096,
        |range| {
            range.fold((0.0_f64, [0.0; 3]), |(maximum, at), node| {
                if deformation[node] > maximum {
                    (deformation[node], nodes[node])
                } else {
                    (maximum, at)
                }
            })
        },
        |left, right| if right.0 > left.0 { right } else { left },
    )
    .unwrap_or_default();

    let mut sums = [vec![0.0; nodes.len()], vec![0.0; nodes.len()]];
    let mut component_sums = [vec![[0.0; 6]; nodes.len()], vec![[0.0; 6]; nodes.len()]];
    let gradient_nodes = if nonlinear.is_some() { nodes.len() } else { 0 };
    let mut gradient_sums = [
        vec![[[0.0; 3]; 3]; gradient_nodes],
        vec![[[0.0; 3]; 3]; gradient_nodes],
    ];
    let mut weights = [vec![0.0; nodes.len()], vec![0.0; nodes.len()]];
    let tet_posts: Vec<_> = (0..tets.len()).map(|_| OnceLock::new()).collect();
    for_chunks(tets.len(), 4096, |range| {
        for index in range {
            let tet = &tets[index];
            let positions: [Point; 10] = std::array::from_fn(|i| nodes[tet[i] as usize]);
            let local_displacement: [f64; 30] =
                std::array::from_fn(|i| displacement[3 * tet[i / 3] as usize + i % 3]);
            let tensors = if let Some((tet_quadrature, _)) = nonlinear {
                tet_quadrature[index].map(|state| tensor_voigt(state.cauchy))
            } else {
                tet10_stresses(
                    &positions,
                    if raw_tets[index] { &raw_d } else { &core_d },
                    &local_displacement,
                )
            };
            let gradients = nonlinear.map(|(tet_quadrature, _)| {
                tet_quadrature[index].map(|state| state.deformation_gradient)
            });
            let quadrature = tensors.map(von_mises);
            let values = corner_values(quadrature);
            let plastic_values = corner_values(nonlinear.map_or([0.0; 4], |(states, _)| {
                states[index].map(|state| state.equivalent_plastic_strain)
            }));
            let component_values: [[f64; 4]; 6] = std::array::from_fn(|component| {
                corner_values(tensors.map(|stress| stress[component]))
            });
            let gradient_values: Option<[[[f64; 4]; 3]; 3]> = gradients.map(|values| {
                std::array::from_fn(|row| {
                    std::array::from_fn(|column| {
                        corner_values(values.map(|gradient| gradient[row][column]))
                    })
                })
            });
            let mut volume = 0.0;
            let mut maximum = (0.0_f64, [0.0; 3]);
            for (point, (&natural, weight)) in TET10_POINTS.iter().zip(TET10_WEIGHTS).enumerate() {
                volume += tet10_det_j(&positions, natural) * weight;
                if quadrature[point] > maximum.0 {
                    let shape = tet10_values(natural[0], natural[1], natural[2]);
                    maximum = (
                        quadrature[point],
                        std::array::from_fn(|component| {
                            positions
                                .iter()
                                .zip(shape)
                                .map(|(position, value)| value * position[component])
                                .sum()
                        }),
                    );
                }
            }
            assert!(
                tet_posts[index]
                    .set(TetPost {
                        region: usize::from(raw_tets[index]),
                        values,
                        plastic_values,
                        component_values,
                        gradient_values,
                        volume,
                        max_von_mises: maximum.0,
                        max_von_mises_at: maximum.1,
                    })
                    .is_ok()
            );
        }
    });
    let tet_posts: Vec<_> = tet_posts
        .into_iter()
        .map(|post| post.into_inner().unwrap())
        .collect();
    let (mut max_von_mises, mut max_von_mises_at) = map_reduce(
        tet_posts.len(),
        4096,
        |range| {
            range.fold((0.0_f64, [0.0; 3]), |maximum, index| {
                let post = &tet_posts[index];
                if post.max_von_mises > maximum.0 {
                    (post.max_von_mises, post.max_von_mises_at)
                } else {
                    maximum
                }
            })
        },
        |left, right| if right.0 > left.0 { right } else { left },
    )
    .unwrap_or_default();
    let [core_sums, solid_sums] = &mut sums;
    let sum_ptrs = [
        ColoredPtr::from_slice(core_sums),
        ColoredPtr::from_slice(solid_sums),
    ];
    let [core_components, solid_components] = &mut component_sums;
    let component_ptrs = [
        ColoredPtr::from_slice(core_components),
        ColoredPtr::from_slice(solid_components),
    ];
    let [core_gradients, solid_gradients] = &mut gradient_sums;
    let gradient_ptrs = [
        ColoredPtr::from_slice(core_gradients),
        ColoredPtr::from_slice(solid_gradients),
    ];
    let [core_weights, solid_weights] = &mut weights;
    let weight_ptrs = [
        ColoredPtr::from_slice(core_weights),
        ColoredPtr::from_slice(solid_weights),
    ];
    let colors = color_elements(tets);
    // SAFETY: Elements in one color have no shared nodes and colors run
    // serially. Every raw access therefore owns its scalar or array slot.
    scatter_colored(&colors, |index| {
        let tet = &tets[index as usize];
        let post = &tet_posts[index as usize];
        let region = post.region;
        let volume = post.volume;
        for corner in 0..4 {
            let node = tet[corner] as usize;
            unsafe {
                *sum_ptrs[region].add(node) += volume * post.values[corner];
                for (component, values) in post.component_values.iter().enumerate() {
                    (*component_ptrs[region].add(node))[component] += volume * values[corner];
                }
                if let Some(values) = &post.gradient_values {
                    for (row, values) in values.iter().enumerate() {
                        for (column, values) in values.iter().enumerate() {
                            (*gradient_ptrs[region].add(node))[row][column] +=
                                volume * values[corner];
                        }
                    }
                }
                *weight_ptrs[region].add(node) += volume;
            }
        }
        for (local, &[a, b]) in EDGES.iter().enumerate() {
            let node = tet[local + 4] as usize;
            unsafe {
                *sum_ptrs[region].add(node) += volume * 0.5 * (post.values[a] + post.values[b]);
                for (component, values) in post.component_values.iter().enumerate() {
                    (*component_ptrs[region].add(node))[component] +=
                        volume * 0.5 * (values[a] + values[b]);
                }
                if let Some(values) = &post.gradient_values {
                    for (row, values) in values.iter().enumerate() {
                        for (column, values) in values.iter().enumerate() {
                            (*gradient_ptrs[region].add(node))[row][column] +=
                                volume * 0.5 * (values[a] + values[b]);
                        }
                    }
                }
                *weight_ptrs[region].add(node) += volume;
            }
        }
    });

    let prism_posts: Vec<_> = (0..prisms.len()).map(|_| OnceLock::new()).collect();
    for_chunks(prisms.len(), 4096, |range| {
        for index in range {
            let prism = &prisms[index];
            let positions = prism.map(|node| nodes[node as usize]);
            let local_displacement: [f64; 45] =
                std::array::from_fn(|i| displacement[3 * prism[i / 3] as usize + i % 3]);
            let tensors = penta15_stresses(&positions, &raw_d, &local_displacement);
            let quadrature = tensors.map(von_mises);
            let values: [f64; 15] = std::array::from_fn(|node| {
                (0..9)
                    .map(|point| PENTA15_RECOVERY[node][point] * quadrature[point])
                    .sum()
            });
            let component_values: [[f64; 15]; 6] = std::array::from_fn(|component| {
                std::array::from_fn(|node| {
                    (0..9)
                        .map(|point| PENTA15_RECOVERY[node][point] * tensors[point][component])
                        .sum()
                })
            });
            let mut volume = 0.0;
            let mut maximum = (0.0_f64, [0.0; 3]);
            for (point, (&natural, weight)) in
                PENTA15_POINTS.iter().zip(PENTA15_WEIGHTS).enumerate()
            {
                volume += penta15_det_j(&positions, natural) * weight;
                if quadrature[point] > maximum.0 {
                    let shape = penta15_values(natural[0], natural[1], natural[2]);
                    maximum = (
                        quadrature[point],
                        std::array::from_fn(|component| {
                            positions
                                .iter()
                                .zip(shape)
                                .map(|(position, value)| value * position[component])
                                .sum()
                        }),
                    );
                }
            }
            assert!(
                prism_posts[index]
                    .set(PrismPost {
                        values,
                        component_values,
                        volume,
                        max_von_mises: maximum.0,
                        max_von_mises_at: maximum.1,
                    })
                    .is_ok()
            );
        }
    });
    let prism_posts: Vec<_> = prism_posts
        .into_iter()
        .map(|post| post.into_inner().unwrap())
        .collect();
    for post in &prism_posts {
        if post.max_von_mises > max_von_mises {
            max_von_mises = post.max_von_mises;
            max_von_mises_at = post.max_von_mises_at;
        }
    }
    let colors = color_elements(prisms);
    // SAFETY: Prisms in one color have no shared nodes and colors run serially.
    scatter_colored(&colors, |index| {
        let prism = &prisms[index as usize];
        let post = &prism_posts[index as usize];
        for (local, &node) in prism.iter().enumerate() {
            let node = node as usize;
            unsafe {
                *sum_ptrs[1].add(node) += post.volume * post.values[local];
                for (component, values) in post.component_values.iter().enumerate() {
                    (*component_ptrs[1].add(node))[component] += post.volume * values[local];
                }
                *weight_ptrs[1].add(node) += post.volume;
            }
        }
    });

    let extrapolation = triangle_extrapolation();
    let mut skin_sums = vec![[0.0; 6]; nodes.len()];
    let mut skin_gradient_sums = vec![[[0.0; 3]; 3]; gradient_nodes];
    let mut skin_counts = vec![0_usize; nodes.len()];
    let skin_c = plane_stress(material[0], material[1]);
    let wall_modulus = material[0] - core_modulus(material[0], infill);
    let membrane_stress_scale = if wall_modulus > 0.0 {
        material[0] / wall_modulus
    } else {
        1.0
    };
    let skin_posts: Vec<_> = (0..regions.faces.len()).map(|_| OnceLock::new()).collect();
    for_chunks(regions.faces.len(), 4096, |range| {
        for skin_index in range {
            let face = &faces[regions.faces[skin_index]];
            let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
            let local_displacement: [f64; 18] =
                std::array::from_fn(|i| displacement[3 * face[i / 3] as usize + i % 3]);
            let tensors = if let Some((_, skin_quadrature)) = nonlinear {
                skin_quadrature[skin_index].map(|state| {
                    tensor_voigt(state.cauchy).map(|value| membrane_stress_scale * value)
                })
            } else {
                tri6_membrane_stresses(&positions, &local_displacement, &skin_c)
            };
            let gradients = nonlinear.map(|(_, skin_quadrature)| {
                skin_quadrature[skin_index].map(|state| state.deformation_gradient)
            });
            let mut maximum = (0.0_f64, [0.0; 3]);
            for (point, &natural) in TRI6_MEMBRANE_POINTS.iter().enumerate() {
                let value = von_mises(tensors[point]);
                if value > maximum.0 {
                    let shape = tri6_values(natural[0], natural[1]);
                    maximum = (
                        value,
                        std::array::from_fn(|component| {
                            positions
                                .iter()
                                .zip(shape)
                                .map(|(position, value)| value * position[component])
                                .sum()
                        }),
                    );
                }
            }
            let plastic_values = nonlinear.map_or([0.0; 6], |(_, states)| {
                extrapolate(
                    states[skin_index].map(|state| state.equivalent_plastic_strain),
                    &extrapolation,
                )
            });
            let component_values: [[f64; 6]; 6] = std::array::from_fn(|component| {
                extrapolate(
                    std::array::from_fn(|point| tensors[point][component]),
                    &extrapolation,
                )
            });
            let components = std::array::from_fn(|local| {
                std::array::from_fn(|component| component_values[component][local])
            });
            let gradients = gradients.map(|values| {
                std::array::from_fn(|row| {
                    std::array::from_fn(|column| {
                        extrapolate(
                            std::array::from_fn(|point| values[point][row][column]),
                            &extrapolation,
                        )
                    })
                })
            });
            assert!(
                skin_posts[skin_index]
                    .set(SkinPost {
                        components,
                        plastic_values,
                        gradients,
                        max_von_mises: maximum.0,
                        max_von_mises_at: maximum.1,
                    })
                    .is_ok()
            );
        }
    });
    let skin_posts: Vec<_> = skin_posts
        .into_iter()
        .map(|post| post.into_inner().unwrap())
        .collect();
    for post in &skin_posts {
        if post.max_von_mises > max_von_mises {
            max_von_mises = post.max_von_mises;
            max_von_mises_at = post.max_von_mises_at;
        }
    }
    let skin_cells: Vec<_> = regions.faces.iter().map(|&index| faces[index]).collect();
    let colors = color_elements(&skin_cells);
    let skin_sum_ptr = ColoredPtr::from_slice(&mut skin_sums);
    let skin_gradient_ptr = ColoredPtr::from_slice(&mut skin_gradient_sums);
    let skin_count_ptr = ColoredPtr::from_slice(&mut skin_counts);
    // SAFETY: Faces in one color have no shared nodes and colors run serially.
    // Every raw access therefore owns its scalar or array slot.
    scatter_colored(&colors, |skin_index| {
        let face = &skin_cells[skin_index as usize];
        let post = &skin_posts[skin_index as usize];
        for (local, &node) in face.iter().enumerate() {
            let node = node as usize;
            unsafe {
                for (component, &value) in post.components[local].iter().enumerate() {
                    (*skin_sum_ptr.add(node))[component] += value;
                }
                if let Some(values) = &post.gradients {
                    for (row, values) in values.iter().enumerate() {
                        for (column, values) in values.iter().enumerate() {
                            (*skin_gradient_ptr.add(node))[row][column] += values[local];
                        }
                    }
                }
                *skin_count_ptr.add(node) += 1;
            }
        }
    });

    let mut regions_at_nodes = vec![Region::Core; nodes.len()];
    for_chunks_mut(&mut regions_at_nodes, 4096, |start, values| {
        for (node, region) in values.iter_mut().enumerate() {
            let node = start + node;
            *region = if skin_counts[node] > 0 || weights[1][node] > 0.0 {
                Region::Wall
            } else {
                Region::Core
            };
        }
    });
    let mut nodal_stress = vec![([0.0; 6], [0.0; 6], 0.0); nodes.len()];
    for_chunks_mut(&mut nodal_stress, 4096, |start, values| {
        for (node, (output_components, core_components, output_stress)) in
            values.iter_mut().enumerate()
        {
            let node = start + node;
            let weight = weights[0][node];
            if weight > 0.0 {
                *core_components = component_sums[0][node].map(|value| value / weight);
                *output_components = *core_components;
                *output_stress = (sums[0][node] / weight).max(0.0);
            }
            if skin_counts[node] == 0 && weights[1][node] > 0.0 {
                let weight = weights[1][node];
                *output_components = component_sums[1][node].map(|value| value / weight);
                *output_stress = (sums[1][node] / weight).max(0.0);
            }
            if skin_counts[node] > 0 {
                let components = skin_sums[node].map(|value| value / skin_counts[node] as f64);
                *output_components = components;
                *output_stress = von_mises(components).max(0.0);
            }
        }
    });
    let mut stress_components = Vec::with_capacity(nodes.len());
    let mut core_stress_components = Vec::with_capacity(nodes.len());
    let mut stress = Vec::with_capacity(nodes.len());
    for (components, core_components, value) in nodal_stress {
        stress_components.push(components);
        core_stress_components.push(core_components);
        stress.push(value);
    }
    let mut deformation_gradients =
        vec![[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]; gradient_nodes];
    for_chunks_mut(&mut deformation_gradients, 4096, |start, values| {
        for (node, gradient) in values.iter_mut().enumerate() {
            let node = start + node;
            if skin_counts[node] > 0 {
                *gradient = skin_gradient_sums[node]
                    .map(|row| row.map(|value| value / skin_counts[node] as f64));
                continue;
            }
            let region = if weights[1][node] > 0.0 { 1 } else { 0 };
            let weight = weights[region][node];
            if weight > 0.0 {
                *gradient = gradient_sums[region][node].map(|row| row.map(|value| value / weight));
            }
        }
    });

    let mut core_deformation_gradients =
        vec![[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]; gradient_nodes];
    for_chunks_mut(&mut core_deformation_gradients, 4096, |start, values| {
        for (node, gradient) in values.iter_mut().enumerate() {
            let node = start + node;
            let weight = weights[0][node];
            if weight > 0.0 {
                *gradient = gradient_sums[0][node].map(|row| row.map(|value| value / weight));
            }
        }
    });

    let mut plastic_sums = vec![0.0; nodes.len()];
    for (tet, post) in tets.iter().zip(&tet_posts) {
        for corner in 0..4 {
            plastic_sums[tet[corner] as usize] += post.volume * post.plastic_values[corner];
        }
        for (local, &[a, b]) in EDGES.iter().enumerate() {
            plastic_sums[tet[local + 4] as usize] +=
                post.volume * 0.5 * (post.plastic_values[a] + post.plastic_values[b]);
        }
    }
    let mut skin_plastic_sums = vec![0.0; nodes.len()];
    for (face, post) in skin_cells.iter().zip(&skin_posts) {
        for (local, &node) in face.iter().enumerate() {
            skin_plastic_sums[node as usize] += post.plastic_values[local];
        }
    }
    let mut plastic_strain = vec![0.0; nodes.len()];
    for_chunks_mut(&mut plastic_strain, 4096, |start, values| {
        for (node, value) in values.iter_mut().enumerate() {
            let node = start + node;
            if skin_counts[node] > 0 {
                *value = (skin_plastic_sums[node] / skin_counts[node] as f64).max(0.0);
            } else if weights[1][node] > 0.0 {
                *value = (plastic_sums[node] / weights[1][node]).max(0.0);
            } else if weights[0][node] > 0.0 {
                *value = (plastic_sums[node] / weights[0][node]).max(0.0);
            }
        }
    });

    Post {
        deformation,
        stress,
        stress_components,
        core_stress_components,
        regions: regions_at_nodes,
        max_deformation,
        max_deformation_at,
        max_von_mises,
        max_von_mises_at,
        deformation_gradients,
        core_deformation_gradients,
        plastic_strain,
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

    #[cfg(feature = "threads")]
    #[test]
    fn parallel_post_is_identical_with_one_four_and_eight_threads() {
        let mut nodes = Vec::new();
        let mut tets = Vec::new();
        for index in 0..20_000 {
            let base = nodes.len() as u32;
            let x = 2.0 * index as f64;
            nodes.extend([
                [x, 0.0, 0.0],
                [x + 1.0, 0.0, 0.0],
                [x, 1.0, 0.0],
                [x, 0.0, 1.0],
            ]);
            let mut tet = [0; 10];
            for (local, node) in tet.iter_mut().take(4).enumerate() {
                *node = base + local as u32;
            }
            for (local, &[a, b]) in EDGES.iter().enumerate() {
                let position = std::array::from_fn(|component| {
                    0.5 * (nodes[base as usize + a][component]
                        + nodes[base as usize + b][component])
                });
                nodes.push(position);
                tet[local + 4] = base + local as u32 + 4;
            }
            tets.push(tet);
        }
        let displacement: Vec<_> = nodes
            .iter()
            .flat_map(|point| {
                [
                    0.002 * point[0] + 0.001 * point[1],
                    -0.001 * point[0] + 0.003 * point[2],
                    0.0005 * point[1] - 0.002 * point[2],
                ]
            })
            .collect();
        let run = || {
            post_process_mixed(
                &nodes,
                &tets,
                &[],
                &vec![false; tets.len()],
                &displacement,
                [2000.0, 0.3, 0.0],
                1.0,
            )
        };
        let serial = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap()
            .install(run);
        for threads in [4, 8] {
            let actual = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(run);
            assert_eq!(actual.deformation, serial.deformation);
            assert_eq!(actual.stress, serial.stress);
            assert_eq!(actual.stress_components, serial.stress_components);
            assert_eq!(actual.regions, serial.regions);
            assert_eq!(actual.max_deformation, serial.max_deformation);
            assert_eq!(actual.max_deformation_at, serial.max_deformation_at);
            assert_eq!(actual.max_von_mises, serial.max_von_mises);
            assert_eq!(actual.max_von_mises_at, serial.max_von_mises_at);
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
