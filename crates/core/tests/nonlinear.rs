use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use feather_core::fem::loads::Load;
use feather_core::fem::nonlinear::{NonlinearSolution, solve_nonlinear};
use feather_core::fem::supports::Supports;
use feather_core::fem::{SkinRegions, solve_linear, solve_linear_skin};
use feather_core::mesh::{Lock, boundary_triangles};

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
    dimensions: [f64; 3],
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
        dimensions,
        nodes,
        tets,
        faces,
        face_ids,
    }
}

fn single_tet_beam(dimensions: [f64; 3]) -> Mesh {
    let mut nodes = vec![
        [0.0, 0.0, 0.0],
        [dimensions[0], 0.0, 0.0],
        [0.0, dimensions[1], 0.0],
        [0.0, 0.0, dimensions[2]],
        [0.0; 3],
        [0.0; 3],
        [0.0; 3],
        [0.0; 3],
        [0.0; 3],
        [0.0; 3],
    ];
    let mut tet = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    for (local, &[a, b]) in EDGES.iter().enumerate() {
        nodes[local + 4] =
            std::array::from_fn(|component| 0.5 * (nodes[a][component] + nodes[b][component]));
        tet[local + 4] = (local + 4) as u32;
    }
    let boundary = boundary_triangles(&[[0, 1, 2, 3]]);
    let face_ids = boundary
        .iter()
        .map(|face| {
            let center: [f64; 3] = std::array::from_fn(|component| {
                face.iter()
                    .map(|&node| nodes[node as usize][component])
                    .sum::<f64>()
                    / 3.0
            });
            if center[2].abs() < 1e-10 {
                4
            } else if center[0].abs() < 1e-10 {
                0
            } else if center[1].abs() < 1e-10 {
                2
            } else {
                1
            }
        })
        .collect();
    let faces = boundary
        .iter()
        .map(|face| {
            let mut result = [0; 6];
            result[..3].copy_from_slice(face);
            for local in 0..3 {
                let a = face[local] as usize;
                let b = face[(local + 1) % 3] as usize;
                let edge = EDGES
                    .iter()
                    .position(|&[first, second]| {
                        (first == a && second == b) || (first == b && second == a)
                    })
                    .unwrap();
                result[local + 3] = (edge + 4) as u32;
            }
            result
        })
        .collect();
    Mesh {
        dimensions,
        nodes,
        tets: vec![tet],
        faces,
        face_ids,
    }
}

fn supports() -> Supports {
    Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    }
}

fn solve_with_supports(
    mesh: &Mesh,
    regions: &SkinRegions,
    loads: &[Load],
    supports: &Supports,
    progress: &mut dyn FnMut(&str, usize, f64, f64) -> bool,
) -> Result<NonlinearSolution, String> {
    solve_nonlinear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        regions,
        0.2,
        0.5,
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        supports,
        loads,
        progress,
    )
}

fn solve(mesh: &Mesh, regions: &SkinRegions, loads: &[Load]) -> NonlinearSolution {
    solve_with_supports(mesh, regions, loads, &supports(), &mut |_, _, _, _| false).unwrap()
}

fn tip_nodes(mesh: &Mesh) -> BTreeSet<u32> {
    mesh.faces
        .iter()
        .zip(&mesh.face_ids)
        .filter(|(_, id)| **id == 1 || **id >= 6)
        .flat_map(|(face, _)| face.iter().copied())
        .collect()
}

fn tip_displacement(mesh: &Mesh, displacement: &[f64], component: usize) -> f64 {
    let nodes = tip_nodes(mesh);
    nodes
        .iter()
        .map(|&node| displacement[3 * node as usize + component])
        .sum::<f64>()
        / nodes.len() as f64
}

fn tip_position(mesh: &Mesh, displacement: &[f64], component: usize) -> f64 {
    tip_displacement(mesh, displacement, component)
        + if component == 0 {
            mesh.dimensions[0]
        } else {
            0.0
        }
}

fn relative_difference(actual: &[f64], reference: &[f64]) -> f64 {
    let scale = reference
        .iter()
        .fold(0.0_f64, |scale: f64, &value| scale.max(value.abs()));
    actual
        .iter()
        .zip(reference)
        .fold(0.0_f64, |difference, (&actual, &reference)| {
            difference.max((actual - reference).abs())
        })
        / scale
}

fn long_side_regions(mesh: &Mesh) -> SkinRegions {
    SkinRegions {
        faces: mesh
            .face_ids
            .iter()
            .enumerate()
            .filter_map(|(index, &id)| (id >= 2).then_some(index))
            .collect(),
        solid_tets: vec![false; mesh.tets.len()],
    }
}

#[test]
fn small_load_matches_linear_solid_and_skin() {
    let mesh = structured_box([12.0, 3.0, 3.0], [2, 1, 1]);
    let loads = [Load::Force {
        faces: vec![1],
        f: [2.0e-3, 0.0, -1.0e-3],
    }];
    let locks = vec![Lock::Free; mesh.nodes.len()];
    let solid_regions = SkinRegions::solid(mesh.tets.len());
    let linear = solve_linear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &locks,
        None,
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports(),
        &loads,
        &mut |_, _, _| {},
    )
    .unwrap();
    let nonlinear = solve(&mesh, &solid_regions, &loads);
    let solid_error = relative_difference(&nonlinear.contact.displacement, &linear);
    assert_eq!(nonlinear.load_fraction, 1.0);
    assert_eq!(nonlinear.note, None);
    assert!(
        nonlinear.max_strain < 1.0e-5,
        "small solid load max strain {}",
        nonlinear.max_strain
    );
    assert!(
        solid_error <= 0.005,
        "solid maximum relative displacement error {solid_error:.6}, linear tip z {:.9} mm, nonlinear tip z {:.9} mm",
        tip_displacement(&mesh, &linear, 2),
        tip_displacement(&mesh, &nonlinear.contact.displacement, 2),
    );

    let skin_regions = long_side_regions(&mesh);
    let linear_skin = solve_linear_skin(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &locks,
        None,
        &skin_regions,
        0.2,
        0.5,
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports(),
        &loads,
        &mut |_, _, _| {},
    )
    .unwrap();
    let nonlinear_skin = solve(&mesh, &skin_regions, &loads);
    let skin_error = relative_difference(&nonlinear_skin.contact.displacement, &linear_skin);
    assert_eq!(nonlinear_skin.load_fraction, 1.0);
    assert_eq!(nonlinear_skin.note, None);
    assert!(
        nonlinear_skin.max_strain < 1.0e-5,
        "small skin load max strain {}",
        nonlinear_skin.max_strain
    );
    assert!(
        skin_error <= 0.005,
        "skin maximum relative displacement error {skin_error:.6}, linear tip z {:.9} mm, nonlinear tip z {:.9} mm",
        tip_displacement(&mesh, &linear_skin, 2),
        tip_displacement(&mesh, &nonlinear_skin.contact.displacement, 2),
    );
    eprintln!(
        "small load: solid error {solid_error:.6}, skin error {skin_error:.6}, max strain {:.6e} / {:.6e}",
        nonlinear.max_strain, nonlinear_skin.max_strain
    );
}

#[test]
#[ignore = "release benchmark"]
fn tip_moment_bends_cantilever_to_half_circle() {
    const L: f64 = 200.0;
    const B: f64 = 2.0;
    const H: f64 = 2.0;
    const E: f64 = 2000.0;
    let mesh = structured_box([L, B, H], [24, 2, 1]);
    let moment = PI * E * B * H.powi(3) / 12.0 / L;
    let loads = [Load::Moment {
        faces: vec![1],
        m: [0.0, 0.0, moment],
    }];
    let result = solve(&mesh, &SkinRegions::solid(mesh.tets.len()), &loads);
    let actual = tip_displacement(&mesh, &result.contact.displacement, 1);
    let expected = 2.0 * L / PI;
    let axial = tip_position(&mesh, &result.contact.displacement, 0);
    assert_eq!(result.load_fraction, 1.0);
    assert!(result.max_strain < 0.03, "max strain {}", result.max_strain);
    assert!(
        (actual - expected).abs() <= 0.02 * expected,
        "half-circle tip y {actual:.6} mm != reference {expected:.6} mm ({:.3}% error), tip x position {axial:.6} mm, max strain {:.6}",
        100.0 * (actual - expected).abs() / expected,
        result.max_strain,
    );
    eprintln!(
        "tip moment: y {actual:.6} mm, reference {expected:.6} mm, x position {axial:.6} mm, max strain {:.6}",
        result.max_strain
    );
}

#[test]
fn large_tip_force_matches_elastica_deflection() {
    const L: f64 = 200.0;
    const B: f64 = 2.0;
    const H: f64 = 2.0;
    const E: f64 = 2000.0;
    let mesh = structured_box([L, B, H], [24, 1, 1]);
    let force = 2.0 * E * B * H.powi(3) / 12.0 / L.powi(2);
    let loads = [Load::Force {
        faces: vec![1],
        f: [0.0, force, 0.0],
    }];
    let result = solve(&mesh, &SkinRegions::solid(mesh.tets.len()), &loads);
    let actual = tip_displacement(&mesh, &result.contact.displacement, 1);
    let expected = 0.493 * L;
    assert_eq!(result.load_fraction, 1.0);
    assert!(result.max_strain < 0.03, "max strain {}", result.max_strain);
    assert!(
        (actual - expected).abs() <= 0.02 * expected,
        "large-force tip deflection {actual:.6} mm != reference {expected:.6} mm ({:.3}% error), max strain {:.6}",
        100.0 * (actual - expected).abs() / expected,
        result.max_strain,
    );
    eprintln!(
        "large tip force: deflection {actual:.6} mm, reference {expected:.6} mm, max strain {:.6}",
        result.max_strain
    );
}

#[test]
fn nonlinear_beam_contacts_lift_face_without_penetration() {
    let mesh = single_tet_beam([20.0, 2.0, 2.0]);
    let supports = Supports {
        rests_on_faces: vec![0, 2],
        lift_faces: vec![4],
        ..Supports::default()
    };
    let loads = [Load::Force {
        faces: vec![1],
        f: [0.0, 0.0, -0.01],
    }];
    let result = solve_with_supports(
        &mesh,
        &SkinRegions::solid(mesh.tets.len()),
        &loads,
        &supports,
        &mut |_, _, _, _| false,
    )
    .unwrap();
    assert_eq!(result.load_fraction, 1.0);
    let contact_nodes = mesh
        .faces
        .iter()
        .zip(&mesh.face_ids)
        .filter(|(_, id)| **id == 4)
        .flat_map(|(face, _)| face.iter().copied())
        .collect::<BTreeSet<_>>();
    let largest_penetration = contact_nodes
        .iter()
        .map(|&node| result.contact.displacement[3 * node as usize + 2])
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        largest_penetration <= 1e-9 * mesh.dimensions[0],
        "penetration {largest_penetration}"
    );
    let contact_force: f64 = result
        .contact
        .forces
        .iter()
        .zip(&mesh.face_ids)
        .filter_map(|(&force, &id)| (id == 4).then_some(force))
        .sum();
    assert!(
        (contact_force - 0.01).abs() < 1e-7,
        "contact force {contact_force} N"
    );
    assert!(tip_displacement(&mesh, &result.contact.displacement, 2) < 0.0);
}

#[test]
fn progress_stop_returns_cached_complete_load_step() {
    let mesh = structured_box([12.0, 3.0, 3.0], [2, 1, 1]);
    let loads = [Load::Force {
        faces: vec![1],
        f: [2.0e-3, 0.0, -1.0e-3],
    }];
    let mut load_step_calls = 0;
    let result = solve_with_supports(
        &mesh,
        &SkinRegions::solid(mesh.tets.len()),
        &loads,
        &supports(),
        &mut |stage, iteration, _, _| {
            if stage.starts_with("Load step") && iteration == 0 {
                load_step_calls += 1;
                return load_step_calls > 1;
            }
            false
        },
    )
    .unwrap();
    assert_eq!(load_step_calls, 2);
    assert_eq!(result.load_fraction, 0.2);
    assert_eq!(
        result.note.as_deref(),
        Some("The result is at 20.0 % of the load")
    );

    let reduced_loads = [Load::Force {
        faces: vec![1],
        f: [0.2 * 2.0e-3, 0.0, -0.2e-3],
    }];
    let linear = solve_linear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports(),
        &reduced_loads,
        &mut |_, _, _| {},
    )
    .unwrap();
    let difference = relative_difference(&result.contact.displacement, &linear);
    assert!(difference < 0.005, "cached displacement error {difference}");
}

#[test]
fn nonlinear_progress_is_monotone_and_reaches_one() {
    let mesh = structured_box([12.0, 3.0, 3.0], [2, 1, 1]);
    let loads = [Load::Force {
        faces: vec![1],
        f: [2.0e-3, 0.0, -1.0e-3],
    }];
    let mut maximum = 0.0_f64;
    let mut adjusted = Vec::new();
    let mut load_step_calls = 0;
    solve_with_supports(
        &mesh,
        &SkinRegions::solid(mesh.tets.len()),
        &loads,
        &supports(),
        &mut |stage, iteration, _, p| {
            assert!(p.is_finite() && (0.0..=1.0).contains(&p), "invalid p {p}");
            maximum = maximum.max(p);
            adjusted.push(maximum);
            if stage.starts_with("Load step") && iteration == 0 {
                load_step_calls += 1;
            }
            false
        },
    )
    .unwrap();
    assert!(load_step_calls > 1);
    assert!(adjusted.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(adjusted.last(), Some(&1.0));
    eprintln!("adjusted p: {adjusted:?}");
}

#[test]
fn unstable_shallow_arch_returns_partial_step_with_note() {
    let mut mesh = structured_box([60.0, 2.0, 1.0], [6, 1, 1]);
    for position in &mut mesh.nodes {
        let x = position[0] / 60.0;
        position[1] += 12.0 * x * (1.0 - x);
    }
    for (face, id) in mesh.faces.iter().zip(&mut mesh.face_ids) {
        let center_x = face
            .iter()
            .map(|&node| mesh.nodes[node as usize][0])
            .sum::<f64>()
            / 6.0;
        if *id == 5 && (20.0..40.0).contains(&center_x) {
            *id = 6;
        }
    }
    let supports = Supports {
        fixed_faces: vec![0, 1],
        ..Supports::default()
    };
    let loads = [Load::Force {
        faces: vec![6],
        f: [0.0, -10000.0, 0.0],
    }];
    let result = solve_with_supports(
        &mesh,
        &SkinRegions::solid(mesh.tets.len()),
        &loads,
        &supports,
        &mut |_, _, _, _| false,
    )
    .unwrap();
    assert!(result.load_fraction > 0.0);
    assert!(result.load_fraction < 1.0);
    let expected = format!(
        "The solve stopped at {:.1} % of the load. The part can snap through or buckle at this load.",
        100.0 * result.load_fraction
    );
    assert_eq!(result.note.as_deref(), Some(expected.as_str()));
}
