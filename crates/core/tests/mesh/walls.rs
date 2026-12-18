use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use crate::common;
use common::layered_mesh;
use feather_core::fem::analysis::elastic::{
    INFILL_MODULUS_N, INFILL_STRENGTH_N, core_material, core_modulus, isotropic_d,
};
use feather_core::fem::analysis::nonlinear::{
    NonlinearSolution, penta15_nonlinear, solve_nonlinear_mixed, tet10_nonlinear,
};
use feather_core::fem::model::loads::{Load, mixed_load_vector};
use feather_core::fem::model::supports::Supports;
use feather_core::fem::post::{Region, post_process_mixed, post_process_nonlinear};
use feather_core::fem::{
    Faces, analysis::buckling, solve_linear, solve_linear_contact_mixed, solve_linear_mixed,
};
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl::{Mesh as StlMesh, parse};
use feather_core::mesh::layer::LayerMesh;
use feather_core::mesh::layer::sweep::swept_mesh;
use feather_core::mesh::{Lock, Params, Point, TetMesh, boundary_triangles, mesh};

const HEX_TETS: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 3, 2, 7],
    [0, 2, 6, 7],
    [0, 6, 4, 7],
    [0, 4, 5, 7],
    [0, 5, 1, 7],
];

struct Tet10 {
    nodes: Vec<Point>,
    tets: Vec<[u32; 10]>,
    faces: Vec<[u32; 6]>,
    face_ids: Vec<u32>,
}

fn linear_box(dimensions: [f64; 3], counts: [usize; 3]) -> TetMesh {
    let [nx, ny, nz] = counts;
    let corner = |i, j, k| (i + (nx + 1) * (j + (ny + 1) * k)) as u32;
    let mut nodes = Vec::new();
    for k in 0..=nz {
        for j in 0..=ny {
            for i in 0..=nx {
                nodes.push([
                    dimensions[0] * i as f64 / nx as f64,
                    dimensions[1] * j as f64 / ny as f64,
                    dimensions[2] * k as f64 / nz as f64,
                ]);
            }
        }
    }
    let mut tets = Vec::new();
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let hex = [
                    corner(i, j, k),
                    corner(i + 1, j, k),
                    corner(i, j + 1, k),
                    corner(i + 1, j + 1, k),
                    corner(i, j, k + 1),
                    corner(i + 1, j, k + 1),
                    corner(i, j + 1, k + 1),
                    corner(i + 1, j + 1, k + 1),
                ];
                tets.extend(HEX_TETS.iter().map(|tet| tet.map(|node| hex[node])));
            }
        }
    }
    let boundary = boundary_triangles(&tets);
    let face_ids = boundary
        .iter()
        .map(|face| {
            let center: Point = std::array::from_fn(|component| {
                face.iter()
                    .map(|&node| nodes[node as usize][component])
                    .sum::<f64>()
                    / 3.0
            });
            if center[0].abs() < 1e-10 {
                0
            } else if (center[0] - dimensions[0]).abs() < 1e-10 {
                1
            } else if center[1].abs() < 1e-10 {
                2
            } else if (center[1] - dimensions[1]).abs() < 1e-10 {
                3
            } else if center[2].abs() < 1e-10 {
                4
            } else {
                assert!((center[2] - dimensions[2]).abs() < 1e-10);
                5
            }
        })
        .collect();
    TetMesh {
        locks: box_locks(&box_geometry(dimensions), &nodes, dimensions),
        nodes,
        tets,
        boundary_face_ids: face_ids,
        warnings: vec![],
        passes: 1,
        conflict_counts: BTreeMap::new(),
    }
}

fn box_geometry(dimensions: [f64; 3]) -> Geometry {
    Geometry::from_mesh(StlMesh {
        vertices: [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
        ]
        .map(|point| std::array::from_fn(|axis| point[axis] * dimensions[axis]))
        .to_vec(),
        triangles: vec![
            [0, 2, 1],
            [1, 2, 3],
            [4, 5, 6],
            [5, 7, 6],
            [0, 1, 4],
            [1, 5, 4],
            [2, 6, 3],
            [3, 6, 7],
            [0, 4, 2],
            [2, 4, 6],
            [1, 3, 5],
            [3, 7, 5],
        ],
    })
}

fn box_locks(geometry: &Geometry, nodes: &[Point], dimensions: [f64; 3]) -> Vec<Lock> {
    nodes
        .iter()
        .map(|point| {
            if let Some(corner) = geometry
                .vertices
                .iter()
                .position(|vertex| geometry.mesh.vertices[vertex.point as usize] == *point)
            {
                return Lock::Corner(corner as u32);
            }
            let fixed: Vec<_> = (0..3)
                .filter(|&axis| point[axis] == 0.0 || point[axis] == dimensions[axis])
                .collect();
            if fixed.len() >= 2
                && let Some(edge) = geometry.edges.iter().position(|edge| {
                    edge.points.iter().all(|&point_id| {
                        let vertex = geometry.mesh.vertices[point_id as usize];
                        fixed.iter().all(|&axis| vertex[axis] == point[axis])
                    })
                })
            {
                return Lock::Edge(edge as u32);
            }
            if let Some(face) = fixed.first().and_then(|&axis| {
                geometry.faces.iter().position(|face| {
                    face.triangles.iter().all(|&triangle| {
                        geometry.mesh.triangles[triangle as usize]
                            .iter()
                            .all(|&point_id| {
                                geometry.mesh.vertices[point_id as usize][axis] == point[axis]
                            })
                    })
                })
            }) {
                return Lock::Face(face as u32);
            }
            Lock::Free
        })
        .collect()
}

/// The layered mesh of a box with the size of `cells` cells along x.
fn wall_box(dimensions: [f64; 3], cells: usize, thickness: f64) -> LayerMesh {
    let geometry = box_geometry(dimensions);
    let params = Params {
        h_global: dimensions[0] / cells as f64,
        ..Params::default()
    };
    let mut mesh =
        layered_mesh(&geometry, &params, None, thickness, &mut |_, _| {}).expect("box wall layer");
    box_face_ids(&mut mesh, dimensions);
    mesh
}

/// Sets the face ids of a box mesh: 0 and 1 at x = 0 and x = max, then y, then z.
fn box_face_ids(mesh: &mut LayerMesh, dimensions: [f64; 3]) {
    let corners =
        (mesh.faces.iter().map(|face| &face[..3])).chain(mesh.quads.iter().map(|quad| &quad[..4]));
    for (face, id) in corners.zip(&mut mesh.face_ids) {
        let center: Point = std::array::from_fn(|axis| {
            face.iter()
                .map(|&node| mesh.nodes[node as usize][axis])
                .sum::<f64>()
                / face.len() as f64
        });
        *id = if center[0].abs() < 1e-10 {
            0
        } else if (center[0] - dimensions[0]).abs() < 1e-10 {
            1
        } else if center[1].abs() < 1e-10 {
            2
        } else if (center[1] - dimensions[1]).abs() < 1e-10 {
            3
        } else if center[2].abs() < 1e-10 {
            4
        } else {
            assert!((center[2] - dimensions[2]).abs() < 1e-10);
            5
        };
    }
}

fn solid_box(dimensions: [f64; 3], counts: [usize; 3]) -> Tet10 {
    let linear = linear_box(dimensions, counts);
    let geometry = box_geometry(dimensions);
    let mesh = feather_core::mesh::tet10::tet10(&linear, &geometry, &Bvh::new(&geometry.mesh));
    Tet10 {
        nodes: mesh.nodes,
        tets: mesh.tets,
        faces: mesh.faces,
        face_ids: mesh.face_ids,
    }
}

fn solve(mesh: &LayerMesh, infill: f64, load: [f64; 3]) -> Vec<f64> {
    let loads = [Load::Force {
        faces: vec![1],
        f: load,
    }];
    let supports = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    solve_linear_mixed(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        Faces::new(&mesh.faces, &mesh.quads),
        &mesh.face_ids,
        &mesh.locks,
        None,
        &mesh.raw_tets,
        infill,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        [0.0; 3],
        &supports,
        &loads,
        &mut |_, _, _| {},
    )
    .unwrap()
}

fn solve_nonlinear_wall(
    mesh: &LayerMesh,
    infill: f64,
    load: [f64; 3],
    large_strain: bool,
    plasticity: bool,
    progress: &mut dyn FnMut(&str, usize, f64, f64) -> bool,
) -> Result<NonlinearSolution, String> {
    solve_nonlinear_mixed(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &mesh.raw_tets,
        Faces::new(&mesh.faces, &mesh.quads),
        &mesh.face_ids,
        &mesh.locks,
        None,
        infill,
        [
            2000.0,
            0.3,
            0.0,
            0.005,
            100.0,
            INFILL_STRENGTH_N,
            INFILL_MODULUS_N,
        ],
        None,
        [0.0; 3],
        &Supports {
            fixed_faces: vec![0],
            ..Supports::default()
        },
        &[Load::Force {
            faces: vec![1],
            f: load,
        }],
        true,
        large_strain,
        plasticity,
        progress,
    )
}

fn tip_average(faces: Faces<'_>, face_ids: &[u32], displacement: &[f64], component: usize) -> f64 {
    let nodes: BTreeSet<_> = faces
        .iter()
        .zip(face_ids)
        .filter(|(_, id)| **id == 1)
        .flat_map(|(face, _)| face.iter().copied())
        .collect();
    nodes
        .iter()
        .map(|&node| displacement[3 * node as usize + component])
        .sum::<f64>()
        / nodes.len() as f64
}

fn pyramid_patch() -> LayerMesh {
    let nodes = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [0.5, -1.0, 0.5],
        [0.5, -1.0, 0.0],
        [0.5, 0.0, 0.0],
        [0.5, 0.5, 0.0],
        [0.0, 0.5, 0.0],
        [0.5, 0.0, 1.0],
        [0.5, 0.5, 1.0],
        [0.0, 0.5, 1.0],
        [0.0, 0.0, 0.5],
        [1.0, 0.0, 0.5],
        [0.0, 1.0, 0.5],
        [0.25, -0.5, 0.25],
        [0.75, -0.5, 0.25],
        [0.75, -0.5, 0.75],
        [0.25, -0.5, 0.75],
        [0.25, -0.5, 0.0],
        [0.75, -0.5, 0.0],
        [0.5, -1.0, 0.25],
    ];
    let prisms = vec![[0, 2, 1, 3, 5, 4, 10, 9, 8, 13, 12, 11, 14, 16, 15]];
    let pyramids = vec![[0, 1, 4, 3, 6, 8, 15, 11, 14, 17, 18, 19, 20]];
    let tets = vec![[0, 1, 6, 7, 8, 18, 17, 21, 22, 23]];
    let shared_base = [0, 1, 4, 3, 8, 15, 11, 14];
    assert_eq!(
        [
            prisms[0][0],
            prisms[0][2],
            prisms[0][5],
            prisms[0][3],
            prisms[0][8],
            prisms[0][14],
            prisms[0][11],
            prisms[0][12]
        ],
        shared_base
    );
    assert_eq!(
        [
            pyramids[0][0],
            pyramids[0][1],
            pyramids[0][2],
            pyramids[0][3],
            pyramids[0][5],
            pyramids[0][6],
            pyramids[0][7],
            pyramids[0][8]
        ],
        shared_base
    );
    let shared_triangle = [
        pyramids[0][0],
        pyramids[0][1],
        pyramids[0][4],
        pyramids[0][5],
        pyramids[0][10],
        pyramids[0][9],
    ];
    assert_eq!(
        [
            tets[0][0], tets[0][1], tets[0][2], tets[0][4], tets[0][5], tets[0][6]
        ],
        shared_triangle
    );
    LayerMesh {
        locks: vec![Lock::Free; nodes.len()],
        nodes,
        tets,
        raw_prisms: vec![true; prisms.len()],
        raw_pyramids: vec![true; pyramids.len()],
        prisms,
        pyramids,
        raw_tets: vec![true],
        faces: vec![[0, 2, 1, 10, 9, 8], [1, 6, 7, 18, 23, 22]],
        face_ids: vec![0, 1],
        quads: vec![],
        wall_volume: 0.0,
        core_volume: 0.0,
        warnings: vec![],
    }
}

fn pyramid_patch_supports() -> Supports {
    Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    }
}

fn pyramid_patch_load() -> [Load; 1] {
    [Load::Force {
        faces: vec![1],
        f: [0.0, 0.0, 0.1],
    }]
}

#[test]
fn hand_built_mixed_patch_has_exact_constant_strain() {
    let mesh = pyramid_patch();
    let displacement: Vec<_> = mesh
        .nodes
        .iter()
        .flat_map(|p| {
            [
                0.002 * p[0] + 0.00125 * p[1] - 0.0006 * p[2],
                0.00125 * p[0] - 0.001 * p[1] + 0.00105 * p[2],
                -0.0006 * p[0] + 0.00105 * p[1] + 0.0015 * p[2],
            ]
        })
        .collect();
    let result = post_process_mixed(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &mesh.raw_tets,
        &displacement,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        None,
        1.0,
    );
    let prism = mesh.prisms[0].map(|node| mesh.nodes[node as usize]);
    let prism_volume: f64 = feather_core::fem::element::quadrature::PENTA15_POINTS
        .iter()
        .zip(feather_core::fem::element::quadrature::PENTA15_WEIGHTS)
        .map(|(&point, weight)| {
            weight * feather_core::fem::element::prism::penta15_det_j(&prism, point)
        })
        .sum();
    let pyramid = mesh.pyramids[0].map(|node| mesh.nodes[node as usize]);
    let pyramid_volume: f64 = feather_core::fem::element::quadrature::PYRA13_POINTS
        .iter()
        .zip(feather_core::fem::element::quadrature::PYRA13_WEIGHTS)
        .map(|(&point, weight)| {
            weight * feather_core::fem::element::pyramid::pyra13_det_j(&pyramid, point)
        })
        .sum();
    assert!(prism_volume > 0.0, "prism volume {prism_volume}");
    assert!(pyramid_volume > 0.0, "pyramid volume {pyramid_volume}");
    let d = isotropic_d(2000.0, 0.3);
    let strain = [0.002, -0.001, 0.0015, 0.0021, -0.0012, 0.0025];
    let expected: [f64; 6] =
        std::array::from_fn(|row| (0..6).map(|column| d[row][column] * strain[column]).sum());
    for node in 0..mesh.nodes.len() {
        assert_eq!(result.regions[node], Region::Wall, "node {node}");
        for component in 0..6 {
            assert!(
                (result.stress_components[node][component] - expected[component]).abs() < 2e-11,
                "node {node}, component {component}: {} != {}",
                result.stress_components[node][component],
                expected[component]
            );
        }
    }
}

#[test]
fn pyramid_nonlinear_solve_and_post_use_the_mixed_patch() {
    let mesh = pyramid_patch();
    let linear = solve_linear_contact_mixed(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        Faces::new(&mesh.faces, &mesh.quads),
        &mesh.face_ids,
        &mesh.locks,
        None,
        &mesh.raw_tets,
        1.0,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        None,
        [0.0; 3],
        &pyramid_patch_supports(),
        &pyramid_patch_load(),
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let nonlinear = solve_nonlinear_mixed(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &mesh.raw_tets,
        Faces::new(&mesh.faces, &mesh.quads),
        &mesh.face_ids,
        &mesh.locks,
        None,
        1.0,
        [
            2000.0,
            0.3,
            0.0,
            1.0,
            0.0,
            INFILL_STRENGTH_N,
            INFILL_MODULUS_N,
        ],
        None,
        [0.0; 3],
        &pyramid_patch_supports(),
        &pyramid_patch_load(),
        false,
        false,
        false,
        &mut |_, _, _, _| false,
    )
    .unwrap();
    assert_eq!(nonlinear.pyramid_quadrature.len(), 1);
    assert_eq!(nonlinear.pyramid_history.len(), 1);
    let difference = nonlinear
        .contact
        .displacement
        .iter()
        .zip(linear.displacement)
        .map(|(actual, expected)| (actual - expected).abs())
        .fold(0.0_f64, f64::max);
    assert!(difference < 1e-6, "displacement difference {difference}");
    let post = post_process_nonlinear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &mesh.raw_tets,
        &nonlinear.contact.displacement,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        1.0,
        &nonlinear.tet_quadrature,
        &nonlinear.prism_quadrature,
        &nonlinear.pyramid_quadrature,
    );
    assert!(
        post.stress_components
            .iter()
            .flatten()
            .all(|v| v.is_finite())
    );
    assert!(post.regions.iter().all(|&region| region == Region::Wall));
}

#[test]
fn mixed_constant_strain_patch_uses_each_material_without_a_scale() {
    const INFILL: f64 = 0.3;
    let mesh = wall_box([4.0, 3.0, 2.0], 2, 0.2);
    let strain = 0.001;
    let displacement: Vec<_> = mesh
        .nodes
        .iter()
        .flat_map(|point| [strain * point[0], 0.0, 0.0])
        .collect();
    let result = post_process_mixed(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &mesh.raw_tets,
        &displacement,
        [2000.0, 0.0, 0.0, INFILL_MODULUS_N],
        None,
        INFILL,
    );
    let core = core_modulus(2000.0, INFILL, INFILL_MODULUS_N);
    let mut raw_nodes = 0;
    let mut core_nodes = 0;
    for node in 0..mesh.nodes.len() {
        match result.regions[node] {
            Region::Wall => {
                raw_nodes += 1;
                assert!((result.stress_components[node][0] - 2000.0 * strain).abs() < 1e-8);
            }
            Region::Core => {
                core_nodes += 1;
                assert!((result.stress_components[node][0] - core * strain).abs() < 1e-8);
            }
        }
    }
    assert!(raw_nodes > 0 && core_nodes > 0);
}

#[test]
fn wall_and_core_bar_matches_axial_stiffness() {
    const L: f64 = 60.0;
    const A: f64 = 4.0;
    const T: f64 = 0.2;
    const INFILL: f64 = 0.5;
    const FORCE: f64 = 2.0;
    let mesh = wall_box([L, A, A], 6, T);
    let displacement = solve(&mesh, INFILL, [FORCE, 0.0, 0.0]);
    let actual = FORCE
        / tip_average(
            Faces::new(&mesh.faces, &mesh.quads),
            &mesh.face_ids,
            &displacement,
            0,
        );
    let core_e = core_modulus(2000.0, INFILL, INFILL_MODULUS_N);
    let wall_area = A * A - (A - 2.0 * T).powi(2);
    let expected = (2000.0 * wall_area + core_e * (A - 2.0 * T).powi(2)) / L;
    assert!(
        (actual - expected).abs() < 0.02 * expected,
        "axial stiffness {actual} != {expected}"
    );
    eprintln!("wall and core bar: actual {actual:.9} N/mm, reference {expected:.9} N/mm");
}

#[derive(Debug)]
struct BendingValidation {
    aspect: f64,
    contrast: f64,
    wall_tip: f64,
    reference_tip: f64,
    error: f64,
}

fn validate_wall_bending(aspect: f64, contrast: f64) -> BendingValidation {
    const T: f64 = 0.2;
    let dimensions = [100.0 * T, 5.0 * T, 10.0 * T];
    let nx = (100.0 / aspect) as usize;
    let wall = wall_box(dimensions, nx, T);
    let infill = (1.0 / contrast).powf(1.0 / INFILL_MODULUS_N);
    let wall_displacement = solve(&wall, infill, [0.0, 0.0, -0.01]);
    let wall_tip = tip_average(
        Faces::new(&wall.faces, &wall.quads),
        &wall.face_ids,
        &wall_displacement,
        2,
    );

    let reference = solid_box(dimensions, [nx, 5, 30]);
    let raw_tets: Vec<_> = reference
        .tets
        .iter()
        .map(|tet| {
            let centroid: Point = std::array::from_fn(|component| {
                tet[..4]
                    .iter()
                    .map(|&node| reference.nodes[node as usize][component])
                    .sum::<f64>()
                    / 4.0
            });
            (0..3)
                .map(|axis| centroid[axis].min(dimensions[axis] - centroid[axis]))
                .fold(f64::INFINITY, f64::min)
                < T
        })
        .collect();
    let locks = vec![Lock::Free; reference.nodes.len()];
    let reference_displacement = solve_linear_mixed(
        &reference.nodes,
        &reference.tets,
        &[],
        &[],
        Faces::tri6(&reference.faces),
        &reference.face_ids,
        &locks,
        None,
        &raw_tets,
        infill,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        [0.0; 3],
        &Supports {
            fixed_faces: vec![0],
            ..Supports::default()
        },
        &[Load::Force {
            faces: vec![1],
            f: [0.0, 0.0, -0.01],
        }],
        &mut |_, _, _| {},
    )
    .unwrap();
    let reference_tip = tip_average(
        Faces::tri6(&reference.faces),
        &reference.face_ids,
        &reference_displacement,
        2,
    );
    let error = (wall_tip - reference_tip) / reference_tip;
    BendingValidation {
        aspect,
        contrast,
        wall_tip,
        reference_tip,
        error,
    }
}

fn print_bending_validation(result: &BendingValidation) {
    eprintln!(
        "wall bending: aspect {:.0}, modulus ratio {:.0}, wall {:.9}, TET10 {:.9}, error {:.6} %",
        result.aspect,
        result.contrast,
        result.wall_tip,
        result.reference_tip,
        100.0 * result.error
    );
}

#[test]
fn thin_plate_wall_bending_matches_resolved_tet10() {
    let result = validate_wall_bending(10.0, 3.0);
    print_bending_validation(&result);
    assert!(
        result.error.abs() < 0.05,
        "tip displacement error {:.6} %",
        100.0 * result.error
    );
}

/// A plate of prism columns with QUAD8 side faces bends as a fine TET10 plate. The plate is
/// fixed at x = 0 and has a shear force on the QUAD8 faces at x = max.
#[test]
fn prism_column_plate_bending_matches_resolved_tet10() {
    let dimensions = [40.0, 10.0, 2.0];
    let mut plate = swept_mesh(&box_geometry(dimensions), None, &Params::default(), 0.0)
        .unwrap()
        .expect("plate columns");
    assert!(plate.tets.is_empty() && plate.pyramids.is_empty());
    box_face_ids(&mut plate, dimensions);
    assert!(plate.face_ids[plate.faces.len()..].contains(&0));
    assert!(plate.face_ids[plate.faces.len()..].contains(&1));
    let load = [0.0, 0.0, -0.01];
    let tip = tip_average(
        Faces::new(&plate.faces, &plate.quads),
        &plate.face_ids,
        &solve(&plate, 1.0, load),
        2,
    );
    let reference = solid_box(dimensions, [40, 10, 6]);
    let reference_displacement = solve_linear(
        &reference.nodes,
        &reference.tets,
        Faces::tri6(&reference.faces),
        &reference.face_ids,
        &vec![Lock::Free; reference.nodes.len()],
        None,
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &Supports {
            fixed_faces: vec![0],
            ..Supports::default()
        },
        &[Load::Force {
            faces: vec![1],
            f: load,
        }],
        &mut |_, _, _| {},
    )
    .unwrap();
    let reference_tip = tip_average(
        Faces::tri6(&reference.faces),
        &reference.face_ids,
        &reference_displacement,
        2,
    );
    let error = (tip - reference_tip) / reference_tip;
    eprintln!(
        "prism plate: {} prisms, tip {tip:.9}, TET10 {reference_tip:.9}, error {:.4} %",
        plate.prisms.len(),
        100.0 * error
    );
    assert!(error.abs() < 0.02, "tip error {:.4} %", 100.0 * error);
}

#[test]
#[ignore = "six resolved TET10 reference solves"]
fn one_prism_layer_bending_sweep() {
    for aspect in [5.0, 10.0, 20.0] {
        for contrast in [3.0, 20.0] {
            let result = validate_wall_bending(aspect, contrast);
            print_bending_validation(&result);
            assert!(
                result.error.abs() < 0.05,
                "aspect {aspect}, modulus ratio {contrast}: tip displacement error {:.6} %",
                100.0 * result.error
            );
        }
    }
}

#[test]
fn mixed_self_weight_uses_the_cell_volumes_and_densities() {
    const INFILL: f64 = 0.3;
    const DENSITY: f64 = 1.2e-9;
    let mesh = wall_box([12.0, 3.0, 2.0], 2, 0.2);
    let gravity = [3.0, -4.0, -9810.0];
    let f = mixed_load_vector(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &mesh.raw_tets,
        Faces::new(&mesh.faces, &mesh.quads),
        &mesh.face_ids,
        &mesh.locks,
        None,
        1.0,
        DENSITY,
        INFILL,
        gravity,
        &[],
    );
    let mass = DENSITY * (mesh.wall_volume + INFILL * mesh.core_volume);
    for (component, expected) in gravity.map(|value| mass * value).into_iter().enumerate() {
        let actual: f64 = f
            .as_chunks::<3>()
            .0
            .iter()
            .map(|node| node[component])
            .sum();
        assert!((actual - expected).abs() < 1e-8 * expected.abs().max(1.0));
    }
}

#[test]
fn full_infill_is_bit_for_bit_identical_to_the_solid_solve() {
    let mesh = solid_box([12.0, 3.0, 3.0], [2, 1, 1]);
    let loads = [Load::Force {
        faces: vec![1],
        f: [2.0, 0.0, -1.0],
    }];
    let supports = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    let locks = vec![Lock::Free; mesh.nodes.len()];
    let raw_tets = vec![true; mesh.tets.len()];
    let solid = solve_linear(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &locks,
        None,
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports,
        &loads,
        &mut |_, _, _| {},
    )
    .unwrap();
    let mixed = solve_linear_mixed(
        &mesh.nodes,
        &mesh.tets,
        &[],
        &[],
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &locks,
        None,
        &raw_tets,
        1.0,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        [0.0; 3],
        &supports,
        &loads,
        &mut |_, _, _| {},
    )
    .unwrap();
    assert_eq!(solid, mixed);
}

fn face_centers(geometry: &Geometry) -> Vec<Point> {
    geometry
        .faces
        .iter()
        .map(|face| {
            let mut center = [0.0; 3];
            let mut count = 0;
            for &triangle in &face.triangles {
                for node in geometry.mesh.triangles[triangle as usize] {
                    let position = geometry.mesh.vertices[node as usize];
                    for component in 0..3 {
                        center[component] += position[component];
                    }
                    count += 1;
                }
            }
            center.map(|value| value / count as f64)
        })
        .collect()
}

fn prism_measure(nodes: &[Point], prism: &[u32; 15]) -> (f64, f64) {
    let distance = |a: usize, b: usize| {
        let pa = nodes[prism[a] as usize];
        let pb = nodes[prism[b] as usize];
        (0..3)
            .map(|component| (pa[component] - pb[component]).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let height = (distance(0, 3) + distance(1, 4) + distance(2, 5)) / 3.0;
    let longest = [(0, 1), (1, 2), (2, 0), (3, 4), (4, 5), (5, 3)]
        .map(|(a, b)| distance(a, b))
        .into_iter()
        .fold(0.0_f64, f64::max);
    (height, longest / height.max(f64::MIN_POSITIVE))
}

fn print_prism_aspects(mesh: &LayerMesh) {
    let (mut heights, mut aspects): (Vec<_>, Vec<_>) = mesh
        .prisms
        .iter()
        .map(|prism| prism_measure(&mesh.nodes, prism))
        .unzip();
    heights.sort_by(f64::total_cmp);
    aspects.sort_by(f64::total_cmp);
    if !aspects.is_empty() {
        eprintln!(
            "prism height min {:.9}, median {:.9}, aspect median {:.3}, p95 {:.3}, max {:.3}",
            heights[0],
            heights[heights.len() / 2],
            aspects[aspects.len() / 2],
            aspects[aspects.len() * 19 / 20],
            aspects[aspects.len() - 1]
        );
    }
}

struct CylinderResult {
    mesh: LayerMesh,
    ratio: f64,
    p95: f64,
    median: f64,
    solid_ratio: f64,
    mixed_narrow: f64,
    solid_narrow: f64,
    solid_iterations: usize,
    wall_iterations: usize,
}

fn surface_stress_ratio(
    nodes: &[Point],
    faces: &[[u32; 6]],
    components: &[[f64; 6]],
    lo: f64,
    hi: f64,
    lower: f64,
    upper: f64,
) -> (f64, f64, f64) {
    let lower = lo + lower * (hi - lo);
    let upper = lo + upper * (hi - lo);
    let surface: BTreeSet<_> = faces.iter().flatten().copied().collect();
    let mut stress: Vec<_> = nodes
        .iter()
        .enumerate()
        .filter(|(node, position)| {
            surface.contains(&(*node as u32)) && position[2] > lower && position[2] < upper
        })
        .map(|(node, _)| components[node][2].abs())
        .collect();
    stress.sort_by(f64::total_cmp);
    let median = stress[stress.len() / 2];
    let p95 = stress[stress.len() * 19 / 20];
    (p95 / median, p95, median)
}

fn cylinder_result() -> CylinderResult {
    const THICKNESS: f64 = 0.2;
    const INFILL: f64 = 0.2;
    let geometry = Geometry::from_mesh(
        parse(include_bytes!("../data/cylinder.stl")).expect("valid cylinder STL"),
    );
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for position in &geometry.mesh.vertices {
        for component in 0..3 {
            lo[component] = lo[component].min(position[component]);
            hi[component] = hi[component].max(position[component]);
        }
    }
    let linear = mesh(&geometry, &Params::default(), None, &mut |_, _| {}).unwrap();
    let bvh = Bvh::new(&geometry.mesh);
    let fe = layered_mesh(
        &geometry,
        &Params::default(),
        None,
        THICKNESS,
        &mut |_, _| {},
    )
    .expect("cylinder wall layer");
    let centers = face_centers(&geometry);
    let fixed = (0..centers.len())
        .min_by(|&a, &b| centers[a][2].total_cmp(&centers[b][2]))
        .unwrap() as u32;
    let loaded = (0..centers.len())
        .max_by(|&a, &b| centers[a][2].total_cmp(&centers[b][2]))
        .unwrap() as u32;
    let supports = Supports {
        fixed_faces: vec![fixed],
        ..Supports::default()
    };
    let loads = [Load::Force {
        faces: vec![loaded],
        f: [0.0, 0.0, -1.0],
    }];
    let mut wall_iterations = 0;
    let displacement = solve_linear_mixed(
        &fe.nodes,
        &fe.tets,
        &fe.prisms,
        &fe.pyramids,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        &fe.raw_tets,
        INFILL,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        [0.0; 3],
        &supports,
        &loads,
        &mut |iteration, _, _| wall_iterations = iteration,
    )
    .unwrap();
    let result = post_process_mixed(
        &fe.nodes,
        &fe.tets,
        &fe.prisms,
        &fe.pyramids,
        &fe.raw_tets,
        &displacement,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        None,
        INFILL,
    );
    let (ratio, p95, median) = surface_stress_ratio(
        &fe.nodes,
        &fe.faces,
        &result.stress_components,
        lo[2],
        hi[2],
        0.25,
        0.75,
    );
    let mixed_narrow = surface_stress_ratio(
        &fe.nodes,
        &fe.faces,
        &result.stress_components,
        lo[2],
        hi[2],
        0.4,
        0.6,
    )
    .0;
    print_prism_aspects(&fe);
    let solid = feather_core::mesh::tet10::tet10(&linear, &geometry, &bvh);
    let mut solid_iterations = 0;
    let displacement = solve_linear(
        &solid.nodes,
        &solid.tets,
        Faces::new(&solid.faces, &solid.quads),
        &solid.face_ids,
        &solid.locks,
        Some(&geometry),
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports,
        &loads,
        &mut |iteration, _, _| solid_iterations = iteration,
    )
    .unwrap();
    let solid_result = post_process_mixed(
        &solid.nodes,
        &solid.tets,
        &[],
        &[],
        &vec![true; solid.tets.len()],
        &displacement,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        None,
        1.0,
    );
    let solid_ratio = surface_stress_ratio(
        &solid.nodes,
        &solid.faces,
        &solid_result.stress_components,
        lo[2],
        hi[2],
        0.25,
        0.75,
    )
    .0;
    let solid_narrow = surface_stress_ratio(
        &solid.nodes,
        &solid.faces,
        &solid_result.stress_components,
        lo[2],
        hi[2],
        0.4,
        0.6,
    )
    .0;
    CylinderResult {
        mesh: fe,
        ratio,
        p95,
        median,
        solid_ratio,
        mixed_narrow,
        solid_narrow,
        solid_iterations,
        wall_iterations,
    }
}

#[test]
fn delaunay_cylinder_stress_is_measured() {
    let result = cylinder_result();
    let fe = &result.mesh;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    assert!(
        !fe.warnings
            .iter()
            .any(|warning| warning.contains("tet layer fallback"))
    );
    for node in &fe.nodes {
        lo = lo.min(node[2]);
        hi = hi.max(node[2]);
    }
    let side_prisms = fe
        .prisms
        .iter()
        .filter(|prism| {
            let z = prism[..6]
                .iter()
                .map(|&node| fe.nodes[node as usize][2])
                .sum::<f64>()
                / 6.0;
            z > lo + 0.25 * (hi - lo) && z < hi - 0.25 * (hi - lo)
        })
        .count();
    assert!(side_prisms > 0);
    eprintln!(
        "Delaunay cylinder: {side_prisms} side prisms, solid iterations {}, wall iterations {}, p95 {:.9}, median {:.9}, mixed {:.9}, solid {:.9}, narrow mixed {:.9}, narrow solid {:.9}",
        result.solid_iterations,
        result.wall_iterations,
        result.p95,
        result.median,
        result.ratio,
        result.solid_ratio,
        result.mixed_narrow,
        result.solid_narrow
    );
    assert!(result.ratio.is_finite());
}

#[test]
fn mixed_mesh_ninety_degree_rigid_rotation_has_zero_stress() {
    let mesh = wall_box([4.0, 3.0, 2.0], 1, 0.2);
    let rotation = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    let displacement: Vec<_> = mesh
        .nodes
        .iter()
        .flat_map(|point| {
            (0..3).map(|i| (0..3).map(|j| rotation[i][j] * point[j]).sum::<f64>() - point[i])
        })
        .collect();
    let core = core_material(2000.0, 0.3, 0.4, INFILL_MODULUS_N, None);
    let raw = isotropic_d(2000.0, 0.3);
    let mut maximum_force = 0.0_f64;
    let tet_quadrature: Vec<_> = mesh
        .tets
        .iter()
        .zip(&mesh.raw_tets)
        .map(|(tet, &raw_tet)| {
            let positions = tet.map(|node| mesh.nodes[node as usize]);
            let local: [f64; 30] =
                std::array::from_fn(|i| displacement[3 * tet[i / 3] as usize + i % 3]);
            let element =
                tet10_nonlinear(&positions, &local, if raw_tet { &raw } else { &core }).unwrap();
            for &force in &element.internal_force {
                maximum_force = maximum_force.max(force.abs());
            }
            element.quadrature
        })
        .collect();
    let prism_quadrature: Vec<_> = mesh
        .prisms
        .iter()
        .map(|prism| {
            let positions = prism.map(|node| mesh.nodes[node as usize]);
            let local: [f64; 45] =
                std::array::from_fn(|i| displacement[3 * prism[i / 3] as usize + i % 3]);
            let element = penta15_nonlinear(&positions, &local, &raw).unwrap();
            for &force in &element.internal_force {
                maximum_force = maximum_force.max(force.abs());
            }
            element.quadrature
        })
        .collect();
    assert!(maximum_force < 1e-8, "force {maximum_force}");
    let post = post_process_nonlinear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &mesh.raw_tets,
        &displacement,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        0.4,
        &tet_quadrature,
        &prism_quadrature,
        &[],
    );
    assert!(post.max_von_mises < 1e-8, "stress {}", post.max_von_mises);
}

#[test]
fn small_load_nonlinear_wall_matches_linear_wall_and_post_materials() {
    const INFILL: f64 = 0.4;
    let mesh = wall_box([12.0, 3.0, 3.0], 2, 0.2);
    let load = [2.0e-3, 0.0, -1.0e-3];
    let linear = solve(&mesh, INFILL, load);
    let nonlinear =
        solve_nonlinear_wall(&mesh, INFILL, load, false, false, &mut |_, _, _, _| false).unwrap();
    assert_eq!(nonlinear.load_fraction, 1.0);
    let scale = linear
        .iter()
        .fold(0.0_f64, |scale, value| scale.max(value.abs()));
    let difference = linear
        .iter()
        .zip(&nonlinear.contact.displacement)
        .fold(0.0_f64, |maximum, (a, b)| maximum.max((a - b).abs()))
        / scale;
    assert!(
        difference < 0.005,
        "relative displacement error {difference}"
    );

    let linear_post = post_process_mixed(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &mesh.raw_tets,
        &linear,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        None,
        INFILL,
    );
    let nonlinear_post = post_process_nonlinear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &mesh.raw_tets,
        &nonlinear.contact.displacement,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        INFILL,
        &nonlinear.tet_quadrature,
        &nonlinear.prism_quadrature,
        &nonlinear.pyramid_quadrature,
    );
    let stress_scale = linear_post
        .stress_components
        .iter()
        .flatten()
        .fold(0.0_f64, |scale, value| scale.max(value.abs()));
    for (actual, expected) in nonlinear_post
        .stress_components
        .iter()
        .zip(&linear_post.stress_components)
    {
        for (actual, expected) in actual.iter().zip(expected) {
            assert!((actual - expected).abs() < 0.005 * stress_scale);
        }
    }
    assert!(nonlinear_post.regions.contains(&Region::Wall));
    assert!(nonlinear_post.regions.contains(&Region::Core));
    assert!(
        linear_post
            .core_stress_components
            .iter()
            .flatten()
            .any(|value| value.abs() > 0.0)
    );
}

#[test]
fn mixed_plastic_failed_and_stopped_steps_restore_committed_history() {
    let mesh = wall_box([12.0, 3.0, 3.0], 1, 0.2);
    let run = |stop_fraction: f64| {
        solve_nonlinear_wall(
            &mesh,
            0.5,
            [1_000.0, 0.0, -400.0],
            true,
            true,
            &mut |stage, _, _, p| {
                stage.starts_with("Step")
                    && !stage.contains(',')
                    && stop_fraction > 0.0
                    && p == stop_fraction
            },
        )
        .unwrap()
    };
    let cut = run(-1.0);
    assert!(cut.load_fraction > 0.0 && cut.load_fraction < 1.0);
    assert!(
        cut.prism_history
            .iter()
            .flatten()
            .any(|history| history.equivalent_plastic_strain > 0.0)
    );
    let restored = run(cut.load_fraction);
    assert_eq!(restored.load_fraction, cut.load_fraction);
    assert_eq!(restored.contact.displacement, cut.contact.displacement);
    assert_eq!(restored.tet_history, cut.tet_history);
    assert_eq!(restored.prism_history, cut.prism_history);
}

#[test]
fn wall_euler_column_buckling_matches_composite_theory() {
    const L: f64 = 40.0;
    const B: f64 = 1.0;
    const T: f64 = 0.2;
    const INFILL: f64 = 0.5;
    const E: f64 = 2000.0;
    let mesh = wall_box([L, B, B], 12, T);
    let solution = solve_linear_contact_mixed(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        Faces::new(&mesh.faces, &mesh.quads),
        &mesh.face_ids,
        &mesh.locks,
        None,
        &mesh.raw_tets,
        INFILL,
        [E, 0.3, 0.0, INFILL_MODULUS_N],
        None,
        [0.0; 3],
        &Supports {
            fixed_faces: vec![0],
            ..Supports::default()
        },
        &[Load::Force {
            faces: vec![1],
            f: [-1.0, 0.0, 0.0],
        }],
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let result = buckling::check(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &mesh.raw_tets,
        INFILL,
        [E, 0.3, 0.0, INFILL_MODULUS_N],
        None,
        &solution.matrix,
        &solution.displacement,
        &solution.projectors,
        1,
        &mut |_, _, _, _| {},
    )
    .unwrap();
    assert!(!result.factors.is_empty());
    let core_e = core_modulus(E, INFILL, INFILL_MODULUS_N);
    let inner = B - 2.0 * T;
    let stiffness = E * (B.powi(4) - inner.powi(4)) / 12.0 + core_e * inner.powi(4) / 12.0;
    let theoretical = PI.powi(2) * stiffness / (4.0 * L.powi(2));
    let actual = result.factors[0];
    let error = (actual - theoretical).abs() / theoretical;
    eprintln!("mixed Euler column: actual {actual:.9}, theory {theoretical:.9}, error {error:.6}");
    assert!(
        error < 0.05,
        "critical load {actual} != {theoretical}, error {error}"
    );
}

#[cfg(feature = "threads")]
#[test]
fn pyramid_solve_and_post_are_identical_across_thread_counts() {
    let mesh = pyramid_patch();
    let run = || {
        let solution = solve_linear_contact_mixed(
            &mesh.nodes,
            &mesh.tets,
            &mesh.prisms,
            &mesh.pyramids,
            Faces::new(&mesh.faces, &mesh.quads),
            &mesh.face_ids,
            &mesh.locks,
            None,
            &mesh.raw_tets,
            1.0,
            [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
            None,
            [0.0; 3],
            &pyramid_patch_supports(),
            &pyramid_patch_load(),
            &mut |_, _, _, _| {},
        )
        .unwrap();
        let post = post_process_mixed(
            &mesh.nodes,
            &mesh.tets,
            &mesh.prisms,
            &mesh.pyramids,
            &mesh.raw_tets,
            &solution.displacement,
            [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
            None,
            1.0,
        );
        (solution, post)
    };
    let serial = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(run);
    assert!(serial.0.displacement.iter().all(|value| value.is_finite()));
    for threads in [2, 4, 8] {
        let actual = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(run);
        assert_eq!(actual.0.displacement, serial.0.displacement);
        assert_eq!(actual.0.matrix.values, serial.0.matrix.values);
        assert_eq!(actual.1.stress_components, serial.1.stress_components);
        assert_eq!(actual.1.regions, serial.1.regions);
        assert_eq!(actual.1.max_von_mises, serial.1.max_von_mises);
    }
}

#[cfg(feature = "threads")]
#[test]
fn mixed_solve_and_post_are_identical_with_one_two_four_and_eight_threads() {
    let mesh = wall_box([12.0, 3.0, 3.0], 2, 0.2);
    let infill = 0.4;
    let material = [2000.0, 0.3, 0.0, INFILL_MODULUS_N];
    let run = || {
        let displacement = solve(&mesh, infill, [0.0, 0.0, -1.0]);
        let post = post_process_mixed(
            &mesh.nodes,
            &mesh.tets,
            &mesh.prisms,
            &mesh.pyramids,
            &mesh.raw_tets,
            &displacement,
            material,
            None,
            infill,
        );
        (displacement, post)
    };
    let serial = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(run);
    for threads in [2, 4, 8] {
        let parallel = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(run);
        assert_eq!(parallel.0, serial.0);
        assert_eq!(parallel.1.stress_components, serial.1.stress_components);
        assert_eq!(
            parallel.1.core_stress_components,
            serial.1.core_stress_components
        );
        assert_eq!(parallel.1.regions, serial.1.regions);
        assert_eq!(parallel.1.max_von_mises, serial.1.max_von_mises);
    }
}

#[cfg(feature = "threads")]
#[test]
fn mixed_nonlinear_buckling_and_post_are_identical_with_one_two_four_and_eight_threads() {
    let mesh = wall_box([12.0, 3.0, 3.0], 2, 0.2);
    let column = wall_box([40.0, 1.0, 1.0], 12, 0.2);
    let infill = 0.4;
    let run = || {
        let nonlinear = solve_nonlinear_wall(
            &mesh,
            infill,
            [0.02, 0.0, -0.01],
            true,
            false,
            &mut |_, _, _, _| false,
        )
        .unwrap();
        let post = post_process_nonlinear(
            &mesh.nodes,
            &mesh.tets,
            &mesh.prisms,
            &mesh.pyramids,
            &mesh.raw_tets,
            &nonlinear.contact.displacement,
            [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
            infill,
            &nonlinear.tet_quadrature,
            &nonlinear.prism_quadrature,
            &nonlinear.pyramid_quadrature,
        );
        let linear = solve_linear_contact_mixed(
            &column.nodes,
            &column.tets,
            &column.prisms,
            &column.pyramids,
            Faces::new(&column.faces, &column.quads),
            &column.face_ids,
            &column.locks,
            None,
            &column.raw_tets,
            infill,
            [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
            None,
            [0.0; 3],
            &Supports {
                fixed_faces: vec![0],
                ..Supports::default()
            },
            &[Load::Force {
                faces: vec![1],
                f: [-1.0, 0.0, 0.0],
            }],
            &mut |_, _, _, _| {},
        )
        .unwrap();
        let modes = buckling::check(
            &column.nodes,
            &column.tets,
            &column.prisms,
            &column.pyramids,
            &column.raw_tets,
            infill,
            [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
            None,
            &linear.matrix,
            &linear.displacement,
            &linear.projectors,
            1,
            &mut |_, _, _, _| {},
        )
        .unwrap();
        (nonlinear, post, modes)
    };
    fn assert_solution(actual: &NonlinearSolution, expected: &NonlinearSolution) {
        assert_eq!(actual.contact.displacement, expected.contact.displacement);
        assert_eq!(actual.contact.matrix.values, expected.contact.matrix.values);
        assert_eq!(actual.tet_history, expected.tet_history);
        assert_eq!(actual.prism_history, expected.prism_history);
        assert_eq!(actual.max_strain, expected.max_strain);
        for (actual, expected) in actual
            .tet_quadrature
            .iter()
            .flatten()
            .chain(actual.prism_quadrature.iter().flatten())
            .zip(
                expected
                    .tet_quadrature
                    .iter()
                    .flatten()
                    .chain(expected.prism_quadrature.iter().flatten()),
            )
        {
            assert_eq!(actual.deformation_gradient, expected.deformation_gradient);
            assert_eq!(actual.second_piola, expected.second_piola);
            assert_eq!(actual.cauchy, expected.cauchy);
            assert_eq!(actual.max_principal_strain, expected.max_principal_strain);
            assert_eq!(
                actual.equivalent_plastic_strain,
                expected.equivalent_plastic_strain
            );
        }
    }
    let serial = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(run);
    for threads in [2, 4, 8] {
        let actual = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(run);
        assert_solution(&actual.0, &serial.0);
        assert_eq!(actual.1.stress_components, serial.1.stress_components);
        assert_eq!(
            actual.1.core_stress_components,
            serial.1.core_stress_components
        );
        assert_eq!(
            actual.1.deformation_gradients,
            serial.1.deformation_gradients
        );
        assert_eq!(actual.1.plastic_strain, serial.1.plastic_strain);
        assert_eq!(actual.2.factors, serial.2.factors);
        assert_eq!(actual.2.modes, serial.2.modes);
    }
}

fn bracket_result(thickness: f64, infill: f64) -> (usize, usize, usize, f64, f64) {
    let geometry = Geometry::from_mesh(
        parse(include_bytes!("../../../../assets/bracket.stl")).expect("valid bracket STL"),
    );
    let centers = face_centers(&geometry);
    let extents = [0, 1, 2].map(|component| {
        geometry
            .mesh
            .vertices
            .iter()
            .map(|point| point[component])
            .fold(f64::NEG_INFINITY, f64::max)
            - geometry
                .mesh
                .vertices
                .iter()
                .map(|point| point[component])
                .fold(f64::INFINITY, f64::min)
    });
    let axis = (0..3)
        .max_by(|&a, &b| extents[a].total_cmp(&extents[b]))
        .unwrap();
    let fixed = (0..centers.len())
        .min_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    let loaded = (0..centers.len())
        .max_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    let linear = mesh(&geometry, &Params::default(), None, &mut |_, _| {}).unwrap();
    let bvh = Bvh::new(&geometry.mesh);
    let solid = feather_core::mesh::tet10::tet10(&linear, &geometry, &bvh);
    let wall_mesh = layered_mesh(
        &geometry,
        &Params::default(),
        None,
        thickness,
        &mut |_, _| {},
    )
    .expect("bracket wall layer");
    let supports = Supports {
        fixed_faces: vec![fixed],
        ..Supports::default()
    };
    let mut force = [0.0; 3];
    force[axis] = 10.0;
    let loads = [Load::Force {
        faces: vec![loaded],
        f: force,
    }];
    let mut solid_iterations = 0;
    let solid = solve_linear(
        &solid.nodes,
        &solid.tets,
        Faces::new(&solid.faces, &solid.quads),
        &solid.face_ids,
        &solid.locks,
        Some(&geometry),
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports,
        &loads,
        &mut |iteration, _, _| solid_iterations = iteration,
    )
    .unwrap();
    let mut wall_iterations = 0;
    let wall_solution = solve_linear_contact_mixed(
        &wall_mesh.nodes,
        &wall_mesh.tets,
        &wall_mesh.prisms,
        &wall_mesh.pyramids,
        Faces::new(&wall_mesh.faces, &wall_mesh.quads),
        &wall_mesh.face_ids,
        &wall_mesh.locks,
        Some(&geometry),
        &wall_mesh.raw_tets,
        infill,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        None,
        [0.0; 3],
        &supports,
        &loads,
        &mut |_, iteration, _, _| wall_iterations = iteration,
    )
    .unwrap();
    assert!(solid.iter().all(|value| value.is_finite()));
    assert!(
        wall_solution
            .displacement
            .iter()
            .all(|value| value.is_finite())
    );
    print_prism_aspects(&wall_mesh);
    let post = post_process_mixed(
        &wall_mesh.nodes,
        &wall_mesh.tets,
        &wall_mesh.prisms,
        &wall_mesh.pyramids,
        &wall_mesh.raw_tets,
        &wall_solution.displacement,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        None,
        infill,
    );
    let lo = geometry
        .mesh
        .vertices
        .iter()
        .map(|point| point[axis])
        .fold(f64::INFINITY, f64::min);
    let hi = geometry
        .mesh
        .vertices
        .iter()
        .map(|point| point[axis])
        .fold(f64::NEG_INFINITY, f64::max);
    let components: Vec<_> = post
        .stress_components
        .iter()
        .map(|values| [0.0, 0.0, values[axis], 0.0, 0.0, 0.0])
        .collect();
    let (_, p95, median) = surface_stress_ratio(
        &wall_mesh.nodes,
        &wall_mesh.faces,
        &components,
        lo,
        hi,
        0.25,
        0.75,
    );
    (
        wall_mesh.prisms.len(),
        solid_iterations,
        wall_iterations,
        p95,
        median,
    )
}

#[test]
#[ignore = "slow: more than 1 minute in release"]
fn delaunay_bracket_multigrid_is_measured() {
    let (prisms, solid, wall, p95, median) = bracket_result(0.2, 0.3);
    eprintln!(
        "Delaunay bracket: {prisms} prisms, solid {solid}, wall {wall}, p95 {p95:.9}, median {median:.9}"
    );
    assert!(prisms > 0);
    assert!(solid > 0 && wall > 0);
    assert!(
        wall <= 3 * solid,
        "Delaunay wall iterations {wall} exceed three times the solid count {solid}"
    );
}

#[test]
fn bracket_app_wall_with_pyramids_solves() {
    let (prisms, solid, wall, ..) = bracket_result(1.2, 0.2);
    eprintln!("bracket app wall: {prisms} prisms, solid {solid}, wall {wall}");
    assert!(prisms > 0 && solid > 0 && wall > 0);
    assert!(wall <= 3 * solid);
    let geometry =
        Geometry::from_mesh(parse(include_bytes!("../../../../assets/bracket.stl")).unwrap());
    let nodes = |follow_curvature| {
        let params = Params {
            follow_curvature,
            ..Params::default()
        };
        layered_mesh(&geometry, &params, None, 1.2, &mut |_, _| {})
            .unwrap()
            .nodes
            .len()
    };
    let (coarse, close) = (nodes(false), nodes(true));
    assert!(
        coarse < close,
        "{coarse} nodes with the option off, {close} with it on"
    );
}

#[test]
fn prism_conditioning_sweep() {
    let expected = [
        [[6, 6], [6, 7], [8, 9]],
        [[6, 7], [7, 8], [9, 11]],
        [[11, 13], [11, 14], [14, 18]],
    ];
    for (aspect_index, aspect) in [5.0, 10.0, 20.0].into_iter().enumerate() {
        for (contrast_index, contrast) in [1.0_f64, 3.0, 20.0].into_iter().enumerate() {
            let infill = (1.0 / contrast).powf(1.0 / INFILL_MODULUS_N);
            for (division_index, divisions) in [2, 4].into_iter().enumerate() {
                let length = divisions as f64 * aspect * 0.2;
                let mesh = wall_box([length, 2.0, 2.0], divisions, 0.2);
                let mut iterations = 0;
                let displacement = solve_linear_mixed(
                    &mesh.nodes,
                    &mesh.tets,
                    &mesh.prisms,
                    &mesh.pyramids,
                    Faces::new(&mesh.faces, &mesh.quads),
                    &mesh.face_ids,
                    &mesh.locks,
                    None,
                    &mesh.raw_tets,
                    infill,
                    [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
                    [0.0; 3],
                    &Supports {
                        fixed_faces: vec![0],
                        ..Supports::default()
                    },
                    &[Load::Force {
                        faces: vec![1],
                        f: [1.0, 0.0, 0.0],
                    }],
                    &mut |iteration, _, _| iterations = iteration,
                )
                .unwrap();
                assert!(displacement.iter().all(|value| value.is_finite()));
                assert!(
                    iterations <= expected[aspect_index][contrast_index][division_index],
                    "aspect {aspect}, contrast {contrast}, divisions {divisions}: {iterations} iterations"
                );
                println!("{aspect:.0} | {contrast:.0} | {divisions} | {iterations}");
            }
        }
    }
}
