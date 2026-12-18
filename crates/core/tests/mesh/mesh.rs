use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

#[cfg(feature = "threads")]
use crate::common;

#[cfg(feature = "threads")]
use common::layered_mesh;
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl::parse;
use feather_core::mesh::quality::{self, report};
use feather_core::mesh::size::SizeField;
use feather_core::mesh::{
    Constraints, Lock, Params, Point, TetMesh, Zone, boundary_triangles, mesh, volume,
};

const CUBE: &[u8] = include_bytes!("../data/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("../data/cylinder.stl");
const BRACKET: &[u8] = include_bytes!("../../../../assets/bracket.stl");
const THIN_PLATE: &[u8] = include_bytes!("../../../../assets/thin_plate.stl");
const WEDGE: &[u8] = include_bytes!("../data/wedge.stl");
const BISTABLE: &[u8] = include_bytes!("../data/bistable.stl");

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
    assert!(
        r.min_dihedral >= params.theta_reject,
        "{name}: minimum dihedral {} is below {}",
        r.min_dihedral,
        params.theta_reject
    );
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
            Lock::Inner => unreachable!("internal locks must not reach mesh output"),
            Lock::Corner(id) => assert!((id as usize) < g.vertices.len()),
            Lock::Edge(id) => assert!((id as usize) < g.edges.len()),
            Lock::Face(id) => assert!((id as usize) < g.faces.len()),
        }
    }
    for t in &m.tets {
        assert!(volume(t.map(|i| m.nodes[i as usize])) > 0.0, "{t:?}");
    }
    check_delaunay_features(name, &g, &m, &boundary);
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
                Lock::Free | Lock::Inner => {}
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
            follow_curvature: true,
            ..Params::default()
        },
    )
}

fn mesh_fingerprint(mesh: &TetMesh) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    let mut write = |value: u64| {
        for byte in value.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    };
    write(mesh.nodes.len() as u64);
    for point in &mesh.nodes {
        for coordinate in point.map(f64::to_bits) {
            write(coordinate);
        }
    }
    write(mesh.tets.len() as u64);
    for tet in &mesh.tets {
        for node in tet {
            write(u64::from(*node));
        }
    }
    write(mesh.locks.len() as u64);
    for lock in &mesh.locks {
        let (tag, id) = match *lock {
            Lock::Free | Lock::Inner => (0, None),
            Lock::Corner(id) => (1, Some(id)),
            Lock::Edge(id) => (2, Some(id)),
            Lock::Face(id) => (3, Some(id)),
        };
        write(tag);
        if let Some(id) = id {
            write(u64::from(id));
        }
    }
    write(mesh.boundary_face_ids.len() as u64);
    for &id in &mesh.boundary_face_ids {
        write(u64::from(id));
    }
    hash
}

fn assert_mesh_fingerprint(name: &str, mesh: &TetMesh, expected: u64) {
    assert_eq!(
        mesh_fingerprint(mesh),
        expected,
        "{name}: mesh fingerprint changed"
    );
}

#[test]
fn delaunay_cube() {
    let (g, m) = run_delaunay("delaunay cube", CUBE);
    check_cube_geometry(&g, &m);
    assert!(chains(&g, &m).iter().all(|&n| n >= 2));
    assert_mesh_fingerprint("delaunay cube", &m, 0xb0813ff3c47d9cb2);
}

#[test]
fn delaunay_coarse_cube() {
    let (g, m) = run_delaunay_with_params(
        "delaunay coarse cube",
        CUBE,
        Params {
            h_global: 4.0,
            ..Params::default()
        },
    );
    check_cube_geometry(&g, &m);
    assert!(chains(&g, &m).iter().all(|&n| n >= 2));
    assert_mesh_fingerprint("delaunay coarse cube", &m, 0xae41e98ebfdf3877);
}

#[test]
fn delaunay_best_effort_feature_warning() {
    let g = Geometry::from_mesh(parse(CUBE).unwrap());
    let m = mesh(
        &g,
        &Params {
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
    assert_mesh_fingerprint("delaunay cylinder", &m, 0x818f91c340b0d411);
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn delaunay_bracket() {
    let (g, m) = run_delaunay("delaunay bracket", BRACKET);
    assert_mesh_fingerprint("delaunay bracket", &m, 0xa7a201a283d8d411);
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
    assert_mesh_fingerprint("delaunay thin plate", &m, 0x83a9a4709e98b17e);
    assert!(chains(&g, &m).iter().all(|&n| n >= 2));
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn delaunay_wedge() {
    let (g, m) = run_delaunay("delaunay wedge", WEDGE);
    assert_mesh_fingerprint("delaunay wedge", &m, 0xee86bbe2ce100501);
    assert!(chains(&g, &m).iter().all(|&n| n >= 2));
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
}

#[test]
fn delaunay_deterministic() {
    let params = Params::default();
    let (_, a, _) = run("delaunay cube", CUBE, &params);
    let (_, b, _) = run("delaunay cube", CUBE, &params);
    assert_eq!(a.nodes, b.nodes);
    assert_eq!(a.tets, b.tets);
    assert_eq!(a.locks, b.locks);
    assert_eq!(a.boundary_face_ids, b.boundary_face_ids);
}

#[cfg(feature = "threads")]
#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn release_bracket_meshes_have_identical_bits_with_one_two_four_and_eight_threads() {
    let geometry = Geometry::from_mesh(parse(BRACKET).unwrap());
    let params = Params::default();
    let vertices = &geometry.mesh.vertices;
    let diagonal = (0..3)
        .map(|k| {
            let (lo, hi) = vertices
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p[k]), hi.max(p[k]))
                });
            (hi - lo).powi(2)
        })
        .sum::<f64>()
        .sqrt();
    let fine = Params {
        h_global: diagonal / 30.0,
        ..Params::default()
    };
    let make_mesh = |threads| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(|| {
                (
                    mesh(&geometry, &params, None, &mut |_, _| {}).unwrap(),
                    layered_mesh(&geometry, &params, None, 1.2, &mut |_, _| {}).unwrap(),
                    mesh(&geometry, &fine, None, &mut |_, _| {}).unwrap(),
                )
            })
    };
    let meshes = [1, 2, 4, 8].map(make_mesh);
    let (one, one_layered, one_fine) = &meshes[0];
    let node_bits = |nodes: &[Point]| {
        nodes
            .iter()
            .map(|point| point.map(f64::to_bits))
            .collect::<Vec<_>>()
    };
    for (other, layered, fine) in &meshes[1..] {
        assert_eq!(node_bits(&one_fine.nodes), node_bits(&fine.nodes));
        assert_eq!(one_fine.tets, fine.tets);
        assert_eq!(node_bits(&one.nodes), node_bits(&other.nodes));
        assert_eq!(one.tets, other.tets);
        assert_eq!(one.locks, other.locks);
        assert_eq!(one.boundary_face_ids, other.boundary_face_ids);
        assert_eq!(node_bits(&one_layered.nodes), node_bits(&layered.nodes));
        assert_eq!(one_layered.tets, layered.tets);
        assert_eq!(one_layered.prisms, layered.prisms);
        assert_eq!(one_layered.pyramids, layered.pyramids);
        assert_eq!(one_layered.raw_tets, layered.raw_tets);
        assert_eq!(one_layered.faces, layered.faces);
        assert_eq!(one_layered.locks, layered.locks);
        assert_eq!(
            one_layered.wall_volume.to_bits(),
            layered.wall_volume.to_bits()
        );
        assert_eq!(
            one_layered.core_volume.to_bits(),
            layered.core_volume.to_bits()
        );
    }
}

#[test]
#[ignore = "run with --release"]
fn release_mesh_stage_benchmark() {
    fn measure(name: &str, bytes: &[u8], h_divisor: Option<f64>, threads: &str) {
        let total_start = Instant::now();
        let mut stages = Vec::new();
        let stage_start = Instant::now();
        let geometry = Geometry::from_mesh(parse(bytes).unwrap());
        feather_core::mesh::surface::features::check(&geometry).unwrap();
        let stl = &geometry.mesh;
        let bvh = Bvh::new(stl);
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for point in &stl.vertices {
            for k in 0..3 {
                lo[k] = lo[k].min(point[k]);
                hi[k] = hi[k].max(point[k]);
            }
        }
        let ext = [0, 1, 2].map(|k| hi[k] - lo[k]);
        let diagonal = ext.iter().map(|x| x * x).sum::<f64>().sqrt();
        let mut params = Params::default();
        if let Some(divisor) = h_divisor {
            params.h_global = diagonal / divisor;
        }
        let h_global = if params.h_global > 0.0 {
            params.h_global
        } else {
            diagonal / 4.0
        };
        let size = SizeField::new(
            &geometry,
            &bvh,
            h_global,
            params.k_curv,
            true,
            0.0,
            params.g,
            None,
        );
        stages.push(("size_field_global_bvh_setup", stage_start.elapsed(), 0));

        let stage_start = Instant::now();
        let (feature_nodes, feature_segments) =
            feather_core::mesh::surface::features::delaunay_feature_nodes(
                &geometry,
                |point| size.at(point),
                params.delaunay_theta_max.to_radians(),
                &[],
            );
        stages.push(("feature_nodes", stage_start.elapsed(), 0));

        let stage_start = Instant::now();
        let surface = feather_core::mesh::surface::remesh(
            &geometry,
            &bvh,
            |point| size.at(point),
            &feature_nodes,
            &feature_segments,
            params.remesh_rounds,
        )
        .unwrap();
        stages.push(("surface", stage_start.elapsed(), 0));

        let max_steiner = params
            .max_steiner_factor
            .saturating_mul(surface.nodes.len());
        let stage_start = Instant::now();
        let mut insertion_elapsed = Duration::ZERO;
        let mut insertion_tets = 0;
        let recovered = feather_core::mesh::delaunay::recover::recover_with_insertion_hook(
            surface,
            &geometry,
            &bvh,
            max_steiner,
            |tets| {
                insertion_elapsed = stage_start.elapsed();
                insertion_tets = tets;
            },
        );
        let recovery_elapsed = stage_start.elapsed() - insertion_elapsed;
        stages.push(("delaunay_insertion", insertion_elapsed, insertion_tets));
        stages.push(("recovery_interior", recovery_elapsed, recovered.tets.len()));

        let stage_start = Instant::now();
        let mut refined = feather_core::mesh::delaunay::refine::refine(
            recovered,
            |point| size.at(point),
            &geometry,
            &bvh,
            params.b,
            params.max_refine_points,
        );
        stages.push(("refinement", stage_start.elapsed(), refined.tets.len()));

        let retry_refined = refined.clone();
        let measure_quality =
            |refined: &mut feather_core::mesh::delaunay::refine::Refined,
             params: &Params,
             stages: &mut Vec<(&'static str, Duration, usize)>| {
                let stage_start = Instant::now();
                let mut smoothing_start = None;
                let mut smoothing_elapsed = Duration::ZERO;
                quality::improve_with_smoothing_hook(
                    &mut refined.nodes,
                    &mut refined.locks,
                    &mut refined.tets,
                    &refined.boundary,
                    &geometry,
                    &bvh,
                    params,
                    |active| {
                        if active {
                            smoothing_start = Some(Instant::now());
                        } else {
                            smoothing_elapsed += smoothing_start.take().unwrap().elapsed();
                        }
                    },
                );
                let quality_elapsed = stage_start.elapsed() - smoothing_elapsed;
                stages.push(("quality", quality_elapsed, refined.tets.len()));
                stages.push(("smoothing", smoothing_elapsed, refined.tets.len()));
            };
        let count_bad = |mesh: &feather_core::mesh::delaunay::refine::Refined| {
            feather_core::util::par::map_reduce(
                mesh.tets.len(),
                4096,
                |range| {
                    mesh.tets[range]
                        .iter()
                        .filter(|&&tet| {
                            let points = tet.map(|node| mesh.nodes[node as usize]);
                            let angles = quality::dihedral_angles(points);
                            let min = angles.iter().copied().fold(f64::INFINITY, f64::min);
                            let max = angles.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                            volume(points) <= 0.0
                                || !min.is_finite()
                                || !max.is_finite()
                                || min <= params.theta_reject
                                || max >= 180.0 - params.theta_reject
                        })
                        .count()
                },
                |a, b| a + b,
            )
            .unwrap_or(0)
        };
        measure_quality(&mut refined, &params, &mut stages);

        let stage_start = Instant::now();
        let mut separation = feather_core::mesh::delaunay::refine::separate_features(
            &mut refined,
            &geometry,
            None,
            params.max_refine_points,
        );
        stages.push((
            "feature_separation",
            stage_start.elapsed(),
            refined.tets.len(),
        ));
        let mut bad_dihedral = count_bad(&refined);
        if bad_dihedral > 0 {
            refined = retry_refined;
            let retry_params = Params {
                quality_rounds: 20,
                theta_quality: 20.0,
                ..params.clone()
            };
            measure_quality(&mut refined, &retry_params, &mut stages);
            let stage_start = Instant::now();
            separation = feather_core::mesh::delaunay::refine::separate_features(
                &mut refined,
                &geometry,
                None,
                params.max_refine_points,
            );
            stages.push((
                "feature_separation",
                stage_start.elapsed(),
                refined.tets.len(),
            ));
            measure_quality(&mut refined, &retry_params, &mut stages);
            bad_dihedral = count_bad(&refined);
        }

        let stage_start = Instant::now();
        assert!(!refined.tets.is_empty());
        let mut face_ids = BTreeMap::new();
        for (&triangle, &id) in refined.boundary.iter().zip(&refined.face_ids) {
            let mut key = triangle;
            key.sort_unstable();
            face_ids.insert(key, id);
        }
        let boundary = boundary_triangles(&refined.tets);
        assert_eq!(boundary.len(), face_ids.len());
        let boundary_face_ids = boundary
            .into_iter()
            .map(|triangle| {
                let mut key = triangle;
                key.sort_unstable();
                face_ids[&key]
            })
            .collect::<Vec<_>>();
        let mut warnings = std::mem::take(&mut refined.warnings);
        if bad_dihedral > 0 {
            warnings.push(format!(
                "{bad_dihedral} tetrahedra remain outside the dihedral-angle target of {:.1} degrees.",
                params.theta_reject
            ));
        }
        let mut conflict_counts = BTreeMap::new();
        if bad_dihedral > 0 {
            conflict_counts.insert("dihedral angles".to_owned(), bad_dihedral);
        }
        let bad_features = separation.invalid_tets + separation.invalid_boundary_triangles;
        if bad_features > 0 {
            conflict_counts.insert("non-adjacent feature contacts".to_owned(), bad_features);
        }
        if separation.missing_open_edges > 0 {
            conflict_counts.insert(
                "open feature interiors".to_owned(),
                separation.missing_open_edges,
            );
        }
        let v_stl: f64 = stl
            .triangles
            .iter()
            .map(|triangle| {
                let [a, b, c] = triangle.map(|i| stl.vertices[i as usize]);
                volume([[0.0; 3], a, b, c]) / 6.0
            })
            .sum();
        let v_mesh = report(&refined.nodes, &refined.tets).volume;
        let error = (v_mesh - v_stl).abs() / v_stl.abs().max(f64::MIN_POSITIVE);
        if error > 0.01 {
            warnings.push(format!(
                "The mesh volume is different from the part volume by {:.1} %.",
                100.0 * error
            ));
        }
        let tet4 = TetMesh {
            nodes: refined.nodes,
            locks: refined.locks,
            tets: refined.tets,
            boundary_face_ids,
            warnings,
            passes: 1,
            conflict_counts,
        };
        stages.push(("tags_checks", stage_start.elapsed(), tet4.tets.len()));

        let stage_start = Instant::now();
        let tet10 = feather_core::mesh::tet10::tet10(&tet4, &geometry, &bvh);
        stages.push(("tet10", stage_start.elapsed(), tet10.tets.len()));
        let total_elapsed = total_start.elapsed();

        println!(
            "mesh_case case={name} threads={threads} diagonal={diagonal:.9} h_global={h_global:.9} h_divisor={}",
            h_divisor.map_or_else(|| "default_diag_4".to_owned(), |value| value.to_string())
        );
        for (stage, elapsed, tets) in stages {
            println!(
                "mesh_stage case={name} threads={threads} stage={stage} ms={:.3} tets={tets}",
                elapsed.as_secs_f64() * 1000.0
            );
        }
        println!(
            "mesh_total case={name} threads={threads} ms={:.3} tets={} tet4_nodes={} tet10_nodes={}",
            total_elapsed.as_secs_f64() * 1000.0,
            tet4.tets.len(),
            tet4.nodes.len(),
            tet10.nodes.len()
        );
    }

    fn run_pool(threads: &str) {
        measure("bracket", BRACKET, None, threads);
        measure("large_cube", CUBE, Some(67.0), threads);
    }

    #[cfg(feature = "threads")]
    for count in [1, 2, 4, 8] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(count)
            .build()
            .unwrap();
        pool.install(|| run_pool(&count.to_string()));
    }
    #[cfg(not(feature = "threads"))]
    run_pool("serial");
}

#[test]
fn volume_sign_of_flat_sliver_is_exact() {
    let sliver = [
        [3.750000000000001, 2.0, 0.2],
        [3.750000000000001, 3.8, 2.0],
        [3.749999999999999, 0.2, 1.9999999999999998],
        [3.749999999999999, 1.9999999999999998, 3.8],
    ];
    let [a, b, c, d] = sliver;
    assert!(volume(sliver) > 0.0 && volume([b, a, c, d]) < 0.0);
}

/// Thin flexures next to faceted arcs, with the tangent edges of a whole-face target or with an
/// edge zone.
#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn bistable_recovers_boundary_with_constraints() {
    let g = Geometry::from_mesh(parse(BISTABLE).unwrap());
    let edge = g.edges[20]
        .points
        .iter()
        .map(|&p| g.mesh.vertices[p as usize])
        .collect();
    for constraints in [
        Constraints {
            edges: vec![24, 108],
            ..Constraints::default()
        },
        Constraints {
            zones: vec![Zone {
                polylines: vec![edge],
                radius: 2.0,
                clip: false,
            }],
            ..Constraints::default()
        },
    ] {
        let params = Params {
            constraints,
            ..Params::default()
        };
        let m = mesh(&g, &params, None, &mut |_, _| {}).unwrap();
        assert_eq!(m.boundary_face_ids.len(), boundary_triangles(&m.tets).len());
    }
}
