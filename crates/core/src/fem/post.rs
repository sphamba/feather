use std::sync::OnceLock;

use crate::fem::analysis::elastic::{INFILL_MODULUS_N, Layered, core_material, part_d};
use crate::fem::analysis::nonlinear::NonlinearQuadratureState;
use crate::fem::element::prism::{
    PENTA15_RECOVERY, penta15_det_j, penta15_stresses, penta15_values,
};
use crate::fem::element::pyramid::{pyra13_det_j, pyra13_stresses, pyra13_values};
use crate::fem::element::quadrature::{
    PENTA15_POINTS, PENTA15_WEIGHTS, PYRA13_POINTS, PYRA13_WEIGHTS, TET10_POINTS, TET10_WEIGHTS,
};
use crate::fem::{
    element::{shape::tet10_values, tet10_det_j, tet10_stresses},
    is_raw,
};
use crate::mesh::Point;
use crate::util::par::{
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

struct SolidPost<const N: usize> {
    region: usize,
    values: [f64; N],
    plastic_values: [f64; N],
    component_values: [[f64; N]; 6],
    gradient_values: Option<[[[f64; N]; 3]; 3]>,
    volume: f64,
    max_von_mises: f64,
    max_von_mises_at: Point,
}

type PrismPost = SolidPost<15>;
type PyramidPost = SolidPost<13>;

const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Region {
    Wall = 0,
    Core = 1,
}

type NonlinearStates<'a> = (
    &'a [[NonlinearQuadratureState; 4]],
    &'a [[NonlinearQuadratureState; 9]],
    &'a [[NonlinearQuadratureState; 36]],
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

pub(crate) fn von_mises(stress: [f64; 6]) -> f64 {
    (0.5 * ((stress[0] - stress[1]).powi(2)
        + (stress[1] - stress[2]).powi(2)
        + (stress[2] - stress[0]).powi(2))
        + 3.0 * (stress[3].powi(2) + stress[4].powi(2) + stress[5].powi(2)))
    .sqrt()
}

fn corner_values(quadrature: [f64; 4]) -> [f64; 4] {
    // The four values fit a linear barycentric field, docs/design/0003-fem-linear.md section 10.
    let a = TET10_POINTS[0][0];
    let b = 1.0 - 3.0 * a;
    let sum = quadrature.iter().sum::<f64>();
    quadrature.map(|value| (value - a * sum) / (b - a))
}

fn prism_values(quadrature: [f64; 9]) -> [f64; 15] {
    std::array::from_fn(|node| {
        (0..9)
            .map(|point| PENTA15_RECOVERY[node][point] * quadrature[point])
            .sum()
    })
}

const PYRAMID_NODES: [[f64; 3]; 13] = [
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

fn lagrange<const N: usize>(x: f64, nodes: [f64; N]) -> [f64; N] {
    std::array::from_fn(|i| {
        (0..N)
            .filter(|&j| j != i)
            .map(|j| (x - nodes[j]) / (nodes[i] - nodes[j]))
            .product()
    })
}

fn pyramid_values(quadrature: [f64; 36]) -> [f64; 13] {
    const U: [f64; 3] = [-0.7745966692414834, 0.0, 0.7745966692414834];
    const Z: [f64; 4] = [
        0.06943184420297371,
        0.33000947820757187,
        0.6699905217924281,
        0.9305681557970263,
    ];
    std::array::from_fn(|node| {
        let [x, y, z] = PYRAMID_NODES[node];
        let q = 1.0 - z;
        let u = lagrange(if q == 0.0 { 0.0 } else { x / q }, U);
        let v = lagrange(if q == 0.0 { 0.0 } else { y / q }, U);
        let w = lagrange(z, Z);
        let mut value = 0.0;
        for k in 0..4 {
            for j in 0..3 {
                for i in 0..3 {
                    value += u[i] * v[j] * w[k] * quadrature[9 * k + 3 * j + i];
                }
            }
        }
        value
    })
}

#[allow(clippy::too_many_arguments)]
fn solid_post<const N: usize, const Q: usize>(
    region: usize,
    cell: &[u32; N],
    nodes: &[Point],
    tensors: [[f64; 6]; Q],
    plastic: [f64; Q],
    gradients: Option<[[[f64; 3]; 3]; Q]>,
    points: &[[f64; 3]; Q],
    weights: &[f64; Q],
    det_j: fn(&[Point; N], [f64; 3]) -> f64,
    shape: fn(f64, f64, f64) -> [f64; N],
    recover: fn([f64; Q]) -> [f64; N],
) -> SolidPost<N> {
    let positions = cell.map(|node| nodes[node as usize]);
    let quadrature = tensors.map(von_mises);
    let plastic_values = recover(plastic);
    let component_values: [[f64; N]; 6] =
        std::array::from_fn(|component| recover(tensors.map(|stress| stress[component])));
    let gradient_values = gradients.map(|values| {
        std::array::from_fn(|row| {
            std::array::from_fn(|column| recover(values.map(|gradient| gradient[row][column])))
        })
    });
    let mut volume = 0.0;
    let mut maximum = (0.0_f64, [0.0; 3]);
    for (point, (&natural, weight)) in points.iter().zip(weights).enumerate() {
        volume += det_j(&positions, natural) * weight;
        if quadrature[point] > maximum.0 {
            let shape = shape(natural[0], natural[1], natural[2]);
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
    SolidPost {
        region,
        values: recover(quadrature),
        plastic_values,
        component_values,
        gradient_values,
        volume,
        max_von_mises: maximum.0,
        max_von_mises_at: maximum.1,
    }
}

fn scatter_solid_post<const N: usize>(
    cells: &[[u32; N]],
    posts: &[SolidPost<N>],
    sum_ptrs: &[ColoredPtr<f64>; 2],
    component_ptrs: &[ColoredPtr<[f64; 6]>; 2],
    gradient_ptrs: &[ColoredPtr<[[f64; 3]; 3]>; 2],
    weight_ptrs: &[ColoredPtr<f64>; 2],
) {
    scatter_colored(&color_elements(cells), |index| {
        let cell = &cells[index as usize];
        let post = &posts[index as usize];
        for (local, &node) in cell.iter().enumerate() {
            let node = node as usize;
            // SAFETY: `add` checks the bounds. The sums stay borrowed for the scatter. Cells in
            // one color have no shared nodes and colors run serially, thus no other thread
            // accesses this node.
            unsafe {
                let region = post.region;
                *sum_ptrs[region].add(node) += post.volume * post.values[local];
                for (component, values) in post.component_values.iter().enumerate() {
                    (*component_ptrs[region].add(node))[component] += post.volume * values[local];
                }
                if let Some(values) = &post.gradient_values {
                    for (row, values) in values.iter().enumerate() {
                        for (column, values) in values.iter().enumerate() {
                            (*gradient_ptrs[region].add(node))[row][column] +=
                                post.volume * values[local];
                        }
                    }
                }
                *weight_ptrs[region].add(node) += post.volume;
            }
        }
    });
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
        &[],
        &vec![true; tets.len()],
        displacement,
        [material[0], material[1], material[2], INFILL_MODULUS_N],
        None,
        1.0,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn post_process_mixed(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    displacement: &[f64],
    material: [f64; 4],
    layered: Option<Layered>,
    infill: f64,
) -> Post {
    post_process_impl(
        nodes,
        tets,
        prisms,
        pyramids,
        raw_cells,
        displacement,
        material,
        layered,
        infill,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn post_process_nonlinear(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    displacement: &[f64],
    material: [f64; 4],
    infill: f64,
    tet_quadrature: &[[NonlinearQuadratureState; 4]],
    prism_quadrature: &[[NonlinearQuadratureState; 9]],
    pyramid_quadrature: &[[NonlinearQuadratureState; 36]],
) -> Post {
    post_process_impl(
        nodes,
        tets,
        prisms,
        pyramids,
        raw_cells,
        displacement,
        material,
        None,
        infill,
        Some((tet_quadrature, prism_quadrature, pyramid_quadrature)),
    )
}

#[allow(clippy::too_many_arguments)]
fn post_process_impl(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    displacement: &[f64],
    material: [f64; 4],
    layered: Option<Layered>,
    infill: f64,
    nonlinear: Option<NonlinearStates<'_>>,
) -> Post {
    assert_eq!(displacement.len(), 3 * nodes.len());
    if let Some((tet_quadrature, prism_quadrature, pyramid_quadrature)) = nonlinear {
        assert_eq!(tet_quadrature.len(), tets.len());
        assert_eq!(prism_quadrature.len(), prisms.len());
        assert_eq!(pyramid_quadrature.len(), pyramids.len());
    }
    let core_d = core_material(material[0], material[1], infill, material[3], layered);
    let raw_d = part_d(material[0], material[1], layered);
    let d = |cell: usize| {
        if is_raw(raw_cells, cell) {
            &raw_d
        } else {
            &core_d
        }
    };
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
            let positions = tet.map(|node| nodes[node as usize]);
            let local_displacement: [f64; 30] =
                std::array::from_fn(|i| displacement[3 * tet[i / 3] as usize + i % 3]);
            let tensors = if let Some((tet_quadrature, ..)) = nonlinear {
                tet_quadrature[index].map(|state| tensor_voigt(state.cauchy))
            } else {
                tet10_stresses(&positions, d(index), &local_displacement)
            };
            let gradients = nonlinear.map(|(tet_quadrature, ..)| {
                tet_quadrature[index].map(|state| state.deformation_gradient)
            });
            let quadrature = tensors.map(von_mises);
            let values = corner_values(quadrature);
            let plastic_values = corner_values(nonlinear.map_or([0.0; 4], |(states, ..)| {
                states[index].map(|state| state.equivalent_plastic_strain)
            }));
            let component_values: [[f64; 4]; 6] = std::array::from_fn(|component| {
                corner_values(tensors.map(|stress| stress[component]))
            });
            let gradient_values = gradients.map(|values| {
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
                        region: usize::from(is_raw(raw_cells, index)),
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
        .map(|post| post.into_inner().expect("each element is computed once"))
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
    scatter_colored(&color_elements(tets), |index| {
        let tet = &tets[index as usize];
        let post = &tet_posts[index as usize];
        let region = post.region;
        let volume = post.volume;
        for corner in 0..4 {
            let node = tet[corner] as usize;
            // SAFETY: `add` checks the bounds. The sums stay borrowed for the scatter. Cells in
            // one color have no shared nodes and colors run serially, thus no other thread
            // accesses this node.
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
            // SAFETY: `add` checks the bounds. The sums stay borrowed for the scatter. Cells in
            // one color have no shared nodes and colors run serially, thus no other thread
            // accesses this node.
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
            let tensors = if let Some((_, prism_quadrature, _)) = nonlinear {
                prism_quadrature[index].map(|state| tensor_voigt(state.cauchy))
            } else {
                penta15_stresses(&positions, d(tets.len() + index), &local_displacement)
            };
            let gradients = nonlinear.map(|(_, prism_quadrature, _)| {
                prism_quadrature[index].map(|state| state.deformation_gradient)
            });
            let plastic = nonlinear.map_or([0.0; 9], |(_, states, _)| {
                states[index].map(|state| state.equivalent_plastic_strain)
            });
            assert!(
                prism_posts[index]
                    .set(solid_post(
                        usize::from(is_raw(raw_cells, tets.len() + index)),
                        prism,
                        nodes,
                        tensors,
                        plastic,
                        gradients,
                        &PENTA15_POINTS,
                        &PENTA15_WEIGHTS,
                        penta15_det_j,
                        penta15_values,
                        prism_values,
                    ))
                    .is_ok()
            );
        }
    });
    let prism_posts: Vec<PrismPost> = prism_posts
        .into_iter()
        .map(|post| post.into_inner().expect("each element is computed once"))
        .collect();
    for post in &prism_posts {
        if post.max_von_mises > max_von_mises {
            max_von_mises = post.max_von_mises;
            max_von_mises_at = post.max_von_mises_at;
        }
    }
    let pyramid_posts: Vec<_> = (0..pyramids.len()).map(|_| OnceLock::new()).collect();
    for_chunks(pyramids.len(), 4096, |range| {
        for index in range {
            let pyramid = &pyramids[index];
            let positions = pyramid.map(|node| nodes[node as usize]);
            let local_displacement: [f64; 39] =
                std::array::from_fn(|i| displacement[3 * pyramid[i / 3] as usize + i % 3]);
            let tensors = if let Some((_, _, pyramid_quadrature)) = nonlinear {
                pyramid_quadrature[index].map(|state| tensor_voigt(state.cauchy))
            } else {
                pyra13_stresses(
                    &positions,
                    d(tets.len() + prisms.len() + index),
                    &local_displacement,
                )
            };
            let plastic = nonlinear.map_or([0.0; 36], |(_, _, states)| {
                states[index].map(|state| state.equivalent_plastic_strain)
            });
            let gradients = nonlinear.map(|(_, _, pyramid_quadrature)| {
                pyramid_quadrature[index].map(|state| state.deformation_gradient)
            });
            assert!(
                pyramid_posts[index]
                    .set(solid_post(
                        usize::from(is_raw(raw_cells, tets.len() + prisms.len() + index)),
                        pyramid,
                        nodes,
                        tensors,
                        plastic,
                        gradients,
                        &PYRA13_POINTS,
                        &PYRA13_WEIGHTS,
                        pyra13_det_j,
                        pyra13_values,
                        pyramid_values,
                    ))
                    .is_ok()
            );
        }
    });
    let pyramid_posts: Vec<PyramidPost> = pyramid_posts
        .into_iter()
        .map(|post| post.into_inner().expect("each element is computed once"))
        .collect();
    for post in &pyramid_posts {
        if post.max_von_mises > max_von_mises {
            max_von_mises = post.max_von_mises;
            max_von_mises_at = post.max_von_mises_at;
        }
    }
    scatter_solid_post(
        prisms,
        &prism_posts,
        &sum_ptrs,
        &component_ptrs,
        &gradient_ptrs,
        &weight_ptrs,
    );
    scatter_solid_post(
        pyramids,
        &pyramid_posts,
        &sum_ptrs,
        &component_ptrs,
        &gradient_ptrs,
        &weight_ptrs,
    );

    let mut regions_at_nodes = vec![Region::Core; nodes.len()];
    let mut nodal_stress = vec![([0.0; 6], [0.0; 6], 0.0); nodes.len()];
    let mut deformation_gradients =
        vec![[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]; gradient_nodes];
    let mut core_deformation_gradients = deformation_gradients.clone();
    let mut plastic_sums = [vec![0.0; nodes.len()], vec![0.0; nodes.len()]];
    for (tet, post) in tets.iter().zip(&tet_posts) {
        for corner in 0..4 {
            plastic_sums[post.region][tet[corner] as usize] +=
                post.volume * post.plastic_values[corner];
        }
        for (local, &[a, b]) in EDGES.iter().enumerate() {
            plastic_sums[post.region][tet[local + 4] as usize] +=
                post.volume * 0.5 * (post.plastic_values[a] + post.plastic_values[b]);
        }
    }
    for (prism, post) in prisms.iter().zip(&prism_posts) {
        for (local, &node) in prism.iter().enumerate() {
            plastic_sums[post.region][node as usize] += post.volume * post.plastic_values[local];
        }
    }
    for (pyramid, post) in pyramids.iter().zip(&pyramid_posts) {
        for (local, &node) in pyramid.iter().enumerate() {
            plastic_sums[post.region][node as usize] += post.volume * post.plastic_values[local];
        }
    }
    let mut plastic_strain = vec![0.0; nodes.len()];
    for (node, region) in regions_at_nodes.iter_mut().enumerate() {
        let raw = weights[1][node] > 0.0;
        let primary = usize::from(raw);
        *region = if raw { Region::Wall } else { Region::Core };
        let core_weight = weights[0][node];
        if core_weight > 0.0 {
            nodal_stress[node].1 = component_sums[0][node].map(|value| value / core_weight);
            if nonlinear.is_some() {
                core_deformation_gradients[node] =
                    gradient_sums[0][node].map(|row| row.map(|value| value / core_weight));
            }
        }
        let weight = weights[primary][node];
        if weight > 0.0 {
            nodal_stress[node].0 = component_sums[primary][node].map(|value| value / weight);
            nodal_stress[node].2 = (sums[primary][node] / weight).max(0.0);
            if nonlinear.is_some() {
                deformation_gradients[node] =
                    gradient_sums[primary][node].map(|row| row.map(|value| value / weight));
            }
            plastic_strain[node] = (plastic_sums[primary][node] / weight).max(0.0);
        } else if core_weight > 0.0 {
            nodal_stress[node].0 = nodal_stress[node].1;
            nodal_stress[node].2 = (sums[0][node] / core_weight).max(0.0);
        }
    }
    let mut stress_components = Vec::with_capacity(nodes.len());
    let mut core_stress_components = Vec::with_capacity(nodes.len());
    let mut stress = Vec::with_capacity(nodes.len());
    for (components, core_components, value) in nodal_stress {
        stress_components.push(components);
        core_stress_components.push(core_components);
        stress.push(value);
    }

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
                &[],
                &vec![false; tets.len()],
                &displacement,
                [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
                None,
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
}
