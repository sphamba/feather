use std::collections::{BTreeSet, HashMap, HashSet};

use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::mesh::quality::report;
use feather_core::mesh::stuff::volume;
use feather_core::mesh::{Lock, Mesher, Params, Point, TetMesh, boundary_triangles, mesh};
use feather_core::stl::parse;

const CUBE: &[u8] = include_bytes!("../../../assets/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("../../../assets/cylinder.stl");
const BRACKET: &[u8] = include_bytes!("../../../assets/bracket.stl");
const THIN_PLATE: &[u8] = include_bytes!("../../../assets/thin_plate.stl");
const WEDGE: &[u8] = include_bytes!("../../../assets/wedge.stl");

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn run(name: &str, bytes: &[u8], params: &Params) -> (Geometry, TetMesh, f64) {
    let g = Geometry::from_mesh(parse(bytes).unwrap());
    let t0 = std::time::Instant::now();
    let m = mesh(&g, params, None, &mut |s, p| {
        eprintln!("{name} {p} {s} {:?}", t0.elapsed())
    })
    .unwrap();
    let v_stl: f64 = g
        .mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| g.mesh.vertices[i as usize]);
            volume([[0.0; 3], a, b, c]) / 6.0
        })
        .sum();
    let r = report(&m.nodes, &m.tets);
    let error = (r.volume - v_stl).abs() / v_stl;
    eprintln!(
        "{name}: {} passes, {} nodes, {} tets, dihedral {:.2}..{:.2}, volume error {:.4} %, conflicts {:?}, warnings {:?}, {:?}",
        m.passes,
        m.nodes.len(),
        m.tets.len(),
        r.min_dihedral,
        r.max_dihedral,
        100.0 * error,
        m.conflict_counts,
        m.warnings,
        t0.elapsed()
    );
    if params.graded_surface {
        assert!(r.min_dihedral > 0.0, "{name}: degenerate dihedral angle");
    } else {
        assert!(
            r.min_dihedral >= params.theta_reject,
            "{name}: minimum dihedral {} is below {}",
            r.min_dihedral,
            params.theta_reject
        );
    }
    assert!(r.max_dihedral <= 180.0, "{name}: invalid dihedral range");
    let boundary = boundary_triangles(&m.tets);
    assert_eq!(m.boundary_face_ids.len(), boundary.len());
    assert!(
        m.boundary_face_ids
            .iter()
            .all(|&id| (id as usize) < g.faces.len())
    );
    let bvh = Bvh::new(&g.mesh);
    for (face, &id) in boundary.iter().zip(&m.boundary_face_ids) {
        let center =
            [0, 1, 2].map(|k| face.iter().map(|&i| m.nodes[i as usize][k]).sum::<f64>() / 3.0);
        let closest = bvh.closest(&g.mesh, center);
        assert_eq!(id, g.triangle_face[closest.2 as usize]);
    }
    let boundary_nodes: HashSet<u32> = boundary.iter().flatten().copied().collect();
    for (i, lock) in m.locks.iter().enumerate() {
        match *lock {
            Lock::Free => assert!(!boundary_nodes.contains(&(i as u32))),
            Lock::Corner(id) => assert!((id as usize) < g.vertices.len()),
            Lock::Edge(id) => assert!((id as usize) < g.edges.len()),
            Lock::Face(id) => assert!((id as usize) < g.faces.len()),
        }
    }
    for t in &m.tets {
        assert!(volume(t.map(|i| m.nodes[i as usize])) > 0.0, "{t:?}");
    }
    if params.mesher == Mesher::Delaunay {
        check_delaunay_features(name, &g, &m, &boundary);
    }
    (g, m, error)
}

fn edges(m: &TetMesh) -> HashSet<(u32, u32)> {
    m.tets
        .iter()
        .flat_map(|t| {
            [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
                .map(|(i, j)| (t[i].min(t[j]), t[i].max(t[j])))
        })
        .collect()
}

fn arc_length(poly: &[Point], p: Point) -> f64 {
    let mut s = 0.0;
    let mut best = (f64::INFINITY, 0.0);
    for w in poly.windows(2) {
        let d: Point = [0, 1, 2].map(|k| w[1][k] - w[0][k]);
        let l = dot(d, d).sqrt();
        if l == 0.0 {
            continue;
        }
        let t = ((0..3).map(|k| (p[k] - w[0][k]) * d[k]).sum::<f64>() / (l * l)).clamp(0.0, 1.0);
        let q: Point = [0, 1, 2].map(|k| w[0][k] + t * d[k]);
        let e = (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>();
        if e < best.0 {
            best = (e, s + t * l);
        }
        s += l;
    }
    best.1
}

fn check_delaunay_features(name: &str, g: &Geometry, m: &TetMesh, boundary: &[[u32; 3]]) {
    let corner_of_vertex: HashMap<u32, u32> = g
        .vertices
        .iter()
        .enumerate()
        .map(|(id, vertex)| (vertex.point, id as u32))
        .collect();
    let mut corner_edges = vec![BTreeSet::new(); g.vertices.len()];
    let mut corner_faces = vec![BTreeSet::new(); g.vertices.len()];
    let edge_ends: Vec<[u32; 2]> = g
        .edges
        .iter()
        .map(|edge| [edge.points[0], *edge.points.last().unwrap()])
        .collect();
    for (id, ends) in edge_ends.iter().enumerate() {
        for end in ends {
            if let Some(&corner) = corner_of_vertex.get(end) {
                corner_edges[corner as usize].insert(id as u32);
            }
        }
    }
    let face_vertices: Vec<HashSet<u32>> = g
        .faces
        .iter()
        .map(|face| {
            face.triangles
                .iter()
                .flat_map(|&triangle| g.mesh.triangles[triangle as usize])
                .collect()
        })
        .collect();
    for (id, vertices) in face_vertices.iter().enumerate() {
        for &vertex in vertices {
            if let Some(&corner) = corner_of_vertex.get(&vertex) {
                corner_faces[corner as usize].insert(id as u32);
            }
        }
    }

    let touched = |nodes: &[u32]| {
        let mut feature_edges = BTreeSet::new();
        let mut feature_faces = BTreeSet::new();
        for &node in nodes {
            match m.locks[node as usize] {
                Lock::Free => {}
                Lock::Corner(corner) => {
                    feature_edges.extend(corner_edges[corner as usize].iter().copied());
                    feature_faces.extend(corner_faces[corner as usize].iter().copied());
                }
                Lock::Edge(edge) => {
                    feature_edges.insert(edge);
                    feature_faces.extend(g.edges[edge as usize].faces.iter().copied());
                }
                Lock::Face(face) => {
                    feature_faces.insert(face);
                }
            }
        }
        (feature_edges, feature_faces)
    };
    let check_contacts =
        |element: &str, feature_edges: &BTreeSet<u32>, feature_faces: &BTreeSet<u32>| {
            for &a in feature_edges {
                for &b in feature_edges.iter().filter(|&&b| b > a) {
                    assert!(
                        edge_ends[a as usize]
                            .iter()
                            .any(|end| edge_ends[b as usize].contains(end)),
                        "{name}: {element} touches disjoint Geometry edges {a} and {b}"
                    );
                }
            }
            for &a in feature_faces {
                for &b in feature_faces.iter().filter(|&&b| b > a) {
                    assert!(
                        !face_vertices[a as usize].is_disjoint(&face_vertices[b as usize]),
                        "{name}: {element} touches disjoint Geometry faces {a} and {b}"
                    );
                }
            }
        };

    let boundary_owners: HashMap<[u32; 3], u32> = boundary
        .iter()
        .zip(&m.boundary_face_ids)
        .map(|(triangle, &owner)| {
            let mut key = *triangle;
            key.sort_unstable();
            (key, owner)
        })
        .collect();
    for (id, tet) in m.tets.iter().enumerate() {
        let (feature_edges, mut feature_faces) = touched(tet);
        for mut triangle in [
            [tet[0], tet[1], tet[2]],
            [tet[0], tet[1], tet[3]],
            [tet[0], tet[2], tet[3]],
            [tet[1], tet[2], tet[3]],
        ] {
            triangle.sort_unstable();
            if let Some(&owner) = boundary_owners.get(&triangle) {
                feature_faces.insert(owner);
            }
        }
        check_contacts(&format!("tet {id} {tet:?}"), &feature_edges, &feature_faces);
    }
    for (id, triangle) in boundary.iter().enumerate() {
        let (feature_edges, mut feature_faces) = touched(triangle);
        feature_faces.insert(m.boundary_face_ids[id]);
        check_contacts(
            &format!("boundary triangle {id} {triangle:?}"),
            &feature_edges,
            &feature_faces,
        );
    }

    let used: HashSet<u32> = m.tets.iter().flatten().copied().collect();
    for (id, edge) in g.edges.iter().enumerate() {
        if edge.points[0] == *edge.points.last().unwrap() {
            continue;
        }
        let poly: Vec<Point> = edge
            .points
            .iter()
            .map(|&i| g.mesh.vertices[i as usize])
            .collect();
        let total: f64 = poly
            .windows(2)
            .map(|w| {
                let d = [0, 1, 2].map(|k| w[1][k] - w[0][k]);
                dot(d, d).sqrt()
            })
            .sum();
        assert!(
            used.iter().any(|&node| {
                if m.locks[node as usize] != Lock::Edge(id as u32) {
                    return false;
                }
                let s = arc_length(&poly, m.nodes[node as usize]);
                s > 0.0 && s < total
            }),
            "{name}: open Geometry edge {id} has no interior Lock::Edge output node"
        );
    }
}

/// Checks that the locked nodes of each feature edge, ordered along the polyline, are joined by mesh edges.
/// Returns the number of locked nodes on each edge.
fn chains(g: &Geometry, m: &TetMesh) -> Vec<usize> {
    let e = edges(m);
    let corner_of = |i: usize| match m.locks[i] {
        Lock::Corner(c) => Some(g.vertices[c as usize].point),
        _ => None,
    };
    g.edges
        .iter()
        .enumerate()
        .map(|(id, edge)| {
            let poly: Vec<Point> = edge
                .points
                .iter()
                .map(|&i| g.mesh.vertices[i as usize])
                .collect();
            let mut on: Vec<(f64, u32)> = (0..m.nodes.len())
                .filter(|&i| {
                    m.locks[i] == Lock::Edge(id as u32)
                        || corner_of(i).is_some_and(|c| {
                            c == edge.points[0] || c == *edge.points.last().unwrap()
                        })
                })
                .map(|i| (arc_length(&poly, m.nodes[i]), i as u32))
                .collect();
            on.sort_by(|a, b| a.0.total_cmp(&b.0));
            let closed = edge.points[0] == *edge.points.last().unwrap();
            let mut ids: Vec<u32> = on.iter().map(|x| x.1).collect();
            if closed {
                ids.push(ids[0]);
            }
            for w in ids.windows(2) {
                assert!(
                    e.contains(&(w[0].min(w[1]), w[0].max(w[1]))),
                    "edge {id}: {:?} {:?}",
                    m.nodes[w[0] as usize],
                    m.nodes[w[1] as usize]
                );
            }
            on.len()
        })
        .collect()
}

fn check_cube_geometry(g: &Geometry, m: &TetMesh) {
    let corners: Vec<Point> = m
        .nodes
        .iter()
        .zip(&m.locks)
        .filter(|(_, l)| matches!(l, Lock::Corner(_)))
        .map(|(p, _)| *p)
        .collect();
    assert_eq!(corners.len(), 8);
    assert!(corners.iter().all(|p| p.iter().all(|c| c.abs() == 1.0)));
    assert_eq!(g.edges.len(), 12);
    for (face, &id) in boundary_triangles(&m.tets).iter().zip(&m.boundary_face_ids) {
        let stl = &g.mesh;
        for &node in face {
            let p = m.nodes[node as usize];
            assert!(
                g.faces[id as usize].triangles.iter().any(|&t| {
                    let [a, b, c] = stl.triangles[t as usize].map(|i| stl.vertices[i as usize]);
                    let (u, v) = (
                        [0, 1, 2].map(|k| b[k] - a[k]),
                        [0, 1, 2].map(|k| c[k] - a[k]),
                    );
                    let w = [0, 1, 2].map(|k| p[k] - a[k]);
                    let n = cross(u, v);
                    let (uu, vv, uv) = (dot(u, u), dot(v, v), dot(u, v));
                    let d = uu * vv - uv * uv;
                    let x = (dot(w, u) * vv - dot(w, v) * uv) / d;
                    let y = (dot(w, v) * uu - dot(w, u) * uv) / d;
                    dot(w, n).abs() < 1e-8 && x >= -1e-8 && y >= -1e-8 && x + y <= 1.0 + 1e-8
                }),
                "boundary node {node} is not on STL face {id}"
            );
        }
    }
}

#[test]
fn cube() {
    for graded in [false, true] {
        let name = if graded {
            "cube graded"
        } else {
            "cube uniform"
        };
        let params = Params {
            graded_surface: graded,
            mesher: Mesher::Octree,
            ..Params::default()
        };
        let (g, m, error) = run(name, CUBE, &params);
        check_cube_geometry(&g, &m);
        assert!(chains(&g, &m).iter().all(|&n| n >= 2));
        assert!(error < 0.001);
        assert!(m.warnings.is_empty(), "{:?}", m.warnings);
    }
}

#[test]
fn cylinder() {
    for graded in [false, true] {
        let params = Params {
            graded_surface: graded,
            mesher: Mesher::Octree,
            ..Params::default()
        };
        let name = if graded {
            "cylinder graded"
        } else {
            "cylinder uniform"
        };
        let (g, m, error) = run(name, CYLINDER, &params);
        let n = chains(&g, &m);
        eprintln!("cylinder graded={graded}: locked nodes per edge {n:?}");
        assert!(n.iter().all(|&n| n >= 8));
        assert!(error < 0.01);
    }
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn bracket() {
    for graded in [false, true] {
        let params = Params {
            graded_surface: graded,
            mesher: Mesher::Octree,
            ..Params::default()
        };
        let name = if graded {
            "bracket graded"
        } else {
            "bracket uniform"
        };
        let (_, m, error) = run(name, BRACKET, &params);
        assert!(error < 0.02);
        assert!(report(&m.nodes, &m.tets).min_dihedral > 0.0);
    }
}

#[test]
fn deterministic() {
    for graded in [false, true] {
        let params = Params {
            graded_surface: graded,
            mesher: Mesher::Octree,
            ..Params::default()
        };
        let (_, a, _) = run("cube", CUBE, &params);
        let (_, b, _) = run("cube", CUBE, &params);
        assert_eq!(a.nodes, b.nodes);
        assert_eq!(a.tets, b.tets);
        assert_eq!(a.locks, b.locks);
        assert_eq!(a.boundary_face_ids, b.boundary_face_ids);
    }
}

fn run_delaunay_with_params(name: &str, bytes: &[u8], params: Params) -> (Geometry, TetMesh) {
    let (g, m, error) = run(name, bytes, &params);
    assert!(
        report(&m.nodes, &m.tets).min_dihedral > params.theta_reject,
        "{name}: minimum dihedral {} is not above {}",
        report(&m.nodes, &m.tets).min_dihedral,
        params.theta_reject
    );
    assert!(error < 0.01, "{name}: volume error {error}");
    (g, m)
}

fn run_delaunay(name: &str, bytes: &[u8]) -> (Geometry, TetMesh) {
    run_delaunay_with_params(
        name,
        bytes,
        Params {
            mesher: Mesher::Delaunay,
            ..Params::default()
        },
    )
}

#[test]
fn delaunay_cube() {
    let (g, m) = run_delaunay("delaunay cube", CUBE);
    check_cube_geometry(&g, &m);
    assert!(chains(&g, &m).iter().all(|&n| n >= 2));
}

#[test]
fn delaunay_coarse_cube() {
    let (g, m) = run_delaunay_with_params(
        "delaunay coarse cube",
        CUBE,
        Params {
            mesher: Mesher::Delaunay,
            h_global: 4.0,
            ..Params::default()
        },
    );
    check_cube_geometry(&g, &m);
    assert!(chains(&g, &m).iter().all(|&n| n >= 2));
}

#[test]
fn delaunay_best_effort_feature_warning() {
    let g = Geometry::from_mesh(parse(CUBE).unwrap());
    let m = mesh(
        &g,
        &Params {
            mesher: Mesher::Delaunay,
            h_global: 4.0,
            max_refine_points: 0,
            ..Params::default()
        },
        None,
        &mut |_, _| {},
    )
    .expect("best-effort Delaunay meshing must return output");
    assert!(
        m.warnings.iter().any(|warning| {
            warning.contains("Feature separation stopped")
                && warning.contains("insertion budget 0 was reached")
        }),
        "{:?}",
        m.warnings
    );
    assert!(
        m.conflict_counts
            .get("non-adjacent feature contacts")
            .is_some_and(|&count| count > 0),
        "{:?}",
        m.conflict_counts
    );
    assert!(
        m.tets
            .iter()
            .all(|tet| volume(tet.map(|i| m.nodes[i as usize])) > 0.0)
    );
}

#[test]
fn delaunay_cylinder() {
    let (g, m) = run_delaunay("delaunay cylinder", CYLINDER);
    let n = chains(&g, &m);
    eprintln!("delaunay cylinder: locked nodes per circle {n:?}");
    assert!(n.iter().all(|&n| n >= 8));
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn delaunay_bracket() {
    let (g, m) = run_delaunay("delaunay bracket", BRACKET);
    assert!(chains(&g, &m).iter().all(|&n| n >= 2));
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
    let bvh = Bvh::new(&g.mesh);
    for tet in &m.tets {
        let points = tet.map(|node| m.nodes[node as usize]);
        let center = [0, 1, 2].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / 4.0);
        if bvh.winding_number(&g.mesh, center) < 0.5 {
            let longest = (0..4)
                .flat_map(|i| (i + 1..4).map(move |j| (i, j)))
                .map(|(i, j)| {
                    let d = [0, 1, 2].map(|k| points[i][k] - points[j][k]);
                    dot(d, d)
                })
                .fold(0.0_f64, f64::max)
                .sqrt();
            let distance = bvh.closest(&g.mesh, center).0;
            assert!(distance <= 0.25 * longest, "outside tetrahedron {tet:?}");
        }
    }
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn delaunay_thin_plate() {
    let (g, m) = run_delaunay("delaunay thin plate", THIN_PLATE);
    assert!(chains(&g, &m).iter().all(|&n| n >= 2));
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn delaunay_wedge() {
    let (g, m) = run_delaunay("delaunay wedge", WEDGE);
    assert!(chains(&g, &m).iter().all(|&n| n >= 2));
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
}

#[test]
fn delaunay_deterministic() {
    let params = Params {
        mesher: Mesher::Delaunay,
        ..Params::default()
    };
    let (_, a, _) = run("delaunay cube", CUBE, &params);
    let (_, b, _) = run("delaunay cube", CUBE, &params);
    assert_eq!(a.nodes, b.nodes);
    assert_eq!(a.tets, b.tets);
    assert_eq!(a.locks, b.locks);
    assert_eq!(a.boundary_face_ids, b.boundary_face_ids);
}
