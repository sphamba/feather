use std::collections::{BTreeMap, BTreeSet};

use feather_core::fem::elastic::{INFILL_MODULUS_C, INFILL_MODULUS_N};
use feather_core::fem::loads::{Load, load_vector};
use feather_core::fem::post::{Region, post_process, post_process_skin};
use feather_core::fem::supports::Supports;
use feather_core::fem::{
    SkinRegions, add_skin_weight, classify_skin, solve_linear, solve_linear_contact_skin,
    solve_linear_skin,
};
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::mesh::{Lock, Mesher, Params, boundary_triangles, mesh};
use feather_core::stl::{Mesh as StlMesh, parse};

const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
const HEX_TETS: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 3, 2, 7],
    [0, 2, 6, 7],
    [0, 6, 4, 7],
    [0, 4, 5, 7],
    [0, 5, 1, 7],
];

struct Mesh {
    nodes: Vec<[f64; 3]>,
    tets: Vec<[u32; 10]>,
    faces: Vec<[u32; 6]>,
    face_ids: Vec<u32>,
}

fn structured_box(dimensions: [f64; 3], counts: [usize; 3]) -> Mesh {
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
    let mut tets4 = Vec::new();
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
                tets4.extend(HEX_TETS.iter().map(|tet| tet.map(|node| hex[node])));
            }
        }
    }
    let boundary = boundary_triangles(&tets4);
    let mut edge_nodes = BTreeMap::new();
    let tets = tets4
        .iter()
        .map(|tet| {
            let mut result = [0; 10];
            result[..4].copy_from_slice(tet);
            for (local, &[a, b]) in EDGES.iter().enumerate() {
                let (a, b) = (tet[a], tet[b]);
                let key = (a.min(b), a.max(b));
                result[local + 4] = *edge_nodes.entry(key).or_insert_with(|| {
                    let index = nodes.len() as u32;
                    nodes.push(std::array::from_fn(|component| {
                        0.5 * (nodes[a as usize][component] + nodes[b as usize][component])
                    }));
                    index
                });
            }
            result
        })
        .collect();
    let face_ids = boundary
        .iter()
        .map(|face| {
            let center: [f64; 3] = std::array::from_fn(|component| {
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
    let faces = boundary
        .iter()
        .map(|face| {
            let mut result = [0; 6];
            result[..3].copy_from_slice(face);
            for local in 0..3 {
                let a = face[local];
                let b = face[(local + 1) % 3];
                result[local + 3] = edge_nodes[&(a.min(b), a.max(b))];
            }
            result
        })
        .collect();
    Mesh {
        nodes,
        tets,
        faces,
        face_ids,
    }
}

fn solve(mesh: &Mesh, regions: &SkinRegions, infill: f64, load: [f64; 3]) -> Vec<f64> {
    let loads = [Load::Force {
        faces: vec![1],
        f: load,
    }];
    let supports = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    solve_linear_skin(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        regions,
        infill,
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports,
        &loads,
        &mut |_, _, _| {},
    )
    .unwrap()
}

fn long_side_regions(mesh: &Mesh, thickness: f64) -> SkinRegions {
    let faces: Vec<_> = mesh
        .face_ids
        .iter()
        .enumerate()
        .filter_map(|(index, &id)| (id >= 2).then_some(index))
        .collect();
    SkinRegions {
        thickness: vec![thickness; faces.len()],
        faces,
    }
}

fn tip_average(mesh: &Mesh, displacement: &[f64], component: usize) -> f64 {
    let nodes: BTreeSet<_> = mesh
        .faces
        .iter()
        .zip(&mesh.face_ids)
        .filter(|(_, id)| **id == 1)
        .flat_map(|(face, _)| face.iter().copied())
        .collect();
    nodes
        .iter()
        .map(|&node| displacement[3 * node as usize + component])
        .sum::<f64>()
        / nodes.len() as f64
}

#[test]
fn skin_and_core_bar_matches_axial_stiffness() {
    const L: f64 = 60.0;
    const A: f64 = 4.0;
    const T: f64 = 0.2;
    const INFILL: f64 = 0.5;
    const FORCE: f64 = 2.0;
    let mesh = structured_box([L, A, A], [6, 1, 1]);
    let regions = long_side_regions(&mesh, T);
    let displacement = solve(&mesh, &regions, INFILL, [FORCE, 0.0, 0.0]);
    let actual = FORCE / tip_average(&mesh, &displacement, 0);
    let core_e = INFILL_MODULUS_C * 2000.0 * INFILL.powf(INFILL_MODULUS_N);
    let expected = (core_e * A * A + 4.0 * (2000.0 - core_e) * T * A) / L;
    assert!(
        (actual - expected).abs() < 0.02 * expected,
        "axial stiffness {actual} != {expected}"
    );
    eprintln!("skin and core bar: actual {actual:.9} N/mm, reference {expected:.9} N/mm");
    let result = post_process_skin(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &regions,
        &displacement,
        [2000.0, 0.3, 0.0],
        INFILL,
    );
    let long_surface: BTreeSet<_> = regions
        .faces
        .iter()
        .flat_map(|&face| mesh.faces[face])
        .collect();
    assert!(
        long_surface
            .iter()
            .all(|&node| result.regions[node as usize] == Region::Skin)
    );
    assert!(result.regions.contains(&Region::Core));
}

#[test]
fn sandwich_beam_matches_skin_and_core_bending_stiffness() {
    const L: f64 = 120.0;
    const B: f64 = 8.0;
    const H: f64 = 8.0;
    const T: f64 = 0.25;
    const INFILL: f64 = 0.4;
    let mesh = structured_box([L, B, H], [12, 1, 1]);
    let regions = long_side_regions(&mesh, T);
    let displacement = solve(&mesh, &regions, INFILL, [0.0, 0.0, -1.0]);
    let actual = -tip_average(&mesh, &displacement, 2);
    let core_e = INFILL_MODULUS_C * 2000.0 * INFILL.powf(INFILL_MODULUS_N);
    let core_i = B * H.powi(3) / 12.0;
    let surface_skin_i = 2.0 * B * T * (H / 2.0).powi(2) + 2.0 * T * H.powi(3) / 12.0;
    let real_skin_i = 2.0 * B * T * ((H - T) / 2.0).powi(2) + 2.0 * T * (H - T).powi(3) / 12.0;
    let wall_e = 2000.0 - core_e;
    let expected = L.powi(3) / (3.0 * (core_e * core_i + wall_e * surface_skin_i));
    let real = L.powi(3) / (3.0 * (core_e * core_i + wall_e * real_skin_i));
    assert!(
        (actual - expected).abs() < 0.05 * expected,
        "tip displacement {actual} != {expected}"
    );
    let real_error = (actual - real).abs() / real;
    assert!(real_error <= 2.0 * T / H, "real wall error {real_error}");
    eprintln!(
        "sandwich: actual {actual:.9} mm, surface {expected:.9} mm, real {real:.9} mm, real-wall error {:.3} %",
        100.0 * real_error
    );
}

#[test]
fn full_infill_is_identical_to_the_solid_solve() {
    let mesh = structured_box([12.0, 3.0, 3.0], [2, 1, 1]);
    let loads = [Load::Force {
        faces: vec![1],
        f: [2.0, 0.0, -1.0],
    }];
    let supports = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    let locks = vec![Lock::Free; mesh.nodes.len()];
    let solid = solve_linear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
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
    let regions = SkinRegions::solid();
    let skin = solve(&mesh, &regions, 1.0, [2.0, 0.0, -1.0]);
    assert_eq!(solid, skin);
}

fn thin_geometry(dimensions: [f64; 3]) -> Geometry {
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

#[test]
fn thin_plate_matches_axial_stiffness() {
    const L: f64 = 60.0;
    const W: f64 = 4.0;
    const D: f64 = 1.0;
    const T: f64 = 0.6;
    const INFILL: f64 = 0.4;
    const FORCE: f64 = 2.0;
    let mesh = structured_box([L, W, D], [6, 2, 1]);
    let geometry = thin_geometry([L, W, D]);
    let bvh = Bvh::new(&geometry.mesh);
    let classified = classify_skin(&mesh.nodes, &mesh.faces, Some((&geometry, &bvh)), T, INFILL);
    assert_eq!(classified.faces.len(), mesh.faces.len());
    let mut regions = SkinRegions {
        faces: Vec::new(),
        thickness: Vec::new(),
    };
    for ((&face, &id), &thickness) in classified
        .faces
        .iter()
        .zip(&mesh.face_ids)
        .zip(&classified.thickness)
    {
        if id >= 4 {
            regions.faces.push(face);
            regions.thickness.push(thickness);
        }
    }
    assert!(
        regions
            .thickness
            .iter()
            .all(|&thickness| thickness == D / 2.0)
    );
    let displacement = solve(&mesh, &regions, INFILL, [FORCE, 0.0, 0.0]);
    let actual = FORCE / tip_average(&mesh, &displacement, 0);
    let expected = 2000.0 * D * W / L;
    assert!(
        (actual - expected).abs() < 0.02 * expected,
        "thin plate stiffness {actual} != {expected}"
    );
    eprintln!("thin plate: actual {actual:.9} N/mm, reference {expected:.9} N/mm");
}

#[test]
fn surface_stress_is_as_smooth_as_the_solid_solve() {
    const L: f64 = 120.0;
    const B: f64 = 8.0;
    const H: f64 = 8.0;
    const T: f64 = 0.25;
    const INFILL: f64 = 0.2;
    let mesh = structured_box([L, B, H], [12, 1, 1]);
    let regions = long_side_regions(&mesh, T);
    let skin_displacement = solve(&mesh, &regions, INFILL, [0.0, 0.0, -1.0]);
    let skin = post_process_skin(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &regions,
        &skin_displacement,
        [2000.0, 0.3, 0.0],
        INFILL,
    );
    let loads = [Load::Force {
        faces: vec![1],
        f: [0.0, 0.0, -1.0],
    }];
    let supports = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    let solid_displacement = solve_linear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports,
        &loads,
        &mut |_, _, _| {},
    )
    .unwrap();
    let solid = post_process(
        &mesh.nodes,
        &mesh.tets,
        &solid_displacement,
        [2000.0, 0.3, 0.0],
    );
    let mut edge: Vec<_> = mesh
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, point)| point[1] == 0.0 && point[2] == H)
        .map(|(node, point)| (point[0], node))
        .collect();
    edge.sort_by(|a, b| a.0.total_cmp(&b.0));
    let jump = |stress: &[f64]| {
        edge.windows(2)
            .map(|pair| (stress[pair[0].1] - stress[pair[1].1]).abs())
            .fold(0.0_f64, f64::max)
    };
    let skin_jump = jump(&skin.stress);
    let solid_jump = jump(&solid.stress);
    let ratio = skin_jump / solid_jump;
    assert!(ratio <= 1.5, "smoothness ratio {ratio}");
    eprintln!(
        "smoothness: skin jump {skin_jump:.9} MPa, solid jump {solid_jump:.9} MPa, ratio {ratio:.6}"
    );
}

#[test]
fn self_weight_resultant_matches_wall_and_infill_mass() {
    const L: f64 = 12.0;
    const W: f64 = 3.0;
    const H: f64 = 2.0;
    const T: f64 = 0.2;
    const INFILL: f64 = 0.3;
    const DENSITY: f64 = 1.2e-9;
    let mesh = structured_box([L, W, H], [2, 1, 1]);
    let regions = classify_skin(&mesh.nodes, &mesh.faces, None, T, INFILL);
    let supports = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    let solution = solve_linear_contact_skin(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        &regions,
        INFILL,
        [2000.0, 0.3, DENSITY],
        [0.0, 0.0, -9810.0],
        &supports,
        &[],
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let reaction = solution.matrix.mat_vec(&solution.displacement);
    let fixed: BTreeSet<_> = mesh
        .faces
        .iter()
        .zip(&mesh.face_ids)
        .filter(|(_, id)| **id == 0)
        .flat_map(|(face, _)| face.iter().copied())
        .collect();
    let mut applied = load_vector(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        1.0,
        DENSITY * INFILL,
        [0.0, 0.0, -9810.0],
        &[],
    );
    add_skin_weight(
        &mesh.nodes,
        &mesh.faces,
        &regions.faces,
        &regions.thickness,
        DENSITY * (1.0 - INFILL),
        [0.0, 0.0, -9810.0],
        &mut applied,
    );
    let actual = fixed
        .iter()
        .map(|&node| reaction[3 * node as usize + 2] - applied[3 * node as usize + 2])
        .sum::<f64>();
    let area = 2.0 * (L * W + L * H + W * H);
    let expected = DENSITY * (INFILL * L * W * H + (1.0 - INFILL) * T * area) * 9810.0;
    assert!(
        (actual - expected).abs() < 1e-3 * expected.abs(),
        "weight resultant {actual} != {expected}"
    );
    eprintln!("self weight: actual {actual:.12} N, reference {expected:.12} N");
}

#[test]
fn curved_skin_has_requested_thickness_and_smooth_axial_stress() {
    const THICKNESS: f64 = 0.2;
    const INFILL: f64 = 0.2;
    let geometry = Geometry::from_mesh(
        parse(include_bytes!("../../../assets/cylinder.stl")).expect("valid cylinder STL"),
    );
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for position in &geometry.mesh.vertices {
        for component in 0..3 {
            lo[component] = lo[component].min(position[component]);
            hi[component] = hi[component].max(position[component]);
        }
    }
    let diagonal = (0..3)
        .map(|component| (hi[component] - lo[component]).powi(2))
        .sum::<f64>()
        .sqrt();
    let linear = mesh(
        &geometry,
        &Params {
            h_global: diagonal,
            max_depth: 3,
            max_passes: 1,
            mesher: Mesher::Octree,
            ..Params::default()
        },
        None,
        &mut |_, _| {},
    )
    .unwrap();
    let bvh = Bvh::new(&geometry.mesh);
    let fe = feather_core::mesh::tet10::tet10(&linear, &geometry, &bvh);
    let regions = classify_skin(
        &fe.nodes,
        &fe.faces,
        Some((&geometry, &bvh)),
        THICKNESS,
        INFILL,
    );
    let centers: Vec<_> = geometry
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
        .collect();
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
    let displacement = solve_linear_skin(
        &fe.nodes,
        &fe.tets,
        &fe.faces,
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        &regions,
        INFILL,
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports,
        &loads,
        &mut |_, _, _| {},
    )
    .unwrap();
    let result = post_process_skin(
        &fe.nodes,
        &fe.tets,
        &fe.faces,
        &regions,
        &displacement,
        [2000.0, 0.3, 0.0],
        INFILL,
    );
    let surface: BTreeSet<_> = fe.faces.iter().flatten().copied().collect();
    let lower = lo[2] + 0.25 * (hi[2] - lo[2]);
    let upper = hi[2] - 0.25 * (hi[2] - lo[2]);
    let mut stress: Vec<_> = fe
        .nodes
        .iter()
        .enumerate()
        .filter(|(node, position)| {
            surface.contains(&(*node as u32)) && position[2] > lower && position[2] < upper
        })
        .map(|(node, _)| result.stress_components[node][2].abs())
        .collect();
    stress.sort_by(f64::total_cmp);
    let median = stress[stress.len() / 2];
    let p95 = stress[stress.len() * 19 / 20];
    let ratio = p95 / median;
    let minimum = regions
        .thickness
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    eprintln!(
        "curved skin: minimum thickness {minimum:.9} mm, side stress p95 {p95:.9} MPa, median {median:.9} MPa, ratio {ratio:.6}"
    );
    assert!(
        regions
            .thickness
            .iter()
            .all(|&value| (value - THICKNESS).abs() < 1e-12),
        "minimum classified thickness {minimum} mm"
    );
    assert!(ratio < 1.35, "side stress p95 / median {ratio}");
}

#[cfg(feature = "threads")]
#[test]
fn solve_and_post_are_identical_with_one_two_four_and_eight_threads() {
    let mesh = structured_box([120.0, 8.0, 8.0], [12, 1, 1]);
    let regions = long_side_regions(&mesh, 0.25);
    let infill = 0.4;
    let material = [2000.0, 0.3, 0.0];
    let run = || {
        let displacement = solve(&mesh, &regions, infill, [0.0, 0.0, -1.0]);
        let post = post_process_skin(
            &mesh.nodes,
            &mesh.tets,
            &mesh.faces,
            &regions,
            &displacement,
            material,
            infill,
        );
        (displacement, post)
    };
    let serial_pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let (serial_displacement, serial) = serial_pool.install(run);
    for threads in [2, 4, 8] {
        let parallel_pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let (parallel_displacement, parallel) = parallel_pool.install(run);

        assert_eq!(parallel_displacement, serial_displacement);
        assert_eq!(parallel.deformation, serial.deformation);
        assert_eq!(parallel.stress, serial.stress);
        assert_eq!(parallel.stress_components, serial.stress_components);
        assert_eq!(
            parallel.core_stress_components,
            serial.core_stress_components
        );
        assert_eq!(parallel.regions, serial.regions);
        assert_eq!(parallel.max_deformation, serial.max_deformation);
        assert_eq!(parallel.max_deformation_at, serial.max_deformation_at);
        assert_eq!(parallel.max_von_mises, serial.max_von_mises);
        assert_eq!(parallel.max_von_mises_at, serial.max_von_mises_at);
    }
}

#[test]
#[ignore = "release benchmark"]
fn bracket_skin_keeps_multigrid_iterations_near_the_solid_solve() {
    let geometry = Geometry::from_mesh(
        parse(include_bytes!("../../../assets/bracket.stl")).expect("valid bracket STL"),
    );
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for position in &geometry.mesh.vertices {
        for component in 0..3 {
            lo[component] = lo[component].min(position[component]);
            hi[component] = hi[component].max(position[component]);
        }
    }
    let extents = [0, 1, 2].map(|component| hi[component] - lo[component]);
    let diagonal = extents
        .iter()
        .map(|value| value * value)
        .sum::<f64>()
        .sqrt();
    let axis = (0..3)
        .max_by(|&a, &b| extents[a].total_cmp(&extents[b]))
        .unwrap();
    let centers = geometry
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
        .collect::<Vec<_>>();
    let fixed = (0..centers.len())
        .min_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    let loaded = (0..centers.len())
        .max_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    let linear = mesh(
        &geometry,
        &Params {
            h_global: diagonal,
            max_depth: 3,
            max_passes: 1,
            mesher: Mesher::Octree,
            ..Params::default()
        },
        None,
        &mut |_, _| {},
    )
    .unwrap();
    let bvh = Bvh::new(&geometry.mesh);
    let fe = feather_core::mesh::tet10::tet10(&linear, &geometry, &bvh);
    let mut force = [0.0; 3];
    force[axis] = 10.0;
    let loads = [Load::Force {
        faces: vec![loaded],
        f: force,
    }];
    let supports = Supports {
        fixed_faces: vec![fixed],
        ..Supports::default()
    };
    let solid_regions = SkinRegions::solid();
    let skin_regions = classify_skin(&fe.nodes, &fe.faces, Some((&geometry, &bvh)), 0.2, 0.3);
    let mut solid_iterations = 0;
    let solid = solve_linear_skin(
        &fe.nodes,
        &fe.tets,
        &fe.faces,
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        &solid_regions,
        1.0,
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports,
        &loads,
        &mut |iteration, _, _| solid_iterations = iteration,
    )
    .unwrap();
    let mut skin_iterations = 0;
    let skin = solve_linear_skin(
        &fe.nodes,
        &fe.tets,
        &fe.faces,
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        &skin_regions,
        0.3,
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports,
        &loads,
        &mut |iteration, _, _| skin_iterations = iteration,
    )
    .unwrap();
    assert!(solid.iter().all(|value| value.is_finite()));
    assert!(skin.iter().all(|value| value.is_finite()));
    assert!(
        skin_iterations.abs_diff(solid_iterations) <= (solid_iterations / 4).max(10),
        "solid iterations {solid_iterations}, skin iterations {skin_iterations}"
    );
    eprintln!("bracket solid iterations {solid_iterations}, skin iterations {skin_iterations}");
}
