use std::collections::BTreeMap;
use std::f64::consts::PI;

use feather_core::fem::Faces;
use feather_core::fem::analysis::elastic::{INFILL_MODULUS_N, INFILL_STRENGTH_N, isotropic_d};
use feather_core::fem::analysis::nonlinear::{solve_nonlinear, tet10_nonlinear};
#[cfg(feature = "threads")]
use feather_core::fem::post::post_process;
use feather_core::fem::{
    analysis::contact::ContactSolution,
    model::loads::{Load, load_vector},
    model::supports::{Contact, Supports},
    solve_linear_contact,
};
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl::{self, barycentric};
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

const HEX_TETS: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 3, 2, 7],
    [0, 2, 6, 7],
    [0, 6, 4, 7],
    [0, 4, 5, 7],
    [0, 5, 1, 7],
];

/// Hexahedra of a structured grid, each cut into 6 TET4. Only the cells with a kept center stay.
fn grid(
    size: [f64; 3],
    counts: [usize; 3],
    keep: impl Fn([f64; 3]) -> bool,
) -> (Vec<[f64; 3]>, Vec<[u32; 4]>) {
    let [nx, ny, nz] = counts;
    let corner = |i, j, k| (i + (nx + 1) * (j + (ny + 1) * k)) as u32;
    let mut nodes = Vec::new();
    for k in 0..=nz {
        for j in 0..=ny {
            for i in 0..=nx {
                nodes.push([
                    size[0] * i as f64 / nx as f64,
                    size[1] * j as f64 / ny as f64,
                    size[2] * k as f64 / nz as f64,
                ]);
            }
        }
    }
    let mut tets4 = Vec::new();
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let center = [
                    size[0] * (i as f64 + 0.5) / nx as f64,
                    size[1] * (j as f64 + 0.5) / ny as f64,
                    size[2] * (k as f64 + 0.5) / nz as f64,
                ];
                if keep(center) {
                    let hex: [u32; 8] =
                        std::array::from_fn(|v| corner(i + v % 2, j + v / 2 % 2, k + v / 4));
                    tets4.extend(HEX_TETS.iter().map(|tet| tet.map(|index| hex[index])));
                }
            }
        }
    }
    (nodes, tets4)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| a[axis] - b[axis])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| a[axis] * b[axis]).sum()
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// TET10 mesh from TET4 cells: merges the nodes at the same position, removes the unused nodes,
/// gives each TET4 a positive volume and gives each boundary face the id of its center.
fn part(nodes: Vec<[f64; 3]>, mut tets4: Vec<[u32; 4]>, face_id: impl Fn([f64; 3]) -> u32) -> Mesh {
    let mut used = vec![false; nodes.len()];
    for node in tets4.iter().flatten() {
        used[*node as usize] = true;
    }
    let mut positions = BTreeMap::new();
    let mut index = vec![u32::MAX; nodes.len()];
    let mut merged = Vec::new();
    for (old, node) in nodes.iter().enumerate().filter(|(old, _)| used[*old]) {
        let key = node.map(|value| (value * 1e6).round() as i64);
        index[old] = *positions.entry(key).or_insert_with(|| {
            merged.push(*node);
            merged.len() as u32 - 1
        });
    }
    let mut nodes = merged;
    for tet in &mut tets4 {
        *tet = tet.map(|node| index[node as usize]);
        let [a, b, c, d] = tet.map(|node| nodes[node as usize]);
        let (u, v, w) = (sub(b, a), sub(c, a), sub(d, a));
        if dot(cross(u, v), w) < 0.0 {
            tet.swap(1, 2);
        }
    }
    let boundary = boundary_triangles(&tets4);
    let face_ids = boundary
        .iter()
        .map(|face| {
            let corners = face.map(|node| nodes[node as usize]);
            face_id(std::array::from_fn(|axis| {
                corners.iter().map(|point| point[axis]).sum::<f64>() / 3.0
            }))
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

fn structured_box(nx: usize) -> Mesh {
    let (nodes, tets4) = grid([L, B, H], [nx, 1, 1], |_| true);
    part(nodes, tets4, |center| {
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
        Faces::tri6(&mesh.faces),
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
        Faces::tri6(&mesh.faces),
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
        Faces::tri6(&mesh.faces),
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
            Faces::tri6(&mesh.faces),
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
            Faces::tri6(&mesh.faces),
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

/// Beam on 3 lift pads (ids 10, 11, 12) with a load (id 20) on the top between the first two pads.
/// The side y = 0 (id 2) rests and one node at the middle of the end x = 0 is fixed.
fn beam_on_pads(nx: usize, pad: f64, load_at: [f64; 2]) -> Mesh {
    let (nodes, tets4) = grid([L, B, H], [nx, 1, 1], |_| true);
    part(nodes, tets4, |center| {
        if center[2].abs() < 1e-10 {
            if center[0] < pad {
                10
            } else if (center[0] - 0.5 * L).abs() < 0.5 * pad {
                11
            } else if center[0] > L - pad {
                12
            } else {
                6
            }
        } else if (center[2] - H).abs() < 1e-10 && (load_at[0]..load_at[1]).contains(&center[0]) {
            20
        } else if center[1].abs() < 1e-10 {
            2
        } else {
            5
        }
    })
}

/// Block between 2 walls: lift faces x = 0 (id 10) and x = size (id 11). The bottom (id 4) and
/// the side y = 0 (id 2) rest. The load is on the top (id 20).
fn block_between_walls(size: [f64; 3], counts: [usize; 3]) -> Mesh {
    let (nodes, tets4) = grid(size, counts, |_| true);
    part(nodes, tets4, |center| {
        if center[0].abs() < 1e-10 {
            10
        } else if (center[0] - size[0]).abs() < 1e-10 {
            11
        } else if center[2].abs() < 1e-10 {
            4
        } else if (center[2] - size[2]).abs() < 1e-10 {
            20
        } else if center[1].abs() < 1e-10 {
            2
        } else {
            5
        }
    })
}

/// Plate of 2 squares with side `width`, each with a pin hole of radius `radius` at its center.
/// Each hole is 2 half-cylinder lift faces: x < center (ids 10, 12) and x > center (ids 11, 13).
/// The bottom (id 4) rests. The load is on the end x = 2 width (id 20).
fn plate_with_pin_holes(width: f64, radius: f64, thickness: f64, counts: [usize; 3]) -> Mesh {
    let [around, radial, layers] = counts;
    let index =
        |s: usize, a: usize, k: usize| (s + (radial + 1) * (a % around + around * k)) as u32;
    let mut nodes = Vec::new();
    for k in 0..=layers {
        for a in 0..around {
            for s in 0..=radial {
                let angle = 2.0 * PI * a as f64 / around as f64;
                let (sin, cos) = angle.sin_cos();
                let outer = 0.5 * width / cos.abs().max(sin.abs());
                let distance = radius + (outer - radius) * s as f64 / radial as f64;
                nodes.push([
                    0.5 * width + distance * cos,
                    0.5 * width + distance * sin,
                    thickness * k as f64 / layers as f64,
                ]);
            }
        }
    }
    let mut tets4 = Vec::new();
    for k in 0..layers {
        for a in 0..around {
            for s in 0..radial {
                let hex: [u32; 8] =
                    std::array::from_fn(|v| index(s + v % 2, a + v / 2 % 2, k + v / 4));
                tets4.extend(HEX_TETS.iter().map(|tet| tet.map(|index| hex[index])));
            }
        }
    }
    let count = nodes.len() as u32;
    nodes.extend(
        nodes
            .clone()
            .iter()
            .map(|node| [2.0 * width - node[0], node[1], node[2]]),
    );
    tets4.extend(tets4.clone().iter().map(|tet| tet.map(|node| node + count)));
    part(nodes, tets4, |center| {
        let hole = if center[0] < width { 0.5 } else { 1.5 } * width;
        if center[2].abs() < 1e-10 {
            4
        } else if (center[2] - thickness).abs() < 1e-10 {
            5
        } else if (center[0] - hole).hypot(center[1] - 0.5 * width) < 1.001 * radius {
            10 + 2 * u32::from(hole > width) + u32::from(center[0] > hole)
        } else if (center[0] - 2.0 * width).abs() < 1e-10 {
            20
        } else {
            6
        }
    })
}

/// L-part with legs of thickness `thickness` on 2 walls: lift faces z = 0 (id 10) and x = 0
/// (id 11). The side y = 0 (id 2) rests. The load is on the top of the vertical leg (id 20).
fn l_part(size: f64, width: f64, thickness: f64, counts: [usize; 3]) -> Mesh {
    let (nodes, tets4) = grid([size, width, size], counts, |center| {
        center[0] < thickness || center[2] < thickness
    });
    part(nodes, tets4, |center| {
        if center[2].abs() < 1e-10 {
            10
        } else if center[0].abs() < 1e-10 {
            11
        } else if (center[2] - size).abs() < 1e-10 {
            20
        } else if center[1].abs() < 1e-10 {
            2
        } else {
            5
        }
    })
}

/// No node of a lift face goes into its wall, no wall pulls on a node that touches it, and the
/// support reactions balance the applied load. With `deformed`, the gap is along the wall normal at
/// the point nearest to the deformed node.
fn assert_contact_equilibrium(
    mesh: &Mesh,
    supports: &Supports,
    loads: &[Load],
    displacement: &[f64],
    reaction: &[f64],
    projectors: &[[[f64; 3]; 3]],
    deformed: bool,
) {
    let f = load_vector(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &mesh.locks,
        None,
        1.0,
        0.0,
        [0.0; 3],
        loads,
    );
    let size = mesh
        .nodes
        .iter()
        .map(|node| dot(*node, *node).sqrt())
        .fold(0.0, f64::max);
    let load_norm = f.iter().map(|value| value * value).sum::<f64>().sqrt();
    if !supports.contacts.is_empty() {
        let mut fixed = vec![false; mesh.nodes.len()];
        for (face, id) in mesh.faces.iter().zip(&mesh.face_ids) {
            if supports.fixed_faces.contains(id) {
                for &node in face {
                    fixed[node as usize] = true;
                }
            }
        }
        let net: [f64; 3] = std::array::from_fn(|axis| {
            (0..mesh.nodes.len())
                .filter(|&node| !fixed[node])
                .map(|node| reaction[3 * node + axis])
                .sum()
        });
        let total: [f64; 3] = std::array::from_fn(|axis| f.iter().skip(axis).step_by(3).sum());
        assert!(
            dot(net, net).sqrt() <= 1e-6 * dot(total, total).sqrt(),
            "the pair forces do not cancel: {net:?}"
        );
    }
    let mut normals = BTreeMap::<(u32, u32), [f64; 3]>::new();
    for (face, id) in mesh.faces.iter().zip(&mesh.face_ids) {
        if supports.lift_faces.contains(id) {
            let [a, b, c] = [0, 1, 2].map(|local| mesh.nodes[face[local] as usize]);
            let normal = cross(sub(b, a), sub(c, a));
            for &node in face {
                let sum = normals.entry((node, *id)).or_default();
                *sum = std::array::from_fn(|axis| sum[axis] + normal[axis]);
            }
        }
    }
    let walls: BTreeMap<u32, (stl::Mesh, Bvh)> = supports
        .lift_faces
        .iter()
        .map(|&id| {
            let wall = stl::Mesh {
                vertices: mesh.nodes.clone(),
                triangles: mesh
                    .faces
                    .iter()
                    .zip(&mesh.face_ids)
                    .filter(|(_, face_id)| **face_id == id)
                    .map(|(face, _)| [face[0], face[1], face[2]])
                    .collect(),
            };
            let bvh = Bvh::new(&wall);
            (id, (wall, bvh))
        })
        .collect();
    let unit = |normal: [f64; 3]| normal.map(|value| value / dot(normal, normal).sqrt());
    let mut nodal = BTreeMap::<u32, (f64, f64)>::new();
    for (&(node, id), &normal) in &normals {
        let at = |values: &[f64]| std::array::from_fn(|axis| values[3 * node as usize + axis]);
        let mut normal = unit(normal);
        if deformed {
            let (wall, bvh) = &walls[&id];
            let point = std::array::from_fn(|axis| {
                mesh.nodes[node as usize][axis] + displacement[3 * node as usize + axis]
            });
            let (_, nearest, triangle) = bvh.closest(wall, point);
            let triangle = wall.triangles[triangle as usize];
            normal = [0.0; 3];
            for (vertex, weight) in
                triangle
                    .iter()
                    .zip(barycentric(&wall.vertices, triangle, nearest))
            {
                let vertex_normal = unit(normals[&(*vertex, id)]);
                normal = std::array::from_fn(|axis| normal[axis] + weight * vertex_normal[axis]);
            }
            normal = unit(normal);
        }
        let (gap, force) = nodal
            .entry(node)
            .or_insert((f64::NEG_INFINITY, f64::INFINITY));
        *gap = gap.max(dot(at(displacement), normal));
        *force = force.min(-dot(at(reaction), normal));
    }
    for (node, (gap, force)) in nodal {
        assert!(gap <= 1e-9 * size, "penetration at node {node}: {gap}");
        assert!(
            gap < -1e-9 * size || force >= -1e-6 * load_norm,
            "tension at node {node}: {force} N, gap {gap}, load norm {load_norm}, at {:?}, residual {:?}",
            mesh.nodes[node as usize],
            (0..3)
                .map(|axis| {
                    let r = &reaction[3 * node as usize..3 * node as usize + 3];
                    r[axis] - dot(projectors[node as usize][axis], [r[0], r[1], r[2]])
                })
                .collect::<Vec<_>>()
        );
    }
    let mut total = [0.0; 3];
    for ((projector, f), r) in projectors.iter().zip(f.chunks(3)).zip(reaction.chunks(3)) {
        for (axis, row) in projector.iter().enumerate() {
            total[axis] += f[axis] + r[axis] - dot(*row, [r[0], r[1], r[2]]);
        }
    }
    let applied = [0, 1, 2].map(|axis| f.iter().skip(axis).step_by(3).sum::<f64>());
    assert!(
        dot(total, total).sqrt() <= 1e-3 * dot(applied, applied).sqrt(),
        "reactions {total:?} do not balance the load {applied:?}"
    );
}

fn check_linear(mesh: &Mesh, supports: &Supports, loads: &[Load]) -> ContactSolution {
    let result = solve_linear_contact(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &mesh.locks,
        None,
        [2000.0, 0.3, 0.0],
        None,
        [0.0; 3],
        supports,
        loads,
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let f = load_vector(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &mesh.locks,
        None,
        1.0,
        0.0,
        [0.0; 3],
        loads,
    );
    let mut reaction = result.matrix.mat_vec(&result.displacement);
    for (value, load) in reaction.iter_mut().zip(&f) {
        *value -= load;
    }
    assert_contact_equilibrium(
        mesh,
        supports,
        loads,
        &result.displacement,
        &reaction,
        &result.projectors,
        false,
    );
    result
}

fn check_large_rotation(mesh: &Mesh, supports: &Supports, loads: &[Load]) -> ContactSolution {
    let result = solve_nonlinear(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &mesh.locks,
        None,
        1.0,
        [
            2000.0,
            0.3,
            0.0,
            1.0e300,
            0.0,
            INFILL_STRENGTH_N,
            INFILL_MODULUS_N,
        ],
        [0.0; 3],
        supports,
        loads,
        true,
        false,
        false,
        &mut |_, _, _, _| false,
    )
    .unwrap();
    assert_eq!(result.load_fraction, 1.0, "{:?}", result.note);
    let displacement = &result.contact.displacement;
    let d = isotropic_d(2000.0, 0.3);
    let mut reaction = load_vector(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &mesh.locks,
        None,
        1.0,
        0.0,
        [0.0; 3],
        loads,
    )
    .iter()
    .map(|value| -value)
    .collect::<Vec<_>>();
    for tet in &mesh.tets {
        let reference = tet.map(|node| mesh.nodes[node as usize]);
        let element =
            std::array::from_fn(|index| displacement[3 * tet[index / 3] as usize + index % 3]);
        let internal = tet10_nonlinear(&reference, &element, &d)
            .unwrap()
            .internal_force;
        for (index, value) in internal.iter().enumerate() {
            reaction[3 * tet[index / 3] as usize + index % 3] += value;
        }
    }
    assert_contact_equilibrium(
        mesh,
        supports,
        loads,
        displacement,
        &reaction,
        &result.contact.projectors,
        true,
    );
    result.contact
}

fn beam_case() -> (Mesh, Supports, Vec<Load>) {
    let mesh = beam_on_pads(10, 10.0, [20.0, 30.0]);
    let supports = Supports {
        rests_on_faces: vec![2],
        lift_faces: vec![10, 11, 12],
        fixed_points: vec![[0.0, 0.5 * B, 0.5 * H]],
        ..Supports::default()
    };
    let loads = vec![Load::Force {
        faces: vec![20],
        f: [0.0, 0.0, -100.0],
    }];
    (mesh, supports, loads)
}

fn block_case(counts: [usize; 3]) -> (Mesh, Supports, Vec<Load>) {
    let mesh = block_between_walls([40.0, 20.0, 20.0], counts);
    let supports = Supports {
        rests_on_faces: vec![2, 4],
        lift_faces: vec![10, 11],
        ..Supports::default()
    };
    let loads = vec![Load::Force {
        faces: vec![20],
        f: [100.0, 100.0, -30.0],
    }];
    (mesh, supports, loads)
}

fn plate_case() -> (Mesh, Supports, Vec<Load>) {
    let mesh = plate_with_pin_holes(20.0, 5.0, 4.0, [8, 1, 1]);
    let supports = Supports {
        rests_on_faces: vec![4],
        lift_faces: vec![10, 11, 12, 13],
        ..Supports::default()
    };
    let loads = vec![Load::Force {
        faces: vec![20],
        f: [100.0, 50.0, 0.0],
    }];
    (mesh, supports, loads)
}

fn l_case() -> (Mesh, Supports, Vec<Load>) {
    let mesh = l_part(20.0, 10.0, 10.0, [2, 1, 2]);
    let supports = Supports {
        rests_on_faces: vec![2],
        lift_faces: vec![10, 11],
        ..Supports::default()
    };
    let loads = vec![Load::Force {
        faces: vec![20],
        f: [-100.0, 0.0, -100.0],
    }];
    (mesh, supports, loads)
}

#[test]
fn beam_on_three_lift_pads_linear() {
    let (mesh, supports, loads) = beam_case();
    check_linear(&mesh, &supports, &loads);
}

#[test]
fn beam_on_three_lift_pads_large_rotation() {
    let (mesh, supports, loads) = beam_case();
    check_large_rotation(&mesh, &supports, &loads);
}

#[test]
fn block_between_two_lift_walls_linear() {
    let (mesh, supports, loads) = block_case([3, 8, 8]);
    check_linear(&mesh, &supports, &loads);
}

#[test]
fn only_the_pressed_lift_wall_is_active() {
    let (mesh, supports, loads) = block_case([3, 8, 8]);
    let result = check_linear(&mesh, &supports, &loads);
    let states = |wall: u32| -> Vec<bool> {
        mesh.face_ids
            .iter()
            .zip(&result.active)
            .filter(|(id, _)| **id == wall)
            .map(|(_, active)| *active)
            .collect()
    };
    assert!(states(10).iter().all(|active| !active));
    assert!(states(11).iter().all(|active| *active));
}

#[test]
fn block_between_two_lift_walls_large_rotation() {
    let (mesh, supports, loads) = block_case([2, 4, 4]);
    check_large_rotation(&mesh, &supports, &loads);
}

#[test]
fn plate_on_two_pins_linear() {
    let (mesh, supports, loads) = plate_case();
    check_linear(&mesh, &supports, &loads);
}

#[test]
fn plate_on_two_pins_large_rotation() {
    let (mesh, supports, loads) = plate_case();
    check_large_rotation(&mesh, &supports, &loads);
}

#[test]
fn l_part_on_two_lift_walls_linear() {
    let (mesh, supports, loads) = l_case();
    check_linear(&mesh, &supports, &loads);
}

#[test]
fn l_part_on_two_lift_walls_large_rotation() {
    let (mesh, supports, loads) = l_case();
    check_large_rotation(&mesh, &supports, &loads);
}

/// No node goes through the face of its pair, no pair pulls, and at least one pair pushes.
fn assert_pairs(mesh: &Mesh, solution: &ContactSolution, push: f64) {
    let size = mesh
        .nodes
        .iter()
        .map(|node| dot(*node, *node).sqrt())
        .fold(0.0, f64::max);
    let position = |node: u32| -> [f64; 3] {
        std::array::from_fn(|axis| {
            mesh.nodes[node as usize][axis] + solution.displacement[3 * node as usize + axis]
        })
    };
    for pair in &solution.pairs {
        let mut point = position(pair.node);
        for (&node, shape) in pair.face.iter().zip(&pair.shape) {
            point = std::array::from_fn(|axis| point[axis] - shape * position(node)[axis]);
        }
        let gap = dot(pair.normal, point);
        assert!(
            gap <= 1e-9 * size,
            "penetration at node {}: {gap}",
            pair.node
        );
        assert!(
            pair.force >= -1e-6 * push,
            "tension at node {}: {}",
            pair.node,
            pair.force
        );
    }
    assert!(
        solution
            .pairs
            .iter()
            .any(|pair| pair.active && pair.force > 0.0)
    );
}

/// 2 cantilevers along x, side by side with a gap, fixed at x = 0 (id 0). The side y = 5 of the
/// first (id 30) faces the side y = 5 + gap of the second (id 31). The load is on the free end of
/// the first (id 20). The nodes of the edge y = 5, z = 5 of the first have the edge lock 0.
fn cantilevers(gap: f64) -> Mesh {
    let (mut nodes, mut tets4) = grid([40.0, 5.0, 5.0], [8, 1, 1], |_| true);
    let count = nodes.len() as u32;
    nodes.extend(
        nodes
            .clone()
            .iter()
            .map(|node| [node[0], node[1] + 5.0 + gap, node[2]]),
    );
    tets4.extend(tets4.clone().iter().map(|tet| tet.map(|node| node + count)));
    let mut mesh = part(nodes, tets4, |center| {
        if center[0].abs() < 1e-10 {
            0
        } else if (center[1] - 5.0).abs() < 1e-10 {
            30
        } else if (center[1] - 5.0 - gap).abs() < 1e-10 {
            31
        } else if (center[0] - 40.0).abs() < 1e-10 && center[1] < 5.0 {
            20
        } else {
            5
        }
    });
    for (node, lock) in mesh.nodes.iter().zip(&mut mesh.locks) {
        if (node[1] - 5.0).abs() < 1e-10 && (node[2] - 5.0).abs() < 1e-10 {
            *lock = Lock::Edge(0);
        }
    }
    mesh
}

/// C-shape in x-z: a bottom arm and a top arm of thickness 5, joined at x < 5. The opening between
/// the arms is `gap`. The bottom (id 0) is fixed. The bottom face of the top arm (id 30) faces the
/// top face of the bottom arm (id 31). The load is on the free end of the top arm (id 20).
fn c_shape(gap: f64) -> Mesh {
    let levels = [0.0, 5.0, 5.0 + gap, 10.0 + gap];
    let (mut nodes, tets4) = grid([40.0, 5.0, 3.0], [8, 1, 3], |center| {
        center[0] < 5.0 || !(1.0..2.0).contains(&center[2])
    });
    for node in &mut nodes {
        node[2] = levels[node[2].round() as usize];
    }
    part(nodes, tets4, |center| {
        if center[2].abs() < 1e-10 {
            0
        } else if (center[2] - 5.0 - gap).abs() < 1e-10 && center[0] > 5.0 {
            30
        } else if (center[2] - 5.0).abs() < 1e-10 && center[0] > 5.0 {
            31
        } else if (center[0] - 40.0).abs() < 1e-10 && center[2] > 5.0 + gap {
            20
        } else {
            5
        }
    })
}

fn contact_case(mesh: Mesh, force: [f64; 3], contact: Contact) -> (Mesh, Supports, Vec<Load>) {
    let supports = Supports {
        fixed_faces: vec![0],
        contacts: vec![contact],
        ..Supports::default()
    };
    let loads = vec![Load::Force {
        faces: vec![20],
        f: force,
    }];
    (mesh, supports, loads)
}

fn faces_contact() -> Contact {
    Contact {
        faces: vec![30],
        b_faces: vec![31],
        ..Contact::default()
    }
}

#[test]
fn cantilevers_close_their_gap_linear() {
    let (mesh, supports, loads) = contact_case(cantilevers(0.2), [0.0, 10.0, 0.0], faces_contact());
    assert_pairs(&mesh, &check_linear(&mesh, &supports, &loads), 10.0);
}

#[test]
fn cantilevers_close_their_gap_large_rotation() {
    let (mesh, supports, loads) = contact_case(cantilevers(0.2), [0.0, 10.0, 0.0], faces_contact());
    assert_pairs(&mesh, &check_large_rotation(&mesh, &supports, &loads), 10.0);
}

#[test]
fn c_shape_closes_on_its_arm_linear() {
    let (mesh, supports, loads) = contact_case(c_shape(0.3), [0.0, 0.0, -10.0], faces_contact());
    assert_pairs(&mesh, &check_linear(&mesh, &supports, &loads), 10.0);
}

#[test]
fn c_shape_closes_on_its_arm_large_rotation() {
    let (mesh, supports, loads) = contact_case(c_shape(0.3), [0.0, 0.0, -10.0], faces_contact());
    assert_pairs(&mesh, &check_large_rotation(&mesh, &supports, &loads), 10.0);
}

#[test]
fn cantilever_edge_closes_on_a_face() {
    let contact = Contact {
        edges: vec![0],
        b_faces: vec![31],
        ..Contact::default()
    };
    let (mesh, supports, loads) = contact_case(cantilevers(0.2), [0.0, 10.0, 0.0], contact);
    let solution = check_linear(&mesh, &supports, &loads);
    assert_pairs(&mesh, &solution, 10.0);
    assert!(
        solution
            .pairs
            .iter()
            .all(|pair| pair.side == 0 && mesh.locks[pair.node as usize] == Lock::Edge(0))
    );
}

#[cfg(feature = "gpu")]
#[test]
fn gpu_contact_step_with_tied_nodes_uses_the_mixed_solver() {
    use feather_core::fem::analysis::nonlinear::{TangentDevice, solve_nonlinear_device};
    use feather_core::gpu;
    if let Err(error) = feather_core::util::par::block_on(gpu::init()) {
        eprintln!("Test skipped. There is no GPU adapter: {error}");
        return;
    }
    let (mesh, supports, loads) = contact_case(c_shape(0.3), [0.0, 0.0, -10.0], faces_contact());
    let solve = |device| {
        feather_core::util::par::block_on(solve_nonlinear_device(
            &mesh.nodes,
            &mesh.tets,
            &[],
            &[],
            &vec![false; mesh.tets.len()],
            Faces::tri6(&mesh.faces),
            &mesh.face_ids,
            &mesh.locks,
            None,
            1.0,
            [
                2000.0,
                0.3,
                0.0,
                1.0e300,
                0.0,
                INFILL_STRENGTH_N,
                INFILL_MODULUS_N,
            ],
            None,
            [0.0; 3],
            &supports,
            &loads,
            &[],
            true,
            false,
            false,
            false,
            true,
            &mut |_, _, _, _| false,
            &mut |_, _, _| {},
            device,
        ))
        .unwrap()
    };
    let cpu = solve(TangentDevice::Cpu);
    gpu::select("f32").unwrap();
    gpu::start_report("f32");
    let solution = solve(TangentDevice::GpuF32);
    gpu::select("cpu").unwrap();
    gpu::close();
    assert_eq!(
        gpu::report(),
        gpu::Report {
            tangent: "f32",
            solver: "mixed",
            fallback: Some(gpu::TIED),
        }
    );
    let scale = cpu
        .contact
        .displacement
        .iter()
        .fold(0.0_f64, |scale, value| scale.max(value.abs()));
    for (gpu, cpu) in solution
        .contact
        .displacement
        .iter()
        .zip(&cpu.contact.displacement)
    {
        assert!((gpu - cpu).abs() < 1e-4 * scale, "{gpu} {cpu}");
    }
}
