use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use feather_core::fem::analysis::elastic::{INFILL_MODULUS_N, INFILL_STRENGTH_N, isotropic_d};
use feather_core::fem::analysis::nonlinear::{
    NonlinearSolution, solve_nonlinear, solve_nonlinear_external, tet10_large_strain,
    tet10_nonlinear,
};
use feather_core::fem::model::loads::Load;
use feather_core::fem::model::material::NeoHookean;
use feather_core::fem::model::supports::{Contact, Supports};
use feather_core::fem::{Faces, solve_linear};
use feather_core::mesh::{Lock, boundary_triangles};

/// The load `q₀ cos kx` of the shallow-arch solution at `Q = 2ē`, the full load of AL-1, as 2
/// forces `q₀L/π`. The upper limit point is at `Q = 5.65`.
const ARCH_FORCE: f64 = 35.4;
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
    loads: &[Load],
    supports: &Supports,
    progress: &mut dyn FnMut(&str, usize, f64, f64) -> bool,
) -> Result<NonlinearSolution, String> {
    let infill = 1.0;
    solve_nonlinear(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        infill,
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
        progress,
    )
}

#[cfg(feature = "threads")]
fn solve_large_strain(mesh: &Mesh, loads: &[Load]) -> NonlinearSolution {
    let infill = 1.0;
    solve_nonlinear(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        infill,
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
        &supports(),
        loads,
        true,
        true,
        false,
        &mut |_, _, _, _| false,
    )
    .unwrap()
}

fn solve(mesh: &Mesh, loads: &[Load]) -> NonlinearSolution {
    solve_with_supports(mesh, loads, &supports(), &mut |_, _, _, _| false).unwrap()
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

#[test]
fn small_load_matches_linear_solid() {
    let mesh = structured_box([12.0, 3.0, 3.0], [2, 1, 1]);
    let loads = [Load::Force {
        faces: vec![1],
        f: [2.0e-3, 0.0, -1.0e-3],
    }];
    let locks = vec![Lock::Free; mesh.nodes.len()];
    let linear = solve_linear(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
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
    let nonlinear = solve(&mesh, &loads);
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
    let result = solve(&mesh, &loads);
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
    let result = solve(&mesh, &loads);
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
    let mut stages = Vec::new();
    let result = solve_with_supports(&mesh, &loads, &supports, &mut |stage, _, _, _| {
        stages.push(stage.to_string());
        false
    })
    .unwrap();
    stages.dedup();
    eprintln!("contact stages: {stages:?}");
    for text in [
        "Step 1",
        "Step 1, contact 1",
        "Step 1, contact 1, Newton iteration 1",
        "Step 1, contact 2, Newton iteration 1",
    ] {
        assert!(
            stages.iter().any(|stage| stage == text),
            "missing stage {text}"
        );
    }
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
    let result = solve_with_supports(&mesh, &loads, &supports(), &mut |stage, _, _, _| {
        if stage == format!("Step {}", load_step_calls + 1) {
            load_step_calls += 1;
            return load_step_calls > 1;
        }
        false
    })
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
        Faces::tri6(&mesh.faces),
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
    let mut stages = Vec::new();
    solve_with_supports(&mesh, &loads, &supports(), &mut |stage, _, _, p| {
        assert!(p.is_finite() && (0.0..=1.0).contains(&p), "invalid p {p}");
        maximum = maximum.max(p);
        adjusted.push(maximum);
        stages.push(stage.to_string());
        false
    })
    .unwrap();
    stages.dedup();
    eprintln!("stages: {stages:?}");
    for text in [
        "Step 1",
        "Step 2",
        "Step 2, Newton iteration 1",
        "Step 2, Newton iteration 2",
    ] {
        assert!(
            stages.iter().any(|stage| stage == text),
            "missing stage {text}"
        );
    }
    assert!(!stages.iter().any(|stage| stage.contains("contact")));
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
    let result = solve_with_supports(&mesh, &loads, &supports, &mut |_, _, _, _| false).unwrap();
    assert!(result.load_fraction > 0.0);
    assert!(result.load_fraction < 1.0);
    let expected = format!(
        "The solve stopped at {:.1} % of the load. The part can snap through or buckle at this load.",
        100.0 * result.load_fraction
    );
    assert_eq!(result.note.as_deref(), Some(expected.as_str()));
}

/// A clamped arch of span 60, depth 2 along `y` and width 4, with the shape `e(1 − cos 2πx/60)/2` and the
/// rise `e = 5r`, `r = 2/√12`. The top faces of the middle half have the id 6, and the top faces
/// of the 2 end quarters have the id 7.
fn arch() -> Mesh {
    let mut mesh = structured_box([60.0, 2.0, 4.0], [16, 1, 1]);
    let rise = 10.0 / 12f64.sqrt();
    for position in &mut mesh.nodes {
        position[1] += 0.5 * rise * (1.0 - (2.0 * PI * position[0] / 60.0).cos());
    }
    for (face, id) in mesh.faces.iter().zip(&mut mesh.face_ids) {
        let center_x = face
            .iter()
            .map(|&node| mesh.nodes[node as usize][0])
            .sum::<f64>()
            / 6.0;
        if *id == 3 {
            *id = if (15.0..45.0).contains(&center_x) {
                6
            } else {
                7
            };
        }
    }
    mesh
}

/// The arc-length solve with a dead force `force` along `−y` on the faces with the id 6 and
/// along `+y` on the faces with the id 7. It gives the load fraction of each step.
fn solve_arc(
    mesh: &Mesh,
    supports: &Supports,
    force: f64,
    yield_stress: f64,
) -> (NonlinearSolution, Vec<f64>) {
    let mut fractions = Vec::new();
    let solution = solve_nonlinear_external(
        &mesh.nodes,
        &mesh.tets,
        &[],
        &[],
        &vec![true; mesh.tets.len()],
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        1.0,
        [
            2000.0,
            0.3,
            0.0,
            yield_stress,
            100.0,
            INFILL_STRENGTH_N,
            INFILL_MODULUS_N,
        ],
        None,
        [0.0; 3],
        supports,
        &[
            Load::Force {
                faces: vec![6],
                f: [0.0, -force, 0.0],
            },
            Load::Force {
                faces: vec![7],
                f: [0.0, force, 0.0],
            },
        ],
        &[],
        true,
        false,
        yield_stress < 1e300,
        true,
        &mut |_, _, _, _| false,
        &mut |fraction, _, _| fractions.push(fraction),
    )
    .unwrap();
    (solution, fractions)
}

/// The highest load fraction before the load goes down.
fn upper_limit(fractions: &[f64]) -> f64 {
    let peak = fractions
        .windows(2)
        .position(|pair| pair[1] < pair[0])
        .expect("the load does not go down");
    fractions[peak]
}

fn clamped_ends() -> Supports {
    Supports {
        fixed_faces: vec![0, 1],
        ..Supports::default()
    }
}

#[test]
fn arc_length_follows_a_shallow_arch_through_its_limit_points() {
    let mesh = arch();
    let (result, fractions) = solve_arc(&mesh, &clamped_ends(), ARCH_FORCE, 1e300);
    let peak = upper_limit(&fractions);
    assert!(peak < 1.0);
    assert_eq!(fractions.last(), Some(&1.0));
    assert_eq!(result.load_fraction, 1.0);
    let note = result.note.unwrap();
    assert!(
        note.starts_with(&format!(
            "The load went down after {:.1} % and came back",
            100.0 * peak
        )),
        "{note}"
    );
    let apex = apex_nodes(&mesh, 30.0);
    let deflection = apex
        .iter()
        .map(|&node| result.contact.displacement[3 * node as usize + 1])
        .sum::<f64>()
        / apex.len() as f64;
    let rise = 10.0 / 12f64.sqrt();
    assert!(
        (deflection / (2.0 * rise) + 1.0).abs() < 0.1,
        "apex deflection {deflection}"
    );
}

#[test]
fn arc_length_path_yields_and_unloads_to_the_permanent_shape() {
    let mesh = arch();
    let (result, fractions) = solve_arc(&mesh, &clamped_ends(), ARCH_FORCE, 16.0);
    assert!(upper_limit(&fractions) < 1.0);
    assert_eq!(result.load_fraction, 1.0);
    let permanent = result.permanent_displacement.unwrap();
    let largest = |values: &[f64]| values.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    assert!(largest(&permanent) > 0.0);
    assert!(largest(&permanent) < largest(&result.contact.displacement));
}

/// The top of the stop is at `y = −2`. The apex gets to it after the lower limit point.
#[test]
fn arc_length_path_snaps_the_arch_onto_a_contact_stop() {
    let mut mesh = arch();
    let stop = structured_box([10.0, 2.0, 4.0], [2, 1, 1]);
    let offset = mesh.nodes.len() as u32;
    mesh.nodes
        .extend(stop.nodes.iter().map(|&[x, y, z]| [x + 25.0, y - 4.0, z]));
    mesh.tets
        .extend(stop.tets.iter().map(|tet| tet.map(|node| node + offset)));
    mesh.faces
        .extend(stop.faces.iter().map(|face| face.map(|node| node + offset)));
    mesh.face_ids.extend(stop.face_ids.iter().map(|id| id + 10));
    let corners: BTreeSet<u32> = mesh.tets.iter().flat_map(|tet| tet[..4].to_vec()).collect();
    let count = mesh.nodes.len() as u32;
    let order: Vec<u32> = (0..count)
        .filter(|node| corners.contains(node))
        .chain((0..count).filter(|node| !corners.contains(node)))
        .collect();
    let mut index = vec![0; order.len()];
    for (new, &old) in order.iter().enumerate() {
        index[old as usize] = new as u32;
    }
    mesh.nodes = order.iter().map(|&old| mesh.nodes[old as usize]).collect();
    mesh.tets = mesh
        .tets
        .iter()
        .map(|tet| tet.map(|node| index[node as usize]))
        .collect();
    mesh.faces = mesh
        .faces
        .iter()
        .map(|face| face.map(|node| index[node as usize]))
        .collect();
    let supports = Supports {
        fixed_faces: vec![0, 1, 12],
        contacts: vec![Contact {
            faces: vec![2],
            b_faces: vec![13],
            ..Contact::default()
        }],
        ..Supports::default()
    };
    let (result, fractions) = solve_arc(&mesh, &supports, ARCH_FORCE, 1e300);
    assert!(upper_limit(&fractions) < 1.0);
    assert_eq!(result.load_fraction, 1.0);
    assert!(result.contact.active.iter().any(|&active| active));
    let apex = apex_nodes(&mesh, 30.0);
    for node in apex {
        let [_, y, _] = mesh.nodes[node as usize];
        let bottom = y + result.contact.displacement[3 * node as usize + 1];
        assert!(bottom > -2.01 || y > 3.5, "node {node} at y = {bottom}");
    }
}

/// The arch nodes on the plane `x`.
fn apex_nodes(mesh: &Mesh, x: f64) -> Vec<u32> {
    (0..mesh.nodes.len() as u32)
        .filter(|&node| {
            let [px, py, _] = mesh.nodes[node as usize];
            (px - x).abs() < 1e-9 && py > 2.5
        })
        .collect()
}

fn unit_tet_positions() -> [[f64; 3]; 10] {
    let corners = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    std::array::from_fn(|node| {
        if node < 4 {
            corners[node]
        } else {
            let [a, b] = EDGES[node - 4];
            std::array::from_fn(|component| 0.5 * (corners[a][component] + corners[b][component]))
        }
    })
}

fn affine_displacement<const N: usize>(
    positions: &[[f64; 3]],
    deformation: [[f64; 3]; 3],
) -> [f64; N] {
    std::array::from_fn(|index| {
        let node = index / 3;
        let component = index % 3;
        (0..3)
            .map(|j| deformation[component][j] * positions[node][j])
            .sum::<f64>()
            - positions[node][component]
    })
}

fn largest_absolute(values: impl IntoIterator<Item = f64>) -> f64 {
    values
        .into_iter()
        .fold(0.0_f64, |maximum, value| maximum.max(value.abs()))
}

#[test]
fn ls_1_small_strain_agrees_with_saint_venant_kirchhoff() {
    let positions = unit_tet_positions();
    let deformation = [
        [1.0005, 0.00015, -0.0001],
        [0.0001, 0.99965, 0.0002],
        [-0.00005, 0.00012, 1.00025],
    ];
    let displacement = affine_displacement(&positions, deformation);
    let law = NeoHookean {
        young: 2000.0,
        poisson: 0.3,
    };
    let large = tet10_large_strain(&positions, &displacement, law).unwrap();
    let legacy = tet10_nonlinear(&positions, &displacement, &isotropic_d(2000.0, 0.3)).unwrap();
    let force_scale = largest_absolute(legacy.internal_force);
    let force_error = largest_absolute(
        large
            .internal_force
            .iter()
            .zip(legacy.internal_force)
            .map(|(&actual, reference)| actual - reference),
    ) / force_scale;
    let mut stress_error = 0.0_f64;
    for (actual, reference) in large.quadrature.iter().zip(legacy.quadrature) {
        let scale = largest_absolute(reference.second_piola.concat());
        let error = largest_absolute(
            actual
                .second_piola
                .concat()
                .into_iter()
                .zip(reference.second_piola.concat())
                .map(|(actual, reference)| actual - reference),
        );
        stress_error = stress_error.max(error / scale);
    }
    assert!(force_error < 0.005, "force error {force_error}");
    assert!(stress_error < 0.005, "stress error {stress_error}");
    eprintln!("LS 1: force error {force_error:.6e}, stress error {stress_error:.6e}");
}

#[test]
fn ls_2_ninety_degree_rigid_rotation_has_zero_stress() {
    let rotation = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    let law = NeoHookean {
        young: 2000.0,
        poisson: 0.3,
    };
    let tet = unit_tet_positions();
    let displacement = affine_displacement(&tet, rotation);
    let tet_result = tet10_large_strain(&tet, &displacement, law).unwrap();
    let maximum = [
        largest_absolute(tet_result.internal_force),
        largest_absolute(
            tet_result
                .quadrature
                .iter()
                .flat_map(|state| state.cauchy.concat()),
        ),
    ]
    .into_iter()
    .fold(0.0_f64, f64::max);
    assert!(maximum < 1e-9, "maximum residual quantity {maximum}");
    eprintln!("LS 2: maximum force/stress magnitude {maximum:.6e}");
}

#[test]
fn ls_3_uniaxial_stretch_to_100_percent_matches_analytic_force() {
    let positions = unit_tet_positions();
    let young = 2000.0;
    let poisson = 0.3;
    let law = NeoHookean { young, poisson };
    let lambda = 2.0;
    let mu = young / (2.0 * (1.0 + poisson));
    let kappa = young / (3.0 * (1.0 - 2.0 * poisson));
    let transverse_stress = |lateral: f64| {
        let j = lambda * lateral * lateral;
        let q = mu * j.powf(-2.0 / 3.0);
        let trace = lambda * lambda + 2.0 * lateral * lateral;
        0.5 * kappa * (j * j - 1.0) + q * (lateral * lateral - trace / 3.0)
    };
    let mut low = 0.05;
    let mut high = 1.0;
    for _ in 0..100 {
        let middle = 0.5 * (low + high);
        if transverse_stress(middle) < 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    let lateral = 0.5 * (low + high);
    let deformation = [[lambda, 0.0, 0.0], [0.0, lateral, 0.0], [0.0, 0.0, lateral]];
    let displacement = affine_displacement(&positions, deformation);
    let result = tet10_large_strain(&positions, &displacement, law).unwrap();
    // Affine virtual work gives the resultant conjugate to axial stretch.
    let actual = 3.0
        * positions
            .iter()
            .enumerate()
            .map(|(node, position)| result.internal_force[3 * node] * position[0])
            .sum::<f64>();
    let j = lambda * lateral * lateral;
    let q = mu * j.powf(-2.0 / 3.0);
    let trace = lambda * lambda + 2.0 * lateral * lateral;
    let axial_kirchhoff = 0.5 * kappa * (j * j - 1.0) + q * (lambda * lambda - trace / 3.0);
    let expected = 0.5 * axial_kirchhoff / lambda;
    let error = (actual - expected).abs() / expected.abs();
    assert!(error < 0.01, "force {actual} != analytic {expected}");
    eprintln!(
        "LS 3: force {actual:.12} N, analytic {expected:.12} N, error {error:.6e}, lateral stretch {lateral:.12}"
    );
}

#[test]
fn ls_4_large_strain_tet10_tangent_matches_finite_differences() {
    let law = NeoHookean {
        young: 2000.0,
        poisson: 0.3,
    };
    let tet = unit_tet_positions();
    let deformation = [[1.02, 0.12, -0.06], [0.08, 0.93, 0.05], [-0.03, 0.07, 1.05]];
    let mut displacement = affine_displacement(&tet, deformation);
    for (index, value) in displacement.iter_mut().enumerate() {
        *value += 0.0005 * ((17 * index + 3) % 11) as f64;
    }
    let result = tet10_large_strain(&tet, &displacement, law).unwrap();
    let scale = largest_absolute(result.tangent.concat());
    let step = 1e-6;
    let mut tet_error = 0.0_f64;
    for column in 0..30 {
        let mut plus = displacement;
        let mut minus = displacement;
        plus[column] += step;
        minus[column] -= step;
        let f_plus = tet10_large_strain(&tet, &plus, law).unwrap().internal_force;
        let f_minus = tet10_large_strain(&tet, &minus, law)
            .unwrap()
            .internal_force;
        for row in 0..30 {
            let numerical = (f_plus[row] - f_minus[row]) / (2.0 * step);
            tet_error = tet_error.max((result.tangent[row][column] - numerical).abs() / scale);
        }
    }

    assert!(tet_error < 1e-5, "TET10 tangent error {tet_error}");
    eprintln!("LS 4: TET10 error {tet_error:.6e}");
}

fn displacement_fingerprint(displacement: &[f64]) -> u64 {
    displacement.iter().fold(0xcbf29ce484222325, |hash, value| {
        (hash ^ value.to_bits()).wrapping_mul(0x100000001b3)
    })
}

#[test]
fn ls_6_legacy_displacements_match_fixed_bitwise_fingerprints() {
    let mesh = structured_box([12.0, 3.0, 3.0], [2, 1, 1]);
    let loads = [Load::Force {
        faces: vec![1],
        f: [2.0e-3, 0.0, -1.0e-3],
    }];
    let locks = vec![Lock::Free; mesh.nodes.len()];
    let linear = solve_linear(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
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
    let nonlinear = solve(&mesh, &loads);
    let linear_hash = displacement_fingerprint(&linear);
    let nonlinear_hash = displacement_fingerprint(&nonlinear.contact.displacement);
    eprintln!(
        "LS 6: all-off fingerprint {linear_hash:016x}, rotations-only fingerprint {nonlinear_hash:016x}, tip z {:.12} / {:.12} mm",
        tip_displacement(&mesh, &linear, 2),
        tip_displacement(&mesh, &nonlinear.contact.displacement, 2),
    );
    assert_eq!(linear_hash, 0x3a4f56d9a0e79029);
    assert_eq!(nonlinear_hash, 0xca85029952223647);
}

#[cfg(feature = "threads")]
#[test]
fn ls_7_large_strain_is_identical_with_one_two_four_and_eight_threads() {
    let mesh = structured_box([12.0, 3.0, 3.0], [1, 1, 1]);
    let loads = [Load::Force {
        faces: vec![1],
        f: [0.02, 0.0, -0.01],
    }];
    let run = || solve_large_strain(&mesh, &loads);
    let serial = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(run);
    let fingerprint = |solution: &NonlinearSolution| {
        let mut values = solution.contact.displacement.clone();
        for state in solution.tet_quadrature.iter().flatten() {
            values.extend(state.cauchy.concat());
        }
        for state in solution.prism_quadrature.iter().flatten() {
            values.extend(state.cauchy.concat());
        }
        displacement_fingerprint(&values)
    };
    let expected = fingerprint(&serial);
    eprintln!("LS 7: one thread result fingerprint {expected:016x}");
    for threads in [2, 4, 8] {
        let actual = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(run);
        assert_eq!(actual.contact.displacement, serial.contact.displacement);
        assert_eq!(actual.max_strain, serial.max_strain);
        assert_eq!(actual.load_fraction, serial.load_fraction);
        let hash = fingerprint(&actual);
        eprintln!("LS 7: {threads} threads result fingerprint {hash:016x}");
        assert_eq!(hash, expected);
    }
}

fn solve_plastic(mesh: &Mesh, flags: [bool; 2], force: f64) -> NonlinearSolution {
    solve_nonlinear(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        1.0,
        [
            2000.0,
            0.3,
            0.0,
            20.0,
            100.0,
            INFILL_STRENGTH_N,
            INFILL_MODULUS_N,
        ],
        [0.0; 3],
        &supports(),
        &[Load::Force {
            faces: vec![1],
            f: [0.0, 0.0, -force],
        }],
        flags[0],
        flags[1],
        true,
        &mut |_, _, _, _| false,
    )
    .unwrap()
}

#[test]
fn nonlinear_permanent_deformation_matches_small_strain_for_small_rotation() {
    let mesh = structured_box([40.0, 10.0, 10.0], [8, 2, 2]);
    let permanent_tip = |flags| {
        let result = solve_plastic(&mesh, flags, 140.0);
        tip_displacement(&mesh, result.permanent_displacement.as_ref().unwrap(), 2)
    };
    let small = permanent_tip([false, false]);
    assert!(small < -0.1, "small-strain permanent tip {small}");
    for flags in [[true, false], [true, true]] {
        let actual = permanent_tip(flags);
        let error = (actual - small).abs() / small.abs();
        eprintln!(
            "permanent tip {flags:?}: {actual:.6} mm, small strain {small:.6} mm, error {error:.4}"
        );
        assert!(error < 0.03, "permanent tip {actual} != {small}");
    }
}

#[test]
fn large_rotation_permanent_deformation_is_less_than_loaded_deformation() {
    let mesh = structured_box([100.0, 10.0, 10.0], [20, 2, 2]);
    for flags in [[true, false], [true, true]] {
        let result = solve_plastic(&mesh, flags, 60.0);
        let loaded = tip_displacement(&mesh, &result.contact.displacement, 2);
        let permanent = tip_displacement(&mesh, result.permanent_displacement.as_ref().unwrap(), 2);
        eprintln!("tip {flags:?}: loaded {loaded:.4} mm, permanent {permanent:.4} mm");
        assert_eq!(result.load_fraction, 1.0);
        assert!(loaded < -15.0, "loaded tip {loaded}");
        assert!(
            permanent < 0.2 * loaded && permanent > loaded,
            "permanent tip {permanent}, loaded tip {loaded}"
        );
    }
}
