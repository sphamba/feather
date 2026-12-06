use std::collections::BTreeMap;

#[cfg(feature = "threads")]
use feather_core::fem::post::post_process;
use feather_core::fem::{
    contact::ContactSolution,
    loads::{Load, load_vector},
    solve_linear_contact,
    supports::Supports,
};
use feather_core::mesh::{Lock, boundary_triangles};

const L: f64 = 100.0;
const B: f64 = 10.0;
const H: f64 = 10.0;
const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

struct Mesh {
    nodes: Vec<[f64; 3]>,
    tets: Vec<[u32; 10]>,
    faces: Vec<[u32; 6]>,
    face_ids: Vec<u32>,
    locks: Vec<Lock>,
}

fn structured_box(nx: usize) -> Mesh {
    let ny: usize = 1;
    let nz: usize = 1;
    let corner = |i, j, k| (i + (nx + 1) * (j + (ny + 1) * k)) as u32;
    let mut nodes = Vec::new();
    for k in 0..=nz {
        for j in 0..=ny {
            for i in 0..=nx {
                nodes.push([L * i as f64 / nx as f64, B * j as f64, H * k as f64]);
            }
        }
    }
    let hex_tets = [
        [0, 1, 3, 7],
        [0, 3, 2, 7],
        [0, 2, 6, 7],
        [0, 6, 4, 7],
        [0, 4, 5, 7],
        [0, 5, 1, 7],
    ];
    let mut tets4 = Vec::new();
    for i in 0..nx {
        let hex = [
            corner(i, 0, 0),
            corner(i + 1, 0, 0),
            corner(i, 1, 0),
            corner(i + 1, 1, 0),
            corner(i, 0, 1),
            corner(i + 1, 0, 1),
            corner(i, 1, 1),
            corner(i + 1, 1, 1),
        ];
        tets4.extend(hex_tets.iter().map(|tet| tet.map(|index| hex[index])));
    }
    let boundary = boundary_triangles(&tets4);
    let face_ids = boundary
        .iter()
        .map(|face| {
            let center = face.map(|node| nodes[node as usize]);
            let center: [f64; 3] = std::array::from_fn(|axis| {
                center.iter().map(|point| point[axis]).sum::<f64>() / 3.0
            });
            if center[0].abs() < 1e-10 {
                0
            } else if (center[0] - L).abs() < 1e-10 {
                1
            } else if center[1].abs() < 1e-10 {
                2
            } else if (center[1] - B).abs() < 1e-10 {
                3
            } else if center[2].abs() < 1e-10 {
                if center[0] > L * (nx - 1) as f64 / nx as f64 {
                    4
                } else {
                    6
                }
            } else {
                assert!((center[2] - H).abs() < 1e-10);
                5
            }
        })
        .collect::<Vec<u32>>();

    let mut edge_nodes = BTreeMap::new();
    let tets = tets4
        .iter()
        .map(|tet| {
            let mut tet10 = [0; 10];
            tet10[..4].copy_from_slice(tet);
            for (local, edge) in EDGES.iter().enumerate() {
                let a = tet[edge[0]];
                let b = tet[edge[1]];
                let key = (a.min(b), a.max(b));
                let mid = *edge_nodes.entry(key).or_insert_with(|| {
                    let index = nodes.len() as u32;
                    nodes.push(std::array::from_fn(|axis| {
                        0.5 * (nodes[a as usize][axis] + nodes[b as usize][axis])
                    }));
                    index
                });
                tet10[local + 4] = mid;
            }
            tet10
        })
        .collect();
    let faces = boundary
        .iter()
        .map(|face| {
            let mut face6 = [0; 6];
            face6[..3].copy_from_slice(face);
            for local in 0..3 {
                let a = face[local];
                let b = face[(local + 1) % 3];
                face6[local + 3] = edge_nodes[&(a.min(b), a.max(b))];
            }
            face6
        })
        .collect();
    let locks = vec![Lock::Free; nodes.len()];
    Mesh {
        nodes,
        tets,
        faces,
        face_ids,
        locks,
    }
}

fn solve(
    mesh: &Mesh,
    supports: &Supports,
    force: [f64; 3],
    stages: &mut Vec<String>,
) -> ContactSolution {
    solve_linear_contact(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &mesh.locks,
        None,
        [2000.0, 0.3, 0.0],
        None,
        [0.0; 3],
        supports,
        &[Load::Force {
            faces: vec![1],
            f: force,
        }],
        &mut |stage, _, _, _| stages.push(stage.to_string()),
    )
    .unwrap()
}

fn assert_same(actual: &[f64], expected: &[f64]) {
    let scale = expected
        .iter()
        .map(|value| value * value)
        .sum::<f64>()
        .sqrt();
    let difference = actual
        .iter()
        .zip(expected)
        .map(|(actual, expected)| (actual - expected).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!(
        difference <= 1e-3 * scale,
        "relative difference {}",
        difference / scale
    );
}

/// No node of the lift face 4 goes into the wall, and the wall does not pull on a closed node.
fn assert_no_penetration_or_tension(
    mesh: &Mesh,
    result: &ContactSolution,
    density: f64,
    gravity: [f64; 3],
    loads: &[Load],
) {
    let f = load_vector(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &mesh.locks,
        None,
        1.0,
        density,
        gravity,
        loads,
    );
    let load_norm = f.iter().map(|value| value * value).sum::<f64>().sqrt();
    let reaction = result.matrix.mat_vec(&result.displacement);
    for (face, _) in mesh
        .faces
        .iter()
        .zip(&mesh.face_ids)
        .filter(|(_, id)| **id == 4)
    {
        for &node in face
            .iter()
            .filter(|&&node| mesh.nodes[node as usize][0] > 0.0)
        {
            let z = 3 * node as usize + 2;
            let (gap, force) = (-result.displacement[z], reaction[z] - f[z]);
            assert!(gap <= 1e-9 * L, "penetration at node {node}: {gap}");
            assert!(
                gap < -1e-9 * L || force >= -1e-6 * load_norm,
                "tension at node {node}: {force}"
            );
        }
    }
}

#[test]
fn lift_face_opens_and_stays_active_with_the_load_direction() {
    let mesh = structured_box(4);
    let fixed = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    let lift = Supports {
        lift_faces: vec![4],
        ..fixed.clone()
    };
    let mut stages = Vec::new();
    let without_face = solve(&mesh, &fixed, [0.0, 0.0, 10.0], &mut stages);
    let opened = solve(&mesh, &lift, [0.0, 0.0, 10.0], &mut stages);
    assert!(
        mesh.face_ids
            .iter()
            .zip(&opened.active)
            .all(|(id, active)| *id != 4 || !active)
    );
    assert_same(&opened.displacement, &without_face.displacement);
    assert!(stages.iter().any(|stage| stage == "Contact 1"));
    assert!(stages.iter().any(|stage| stage == "Contact 2"));

    let touches = solve(&mesh, &lift, [0.0, 0.0, -10.0], &mut stages);
    assert!(
        mesh.face_ids
            .iter()
            .zip(&touches.active)
            .all(|(id, active)| *id != 4 || *active)
    );
    let down = [Load::Force {
        faces: vec![1],
        f: [0.0, 0.0, -10.0],
    }];
    assert_no_penetration_or_tension(&mesh, &touches, 0.0, [0.0; 3], &down);
}

#[test]
fn partial_contact_has_no_penetration_or_tension() {
    let mut mesh = structured_box(4);
    for id in &mut mesh.face_ids {
        if *id == 6 {
            *id = 4;
        }
    }
    let supports = Supports {
        fixed_faces: vec![0],
        lift_faces: vec![4],
        ..Supports::default()
    };
    let mut stages = Vec::new();
    let result = solve_linear_contact(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &mesh.locks,
        None,
        [2000.0, 0.3, 2.4e-7],
        None,
        [0.0, 0.0, -9810.0],
        &supports,
        &[Load::Force {
            faces: vec![1],
            f: [0.0, 0.0, 10.0],
        }],
        &mut |stage, _, _, _| stages.push(stage.to_string()),
    )
    .unwrap();
    let lift_indices: Vec<usize> = mesh
        .face_ids
        .iter()
        .enumerate()
        .filter_map(|(index, id)| (*id == 4).then_some(index))
        .collect();
    let active_count = lift_indices
        .iter()
        .filter(|&&index| result.active[index])
        .count();
    let open_count = lift_indices.len() - active_count;
    assert!(active_count > 0);
    assert!(open_count > 0);
    for &index in &lift_indices {
        for node in mesh.faces[index] {
            let gap = -result.displacement[3 * node as usize + 2];
            assert!(gap <= 1e-9 * L, "penetration on face {index}: g = {gap}");
        }
        if result.active[index] {
            assert!(result.forces[index] >= 0.0, "tension on face {index}");
        }
    }
    assert!(
        lift_indices
            .iter()
            .filter(|&&index| !result.active[index])
            .any(|&index| {
                mesh.faces[index]
                    .iter()
                    .any(|&node| -result.displacement[3 * node as usize + 2] < -1e-9 * L)
            })
    );
    eprintln!("partial contact: {active_count} active TRI6 faces, {open_count} open");
}

#[test]
fn partial_contact_has_no_nodal_tension_at_three_mesh_sizes() {
    for nx in [4, 8, 16] {
        let mut mesh = structured_box(nx);
        for id in &mut mesh.face_ids {
            if *id == 6 {
                *id = 4;
            }
        }
        let supports = Supports {
            fixed_faces: vec![0],
            lift_faces: vec![4],
            ..Supports::default()
        };
        let (material, gravity) = ([2000.0, 0.3, 2.4e-7], [0.0, 0.0, -9810.0]);
        let loads = [Load::Force {
            faces: vec![1],
            f: [0.0, 0.0, 10.0],
        }];
        let result = solve_linear_contact(
            &mesh.nodes,
            &mesh.tets,
            &mesh.faces,
            &mesh.face_ids,
            &mesh.locks,
            None,
            material,
            None,
            gravity,
            &supports,
            &loads,
            &mut |_, _, _, _| {},
        )
        .unwrap();
        assert_no_penetration_or_tension(&mesh, &result, material[2], gravity, &loads);
    }
}

#[cfg(feature = "threads")]
#[test]
fn solve_and_post_are_identical_with_one_two_four_and_eight_threads() {
    let mut mesh = structured_box(4);
    for id in &mut mesh.face_ids {
        if *id == 6 {
            *id = 4;
        }
    }
    let supports = Supports {
        fixed_faces: vec![0],
        lift_faces: vec![4],
        ..Supports::default()
    };
    let material = [2000.0, 0.3, 2.4e-7];
    let run = || {
        let result = solve_linear_contact(
            &mesh.nodes,
            &mesh.tets,
            &mesh.faces,
            &mesh.face_ids,
            &mesh.locks,
            None,
            material,
            None,
            [0.0, 0.0, -9810.0],
            &supports,
            &[Load::Force {
                faces: vec![1],
                f: [0.0, 0.0, 10.0],
            }],
            &mut |_, _, _, _| {},
        )
        .unwrap();
        let post = post_process(&mesh.nodes, &mesh.tets, &result.displacement, material);
        (result, post)
    };
    let serial_pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let (serial, serial_post) = serial_pool.install(run);
    for threads in [2, 4, 8] {
        let parallel_pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let (parallel, parallel_post) = parallel_pool.install(run);

        assert_eq!(parallel.displacement, serial.displacement);
        assert_eq!(parallel.active, serial.active);
        assert_eq!(parallel.gaps, serial.gaps);
        assert_eq!(parallel.forces, serial.forces);
        assert_eq!(parallel_post.deformation, serial_post.deformation);
        assert_eq!(parallel_post.stress, serial_post.stress);
        assert_eq!(
            parallel_post.stress_components,
            serial_post.stress_components
        );
        assert_eq!(parallel_post.max_deformation, serial_post.max_deformation);
        assert_eq!(
            parallel_post.max_deformation_at,
            serial_post.max_deformation_at
        );
        assert_eq!(parallel_post.max_von_mises, serial_post.max_von_mises);
        assert_eq!(parallel_post.max_von_mises_at, serial_post.max_von_mises_at);
    }
}
