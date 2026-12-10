use feather_core::geometry::Geometry;
use feather_core::mesh::imprint::imprint;
use feather_core::mesh::layer::layered_mesh;
use feather_core::mesh::{
    Constraints, Lock, Params, Point, TetMesh, Zone, boundary_triangles, mesh, quality,
};
use feather_core::stl::{Mesh, parse};

const RADIUS: f64 = 0.5;

fn cube() -> Geometry {
    Geometry::from_mesh(parse(include_bytes!("data/cube_ascii.stl")).unwrap())
}

fn params(points: Vec<Point>, zones: Vec<Zone>) -> Params {
    Params {
        h_global: 0.5,
        constraints: Constraints {
            points,
            zones,
            edges: vec![],
        },
        ..Params::default()
    }
}

fn zone(centre: Point, clip: bool) -> Zone {
    Zone {
        polylines: vec![vec![centre]],
        radius: RADIUS,
        clip,
    }
}

fn distance(a: Point, b: Point) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

/// Surface edges on the plane `axis = value`.
fn plane_edges(
    nodes: &[Point],
    triangles: &[[u32; 3]],
    axis: usize,
    value: f64,
) -> Vec<[Point; 2]> {
    let on = |n: u32| (nodes[n as usize][axis] - value).abs() < 1e-9;
    triangles
        .iter()
        .filter(|triangle| triangle.iter().all(|&n| on(n)))
        .flat_map(|t| [0, 1, 2].map(|k| [t[k], t[(k + 1) % 3]].map(|n| nodes[n as usize])))
        .collect()
}

/// Chord error of a boundary segment that spans `delaunay_theta_max`.
fn tolerance() -> f64 {
    RADIUS * (1.0 - (0.5 * Params::default().delaunay_theta_max.to_radians()).cos())
}

/// Counts the plane nodes on the circle and asserts that no plane edge crosses it.
fn circle_nodes(edges: &[[Point; 2]], centre: Point) -> usize {
    let tolerance = tolerance();
    let mut on = std::collections::BTreeSet::new();
    for [a, b] in edges {
        let (da, db) = (distance(*a, centre) - RADIUS, distance(*b, centre) - RADIUS);
        assert!(
            da.min(db) > -tolerance || da.max(db) < tolerance,
            "edge {a:?} {b:?} crosses the circle"
        );
        for (p, d) in [(a, da), (b, db)] {
            if d.abs() < tolerance {
                on.insert(p.map(f64::to_bits));
            }
        }
    }
    on.len()
}

fn surface(linear: &TetMesh) -> Vec<[u32; 3]> {
    boundary_triangles(&linear.tets)
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn picked_point_and_zone_boundary_are_meshed() {
    let geometry = cube();
    let point = [0.3, -0.37, 1.0];
    let centre = [-0.2, 0.1, -1.0];
    let linear = mesh(
        &geometry,
        &params(vec![point], vec![zone(centre, false)]),
        None,
        &mut |_, _| {},
    )
    .unwrap();

    let node = linear
        .nodes
        .iter()
        .position(|&node| distance(node, point) < 1e-12)
        .expect("the picked point is a mesh node");
    assert!(matches!(linear.locks[node], Lock::Face(_)));
    assert!(linear.locks.iter().all(|lock| match lock {
        Lock::Corner(v) => (*v as usize) < geometry.vertices.len(),
        Lock::Edge(e) => (*e as usize) < geometry.edges.len(),
        Lock::Face(f) => (*f as usize) < geometry.faces.len(),
        _ => true,
    }));
    assert!(
        linear
            .boundary_face_ids
            .iter()
            .all(|&f| (f as usize) < geometry.faces.len())
    );

    let edges = plane_edges(&linear.nodes, &surface(&linear), 2, -1.0);
    assert!(circle_nodes(&edges, centre) >= 12);

    let report = quality::report(&linear.nodes, &linear.tets);
    let free = mesh(&geometry, &params(vec![], vec![]), None, &mut |_, _| {}).unwrap();
    let free = quality::report(&free.nodes, &free.tets).min_dihedral;
    assert!(
        report.min_dihedral >= 0.9 * free,
        "{} {free}",
        report.min_dihedral
    );
    assert!((report.volume - 8.0).abs() < 1e-9);
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn clipped_zone_stays_on_its_face() {
    let geometry = cube();
    let centre = [0.8, 0.0, 1.0];
    let side_nodes = |clip| {
        let linear = mesh(
            &geometry,
            &params(vec![], vec![zone(centre, clip)]),
            None,
            &mut |_, _| {},
        )
        .unwrap();
        let triangles = surface(&linear);
        assert!(circle_nodes(&plane_edges(&linear.nodes, &triangles, 2, 1.0), centre) >= 8);
        let side: Vec<_> = plane_edges(&linear.nodes, &triangles, 0, 1.0)
            .into_iter()
            .flatten()
            .filter(|p| p[2] < 1.0 - 1e-9 && (distance(*p, centre) - RADIUS).abs() < tolerance())
            .collect();
        side.len()
    };
    assert!(side_nodes(false) > 0);
    assert_eq!(side_nodes(true), 0);
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn layered_mesh_keeps_the_point_and_the_zone() {
    let geometry = cube();
    let point = [-0.45, 0.6, 1.0];
    let centre = [0.499, 0.0, 1.0];
    let layered = layered_mesh(
        &geometry,
        &params(vec![point], vec![zone(centre, true)]),
        None,
        0.2,
        &mut |_, _| {},
    )
    .unwrap();
    assert!(
        layered
            .nodes
            .iter()
            .any(|&node| distance(node, point) < 1e-12)
    );
    let triangles: Vec<[u32; 3]> = layered.faces.iter().map(|f| [f[0], f[1], f[2]]).collect();
    let edges = plane_edges(&layered.nodes, &triangles, 2, 1.0);
    assert!(circle_nodes(&edges, centre) >= 12);
    assert!(
        layered
            .face_ids
            .iter()
            .all(|&f| (f as usize) < geometry.faces.len())
    );
    assert!(
        layered
            .warnings
            .iter()
            .all(|warning| !warning.contains("Feature separation")),
        "{:?}",
        layered.warnings
    );
}

/// I-beam with a 46 x 38 profile, 3 mm web and 4 mm flanges, 200 mm long along z.
fn beam() -> Geometry {
    let profile = [
        [-23.0, -19.0],
        [23.0, -19.0],
        [23.0, -15.0],
        [1.5, -15.0],
        [1.5, 15.0],
        [23.0, 15.0],
        [23.0, 19.0],
        [-23.0, 19.0],
        [-23.0, 15.0],
        [-1.5, 15.0],
        [-1.5, -15.0],
        [-23.0, -15.0],
    ];
    let vertices = [0.0, 200.0]
        .into_iter()
        .flat_map(|z| profile.map(|[x, y]| [x, y, z]))
        .collect();
    let mut triangles = Vec::new();
    for i in 0..12 {
        let j = (i + 1) % 12;
        triangles.extend([[i, j, j + 12], [i, j + 12, i + 12]]);
    }
    for [a, b, c] in [
        [0, 1, 2],
        [0, 2, 3],
        [0, 3, 10],
        [0, 10, 11],
        [10, 3, 4],
        [10, 4, 9],
        [7, 8, 9],
        [7, 9, 4],
        [7, 4, 5],
        [7, 5, 6],
    ] {
        triangles.extend([[a + 12, b + 12, c + 12], [a, c, b]]);
    }
    Geometry::from_mesh(Mesh {
        vertices,
        triangles,
    })
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn beam_zone_cuts_only_its_face() {
    let geometry = beam();
    let zone = Zone {
        polylines: vec![vec![[0.0, 19.0, 100.0]]],
        radius: 10.0,
        clip: false,
    };
    let constraints = Constraints {
        points: vec![],
        zones: vec![zone.clone()],
        edges: vec![],
    };
    let curve = imprint(&geometry, &constraints, |_| 5.0).unwrap().curve;
    assert!(!curve.is_empty());
    assert!(
        curve.iter().all(|(p, _)| (p[1] - 19.0).abs() < 1e-9),
        "{curve:?}"
    );
    let params = |zones| Params {
        constraints: Constraints {
            points: vec![],
            zones,
            edges: vec![],
        },
        ..Params::default()
    };
    let free = mesh(&geometry, &params(vec![]), None, &mut |_, _| {}).unwrap();
    let zoned = mesh(&geometry, &params(vec![zone]), None, &mut |_, _| {}).unwrap();
    let (free, zoned) = (free.tets.len() as f64, zoned.tets.len() as f64);
    assert!((zoned / free - 1.0).abs() < 0.1, "{free} {zoned}");
}

/// Zones on the flange top at the beam middle, on the web line and next to it, mesh with and
/// without walls.
#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn beam_middle_zones_mesh() {
    let geometry = beam();
    for point in [[0.0, 19.0, 100.0], [10.0, 19.0, 100.0]] {
        let params = Params {
            constraints: Constraints {
                points: vec![],
                zones: vec![Zone {
                    polylines: vec![vec![point]],
                    radius: 10.0,
                    clip: false,
                }],
                edges: vec![],
            },
            ..Params::default()
        };
        mesh(&geometry, &params, None, &mut |_, _| {}).unwrap();
        layered_mesh(&geometry, &params, None, 1.2, &mut |_, _| {}).unwrap();
    }
}
