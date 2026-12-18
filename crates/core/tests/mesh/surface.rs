use std::collections::{BTreeMap, HashSet, VecDeque};
use std::time::Instant;

use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl::parse;
use feather_core::mesh::size::SizeField;
use feather_core::mesh::surface::features::{FeatureNode, FeatureSegment, delaunay_feature_nodes};
use feather_core::mesh::surface::{SurfaceMesh, remesh};
use feather_core::mesh::{Lock, Params, Point};

const CUBE: &[u8] = include_bytes!("../data/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("../data/cylinder.stl");
const BRACKET: &[u8] = include_bytes!("../../../../assets/bracket.stl");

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

fn dist(a: Point, b: Point) -> f64 {
    dot(
        [0, 1, 2].map(|k| a[k] - b[k]),
        [0, 1, 2].map(|k| a[k] - b[k]),
    )
    .sqrt()
}

fn on_polyline(p: Point, polyline: &[Point], tolerance: f64) -> bool {
    polyline.windows(2).any(|w| {
        let d = [0, 1, 2].map(|k| w[1][k] - w[0][k]);
        let l2 = dot(d, d);
        let t = (dot([0, 1, 2].map(|k| p[k] - w[0][k]), d) / l2).clamp(0.0, 1.0);
        let q = [0, 1, 2].map(|k| w[0][k] + t * d[k]);
        dist(p, q) <= tolerance
    })
}

fn minimum_angle(nodes: &[Point], triangles: &[[u32; 3]]) -> f64 {
    triangles
        .iter()
        .flat_map(|tri| {
            let p = tri.map(|i| nodes[i as usize]);
            (0..3).map(move |k| {
                let (a, b, c) = (p[k], p[(k + 1) % 3], p[(k + 2) % 3]);
                let u = [0, 1, 2].map(|i| b[i] - a[i]);
                let v = [0, 1, 2].map(|i| c[i] - a[i]);
                dot(cross(u, v), cross(u, v))
                    .sqrt()
                    .atan2(dot(u, v))
                    .to_degrees()
            })
        })
        .fold(f64::INFINITY, f64::min)
}

fn check_feature_segments(
    mesh: &SurfaceMesh,
    nodes: &[FeatureNode],
    segments: &[FeatureSegment],
    tolerance: f64,
) {
    let edges: HashSet<(u32, u32)> = mesh
        .triangles
        .iter()
        .flat_map(|tri| {
            (0..3).map(|k| {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                (a.min(b), a.max(b))
            })
        })
        .collect();
    for segment in segments {
        let endpoints = segment.nodes.map(|i| {
            mesh.nodes
                .iter()
                .position(|&p| dist(p, nodes[i as usize].position) <= tolerance)
                .map(|i| i as u32)
                .expect("feature endpoint must remain in the surface mesh")
        });
        let allowed: HashSet<u32> = mesh
            .nodes
            .iter()
            .enumerate()
            .filter(|&(i, p)| {
                on_polyline(*p, &segment.polyline, tolerance)
                    && match mesh.locks[i] {
                        Lock::Edge(e) => e == segment.edge,
                        Lock::Corner(_) => true,
                        _ => false,
                    }
            })
            .map(|(i, _)| i as u32)
            .collect();
        let mut queue = VecDeque::from([endpoints[0]]);
        let mut seen = HashSet::from([endpoints[0]]);
        while let Some(a) = queue.pop_front() {
            for &b in &allowed {
                if !seen.contains(&b) && edges.contains(&(a.min(b), a.max(b))) {
                    seen.insert(b);
                    queue.push_back(b);
                }
            }
        }
        assert!(
            seen.contains(&endpoints[1]),
            "feature segment {} on edge {} is not a mesh edge chain",
            segment.nodes[0],
            segment.edge
        );
    }
}

fn run(name: &str, bytes: &[u8], volume_limit: f64, angle_limit: Option<f64>) {
    let start = Instant::now();
    let geometry = Geometry::from_mesh(parse(bytes).unwrap());
    let bvh = Bvh::new(&geometry.mesh);
    let params = Params::default();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &geometry.mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let h_global = dist(lo, hi) / 4.0;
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
    let (nodes, segments) = delaunay_feature_nodes(
        &geometry,
        |p| size.at(p),
        params.delaunay_theta_max.to_radians(),
        &[],
    );
    let mesh = remesh(&geometry, &bvh, |p| size.at(p), &nodes, &segments, 5).unwrap();
    let elapsed = start.elapsed();
    let tolerance = h_global * 1e-8;

    assert_eq!(mesh.nodes.len(), mesh.locks.len());
    assert_eq!(mesh.triangles.len(), mesh.face_ids.len());
    let mut incidence: BTreeMap<(u32, u32), Vec<(u32, u32)>> = BTreeMap::new();
    for tri in &mesh.triangles {
        assert_ne!(tri[0], tri[1]);
        assert_ne!(tri[1], tri[2]);
        assert_ne!(tri[2], tri[0]);
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            incidence
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((a, b));
        }
    }
    assert!(
        incidence.values().all(|v| v.len() == 2),
        "{name}: open or non-manifold edges {:?}",
        incidence
            .iter()
            .filter(|(_, v)| v.len() != 2)
            .take(10)
            .collect::<Vec<_>>()
    );
    assert!(
        incidence
            .values()
            .all(|v| v[0].0 == v[1].1 && v[0].1 == v[1].0),
        "{name}: inconsistent orientation"
    );

    for (id, vertex) in geometry.vertices.iter().enumerate() {
        let corner = geometry.mesh.vertices[vertex.point as usize];
        let count = mesh
            .nodes
            .iter()
            .zip(&mesh.locks)
            .filter(|(p, lock)| **lock == Lock::Corner(id as u32) && **p == corner)
            .count();
        assert_eq!(count, 1, "{name}: corner {id} is not exact");
    }
    check_feature_segments(&mesh, &nodes, &segments, tolerance);

    let mut max_deviation = 0.0_f64;
    for (tri, &face) in mesh.triangles.iter().zip(&mesh.face_ids) {
        let p = tri.map(|i| mesh.nodes[i as usize]);
        let center = [0, 1, 2].map(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
        let closest = bvh.closest(&geometry.mesh, center);
        max_deviation = max_deviation.max(closest.0);
        assert_eq!(
            geometry.triangle_face[closest.2 as usize], face,
            "{name}: wrong face id for triangle {tri:?}, nodes {:?}, centroid {center:?}, closest triangle {}",
            p, closest.2
        );
        assert!(
            closest.0 < h_global * 0.1,
            "{name}: centroid deviation {} exceeds {} on face {face}, triangle {tri:?}",
            closest.0,
            h_global * 0.1
        );
    }

    let stl_volume: f64 = geometry
        .mesh
        .triangles
        .iter()
        .map(|tri| {
            let p = tri.map(|i| geometry.mesh.vertices[i as usize]);
            dot(p[0], cross(p[1], p[2])) / 6.0
        })
        .sum();
    let volume: f64 = mesh
        .triangles
        .iter()
        .map(|tri| {
            let p = tri.map(|i| mesh.nodes[i as usize]);
            dot(p[0], cross(p[1], p[2])) / 6.0
        })
        .sum();
    let volume_error = (volume - stl_volume).abs() / stl_volume.abs();
    let angle = minimum_angle(&mesh.nodes, &mesh.triangles);
    let bad = mesh
        .triangles
        .iter()
        .filter(|&&tri| minimum_angle(&mesh.nodes, &[tri]) < 20.0)
        .count();
    println!(
        "{name}: {} nodes, {} triangles, {elapsed:?}, minimum angle {angle:.3} degrees, {bad} triangles below 20 degrees, volume error {:.4} %, maximum centroid deviation {max_deviation:.6}",
        mesh.nodes.len(),
        mesh.triangles.len(),
        100.0 * volume_error
    );
    assert!(
        volume_error < volume_limit,
        "{name}: volume error {volume_error}"
    );
    if let Some(limit) = angle_limit {
        assert!(angle > limit, "{name}: minimum angle {angle}");
    }
}

#[test]
fn cube() {
    run("cube", CUBE, 0.01, Some(20.0));
}

#[test]
fn cylinder() {
    run("cylinder", CYLINDER, 0.02, Some(18.9));
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn bracket() {
    run("bracket", BRACKET, 0.01, None);
}
