use feather_core::fem::analysis::elastic::{INFILL_MODULUS_N, INFILL_STRENGTH_N};
use feather_core::fem::analysis::nonlinear::solve_nonlinear;
use feather_core::fem::model::loads::Load;
use feather_core::fem::model::supports::{Displacement, Supports, resolve};
use feather_core::fem::{Faces, solve_linear_contact};
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl::parse;
use feather_core::mesh::tet10::{Tet10Mesh, tet10};
use feather_core::mesh::{Params, mesh};

/// Pull of the 2 mm cube along x: `F L / (E A) = 40 * 2 / (2000 * 4)`.
const FORCE: f64 = 40.0;
const STRETCH: f64 = 0.01;

fn cube() -> (Geometry, Tet10Mesh) {
    let geometry = Geometry::from_mesh(parse(include_bytes!("../data/cube_ascii.stl")).unwrap());
    let params = Params {
        h_global: 0.5,
        ..Params::default()
    };
    let linear = mesh(&geometry, &params, None, &mut |_, _| {}).unwrap();
    let fe = tet10(&linear, &geometry, &Bvh::new(&geometry.mesh));
    (geometry, fe)
}

fn face_at(fe: &Tet10Mesh, axis: usize, value: f64) -> u32 {
    let index = fe
        .faces
        .iter()
        .position(|face| {
            face.iter()
                .all(|&node| (fe.nodes[node as usize][axis] - value).abs() < 1e-9)
        })
        .unwrap();
    fe.face_ids[index]
}

/// Rollers on the 3 faces at -1 give a uniaxial stress state.
fn rollers(fe: &Tet10Mesh) -> Supports {
    Supports {
        rests_on_faces: (0..3).map(|axis| face_at(fe, axis, -1.0)).collect(),
        ..Supports::default()
    }
}

fn pulled(fe: &Tet10Mesh, fixed: bool) -> Supports {
    Supports {
        displacements: vec![Displacement {
            faces: vec![face_at(fe, 0, 1.0)],
            value: [STRETCH, 0.0, 0.0],
            fixed,
            ..Displacement::default()
        }],
        ..rollers(fe)
    }
}

fn linear(
    geometry: &Geometry,
    fe: &Tet10Mesh,
    supports: &Supports,
    loads: &[Load],
) -> feather_core::fem::analysis::contact::ContactSolution {
    solve_linear_contact(
        &fe.nodes,
        &fe.tets,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(geometry),
        [2000.0, 0.3, 0.0],
        None,
        [0.0; 3],
        supports,
        loads,
        &mut |_, _, _, _| {},
    )
    .unwrap()
}

fn face_nodes(fe: &Tet10Mesh, axis: usize, value: f64) -> Vec<usize> {
    (0..fe.nodes.len())
        .filter(|&node| (fe.nodes[node][axis] - value).abs() < 1e-9)
        .collect()
}

#[test]
fn free_displacement_matches_the_force_that_its_reaction_gives() {
    let (geometry, fe) = cube();
    let set = linear(&geometry, &fe, &pulled(&fe, false), &[]);
    let pushed = linear(
        &geometry,
        &fe,
        &rollers(&fe),
        &[Load::Force {
            faces: vec![face_at(&fe, 0, 1.0)],
            f: [FORCE, 0.0, 0.0],
        }],
    );
    let [reaction] = set.reactions[..] else {
        panic!("one reaction per item")
    };
    assert!((reaction[0] - FORCE).abs() < 1e-3 * FORCE, "{reaction:?}");
    assert!(
        reaction[1].abs() + reaction[2].abs() < 1e-4 * FORCE,
        "{reaction:?}"
    );
    for node in face_nodes(&fe, 0, 1.0) {
        assert!((set.displacement[3 * node] - STRETCH).abs() < 1e-12);
        for axis in 0..3 {
            let difference =
                set.displacement[3 * node + axis] - pushed.displacement[3 * node + axis];
            assert!(difference.abs() < 1e-3 * STRETCH, "node {node} axis {axis}");
        }
    }
}

#[test]
fn fixed_other_directions_stop_the_contraction_of_the_face() {
    let (geometry, fe) = cube();
    let free = linear(&geometry, &fe, &pulled(&fe, false), &[]);
    let clamped = linear(&geometry, &fe, &pulled(&fe, true), &[]);
    let nodes = face_nodes(&fe, 0, 1.0);
    let contraction = |solution: &feather_core::fem::analysis::contact::ContactSolution| {
        nodes
            .iter()
            .map(|&node| {
                solution.displacement[3 * node + 1].abs()
                    + solution.displacement[3 * node + 2].abs()
            })
            .fold(0.0, f64::max)
    };
    assert!(contraction(&free) > 1e-4 * STRETCH);
    assert!(contraction(&clamped) < 1e-12);
    for &node in &nodes {
        assert!((clamped.displacement[3 * node] - STRETCH).abs() < 1e-12);
    }
    assert!(clamped.reactions[0][0] > free.reactions[0][0] * 1.01);
}

#[test]
fn fixed_supports_and_earlier_items_keep_their_nodes() {
    let (geometry, fe) = cube();
    let face = face_at(&fe, 0, 1.0);
    let item = Displacement {
        faces: vec![face],
        value: [STRETCH, 0.0, 0.0],
        ..Displacement::default()
    };
    let supports = Supports {
        fixed_faces: vec![face_at(&fe, 0, -1.0)],
        displacements: vec![item.clone(), item],
        ..Supports::default()
    };
    let (resolved, ..) = resolve(
        &fe.nodes,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        &supports,
    );
    assert_eq!(
        resolved.displacements[0].nodes.len(),
        face_nodes(&fe, 0, 1.0).len()
    );
    assert!(resolved.displacements[1].nodes.is_empty());
    let on_fixed = Supports {
        fixed_faces: vec![face],
        ..supports
    };
    let (resolved, ..) = resolve(
        &fe.nodes,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        &on_fixed,
    );
    assert!(
        resolved
            .displacements
            .iter()
            .all(|item| item.nodes.is_empty())
    );
}

#[test]
fn nonlinear_solves_ramp_the_displacement_with_the_load() {
    let (geometry, fe) = cube();
    let solve = |yield_stress: f64, large_rotation: bool, plasticity: bool| {
        solve_nonlinear(
            &fe.nodes,
            &fe.tets,
            Faces::new(&fe.faces, &fe.quads),
            &fe.face_ids,
            &fe.locks,
            Some(&geometry),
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
            [0.0; 3],
            &pulled(&fe, false),
            &[],
            large_rotation,
            false,
            plasticity,
            &mut |_, _, _, _| false,
        )
        .unwrap()
    };
    let large = solve(1e300, true, false);
    assert_eq!(large.load_fraction, 1.0);
    for node in face_nodes(&fe, 0, 1.0) {
        assert!((large.contact.displacement[3 * node] - STRETCH).abs() < 1e-12);
    }
    assert!((large.contact.reactions[0][0] - FORCE).abs() < 0.02 * FORCE);

    // The strain 0.01 is 2 times the yield strain 0.005, so the stress stays near the yield stress 10.
    let plastic = solve(10.0, false, true);
    let stress = plastic.contact.reactions[0][0] / 4.0;
    assert!((9.9..10.6).contains(&stress), "{stress}");
    assert!(plastic.permanent_displacement.is_some());
}

/// The first step of 0.2 pushes the face by more than the element layer under it allows. The
/// elements under the face move with it, so no step is cut.
#[test]
fn large_set_displacement_needs_no_smaller_step() {
    let (geometry, fe) = cube();
    let push = -0.6;
    let supports = Supports {
        displacements: vec![Displacement {
            faces: vec![face_at(&fe, 0, 1.0)],
            value: [push, 0.0, 0.0],
            ..Displacement::default()
        }],
        ..rollers(&fe)
    };
    let mut stages = Vec::new();
    let solution = solve_nonlinear(
        &fe.nodes,
        &fe.tets,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        1.0,
        [
            2000.0,
            0.3,
            0.0,
            1e300,
            100.0,
            INFILL_STRENGTH_N,
            INFILL_MODULUS_N,
        ],
        [0.0; 3],
        &supports,
        &[],
        true,
        false,
        false,
        &mut |stage, _, _, _| {
            stages.push(stage.to_string());
            false
        },
    )
    .unwrap();
    assert_eq!(solution.load_fraction, 1.0);
    for node in face_nodes(&fe, 0, 1.0) {
        assert!((solution.contact.displacement[3 * node] - push).abs() < 1e-12);
    }
    assert!(!stages.iter().any(|stage| stage.contains("smaller step")));
}
