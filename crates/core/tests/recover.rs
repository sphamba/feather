use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::mesh::features::feature_nodes;
use feather_core::mesh::recover::{Recovered, recover};
use feather_core::mesh::size::SizeField;
use feather_core::mesh::stuff::volume;
use feather_core::mesh::surface::remesh;
use feather_core::mesh::{Params, Point};
use feather_core::stl::parse;

const CUBE: &[u8] = include_bytes!("../../../assets/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("../../../assets/cylinder.stl");
const BRACKET: &[u8] = include_bytes!("../../../assets/bracket.stl");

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

fn face_key(mut face: [u32; 3]) -> [u32; 3] {
    face.sort_unstable();
    face
}

fn check(name: &str, recovered: &Recovered) {
    let nodes = &recovered.delaunay.nodes;
    let boundary: BTreeSet<_> = recovered.boundary.iter().copied().map(face_key).collect();
    assert_eq!(
        boundary.len(),
        recovered.boundary.len(),
        "{name}: duplicate boundary face"
    );
    assert_eq!(recovered.boundary.len(), recovered.face_ids.len());

    let mut faces: BTreeMap<[u32; 3], usize> = BTreeMap::new();
    let mut tet_volume = 0.0;
    for tet in &recovered.tets {
        let signed = volume(tet.map(|node| nodes[node as usize]));
        assert!(
            signed > 0.0,
            "{name}: nonpositive tetrahedron {tet:?}: {signed}"
        );
        tet_volume += signed / 6.0;
        for opposite in 0..4 {
            let face = face_key(std::array::from_fn(|k| tet[(opposite + k + 1) % 4]));
            *faces.entry(face).or_default() += 1;
        }
    }
    for tri in &recovered.boundary {
        assert_eq!(
            faces.get(&face_key(*tri)),
            Some(&1),
            "{name}: surface triangle {tri:?} is not the face of exactly one inside tetrahedron"
        );
    }
    for (face, &count) in &faces {
        if boundary.contains(face) {
            assert_eq!(
                count, 1,
                "{name}: boundary face {face:?} has {count} incidents"
            );
        } else {
            assert_eq!(
                count, 2,
                "{name}: interior face {face:?} has {count} incidents"
            );
        }
    }

    let surface_volume: f64 = recovered
        .boundary
        .iter()
        .map(|tri| {
            let p = tri.map(|node| nodes[node as usize]);
            dot(p[0], cross(p[1], p[2])) / 6.0
        })
        .sum();
    let error = (tet_volume - surface_volume).abs() / surface_volume.abs();
    assert!(
        error <= 1.0e-9,
        "{name}: tetrahedron volume {tet_volume}, surface volume {surface_volume}, relative error {error}"
    );
}

fn run(name: &str, bytes: &[u8]) {
    let surface_start = Instant::now();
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
    let h_global = dot(
        [0, 1, 2].map(|k| hi[k] - lo[k]),
        [0, 1, 2].map(|k| hi[k] - lo[k]),
    )
    .sqrt()
        / 4.0;
    let size = SizeField::new(&geometry, &bvh, h_global, params.k_curv, params.g, None);
    let (nodes, segments) = feature_nodes(&geometry, |p| size.at(p), params.theta_max.to_radians());
    let surface = remesh(&geometry, &bvh, |p| size.at(p), &nodes, &segments, 5);
    let surface_time = surface_start.elapsed();
    let max_steiner = 4 * surface.nodes.len();

    let recovery_start = Instant::now();
    let recovered = recover(surface, &geometry, &bvh, max_steiner);
    let recovery_time = recovery_start.elapsed();
    check(name, &recovered);
    println!(
        "{name}: {} edge Steiner points, {} face Steiner points, {} tetrahedra, surface {surface_time:?}, recovery {recovery_time:?}, warnings {:?}",
        recovered.edge_steiner,
        recovered.face_steiner,
        recovered.tets.len(),
        recovered.warnings
    );
}

#[test]
fn cube() {
    run("Cube", CUBE);
}

#[test]
fn cylinder() {
    run("Cylinder", CYLINDER);
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn bracket() {
    run("Bracket", BRACKET);
}
