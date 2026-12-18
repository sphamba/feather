use feather_core::fem::analysis::contact::ContactSolution;
use feather_core::fem::model::loads::Load;
use feather_core::fem::model::supports::{Supports, SurfacePoint, resolve};
use feather_core::fem::{Faces, solve_linear_contact};
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl::parse;
use feather_core::mesh::tet10::{Tet10Mesh, tet10};
use feather_core::mesh::{Params, mesh};

const DOWN: [f64; 3] = [0.0, 0.0, -1.0];

fn cube() -> (Geometry, Tet10Mesh) {
    let geometry = Geometry::from_mesh(parse(include_bytes!("../data/cube_ascii.stl")).unwrap());
    let params = Params {
        h_global: 0.25,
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

fn solve(
    geometry: &Geometry,
    fe: &Tet10Mesh,
    supports: &Supports,
    loaded: u32,
    force: [f64; 3],
) -> ContactSolution {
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
        &[Load::Force {
            faces: vec![loaded],
            f: force,
        }],
        &mut |_, _, _, _| {},
    )
    .unwrap()
}

fn node_vector(values: &[f64], node: usize) -> [f64; 3] {
    std::array::from_fn(|axis| values[3 * node + axis])
}

fn assert_same(actual: &[f64], expected: &[f64]) {
    let norm = |values: &mut dyn Iterator<Item = f64>| values.map(|v| v * v).sum::<f64>().sqrt();
    let difference = norm(&mut actual.iter().zip(expected).map(|(a, b)| a - b));
    let scale = norm(&mut expected.iter().copied());
    assert!(
        difference <= 1e-5 * scale,
        "relative difference {}",
        difference / scale
    );
}

#[test]
fn resting_and_lifting_points_hold_the_normal_at_one_node() {
    let (geometry, fe) = cube();
    let fixed = Supports {
        fixed_faces: vec![face_at(&fe, 0, -1.0)],
        ..Supports::default()
    };
    let loaded = face_at(&fe, 0, 1.0);
    let point = SurfacePoint {
        point: [0.5, 0.1, -1.0],
        normal: DOWN,
        radius: 0.0,
    };
    let resting = Supports {
        rest_points: vec![point],
        ..fixed.clone()
    };
    let lifting = Supports {
        lift_points: vec![point],
        ..fixed.clone()
    };
    let (resolved, faces, ..) = resolve(
        &fe.nodes,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        &resting,
    );
    assert_eq!(faces.len(), fe.faces.len() + 1);
    assert_eq!(resolved.point_normals.len(), 1);
    let node = faces[fe.faces.len()][0] as usize;
    let added = fe.faces.len();

    for force in [[0.0, 0.0, -1.0], [0.0, 0.0, 1.0]] {
        let solution = solve(&geometry, &fe, &resting, loaded, force);
        let peak = solution
            .displacement
            .iter()
            .fold(0.0_f64, |peak, value| peak.max(value.abs()));
        let normal_displacement = node_vector(&solution.displacement, node)[2];
        assert!(normal_displacement.abs() <= 1e-9 * peak);
        let reaction = node_vector(&solution.matrix.mat_vec(&solution.displacement), node);
        assert!(reaction[2] * force[2] < 0.0, "reaction {reaction:?}");
    }

    let free = solve(&geometry, &fe, &fixed, loaded, [0.0, 0.0, 1.0]);
    let opened = solve(&geometry, &fe, &lifting, loaded, [0.0, 0.0, 1.0]);
    assert!(!opened.active[added]);
    assert!(node_vector(&opened.displacement, node)[2] > 0.0);
    assert_same(&opened.displacement, &free.displacement);

    let rests = solve(&geometry, &fe, &resting, loaded, DOWN);
    let touches = solve(&geometry, &fe, &lifting, loaded, DOWN);
    assert!(touches.active[added]);
    assert!(touches.forces[added] > 0.0);
    assert_same(&touches.displacement, &rests.displacement);
}

#[test]
fn fixed_edge_radius_fixes_the_surface_nodes_near_the_edge() {
    let (geometry, fe) = cube();
    let at = |point: u32| geometry.mesh.vertices[point as usize];
    let edge = geometry
        .edges
        .iter()
        .position(|edge| {
            edge.points
                .iter()
                .all(|&point| at(point)[1] == -1.0 && at(point)[2] == -1.0)
        })
        .unwrap() as u32;
    let radius = 0.6;
    let supports = Supports {
        fixed_edges: vec![edge],
        fixed_radii: vec![radius],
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
    let distance = |node: u32| {
        let [_, y, z] = fe.nodes[node as usize];
        (y + 1.0).hypot(z + 1.0)
    };
    let fixed: std::collections::BTreeSet<_> = resolved.fixed_nodes.iter().copied().collect();
    assert!(fixed.iter().all(|&node| distance(node) <= radius + 1e-12));
    for &node in fe.faces.iter().flatten() {
        if distance(node) <= 0.5 * radius {
            assert!(fixed.contains(&node), "node {node} is free");
        }
    }
    let on = |axis: usize| {
        fixed
            .iter()
            .any(|&node| fe.nodes[node as usize][axis] == -1.0 && distance(node) > 0.1)
    };
    assert!(on(1) && on(2));
}

#[test]
fn resting_point_radius_stays_on_its_face_and_matches_the_resting_face() {
    let (geometry, fe) = cube();
    let bottom = face_at(&fe, 2, -1.0);
    let sides = Supports {
        rests_on_faces: vec![face_at(&fe, 0, -1.0), face_at(&fe, 1, -1.0)],
        ..Supports::default()
    };
    let top = face_at(&fe, 2, 1.0);
    let face = Supports {
        rests_on_faces: [sides.rests_on_faces.clone(), vec![bottom]].concat(),
        ..Supports::default()
    };
    let region = |point: [f64; 3], radius: f64| Supports {
        rest_points: vec![SurfacePoint {
            point,
            normal: DOWN,
            radius,
        }],
        ..sides.clone()
    };

    let near_border = region([0.9, 0.0, -1.0], 0.5);
    let (_, faces, ..) = resolve(
        &fe.nodes,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        &near_border,
    );
    let added = &faces[fe.faces.len()..];
    assert!(added.len() > 1);
    for &node in added.iter().flatten() {
        let [x, y, z] = fe.nodes[node as usize];
        assert_eq!(z, -1.0);
        assert!((x - 0.9).hypot(y) <= 0.5);
    }

    let whole = region([0.0, 0.0, -1.0], 3.0);
    let (_, faces, ..) = resolve(
        &fe.nodes,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        &whole,
    );
    let bottom_faces = fe.face_ids.iter().filter(|&&id| id == bottom).count();
    assert_eq!(faces.len() - fe.faces.len(), bottom_faces);
    let normal_reaction = |solution: &ContactSolution| {
        let reaction = solution.matrix.mat_vec(&solution.displacement);
        (0..fe.nodes.len())
            .filter(|&node| fe.nodes[node][2] == -1.0)
            .map(|node| reaction[3 * node + 2])
            .sum::<f64>()
    };
    let by_face = solve(&geometry, &fe, &face, top, [0.0, 0.0, -10.0]);
    let by_point = solve(&geometry, &fe, &whole, top, [0.0, 0.0, -10.0]);
    assert!((normal_reaction(&by_face) - 10.0).abs() < 1e-4);
    assert!((normal_reaction(&by_point) - normal_reaction(&by_face)).abs() < 1e-6);
    assert_same(&by_point.displacement, &by_face.displacement);
}
