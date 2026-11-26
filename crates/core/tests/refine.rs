use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::mesh::features::feature_nodes;
use feather_core::mesh::quality;
use feather_core::mesh::recover::recover;
use feather_core::mesh::refine::{Refined, refine};
use feather_core::mesh::size::SizeField;
use feather_core::mesh::stuff::volume;
use feather_core::mesh::surface::remesh;
use feather_core::mesh::{Lock, Params, Point};
use feather_core::stl::parse;

const CUBE: &[u8] = include_bytes!("../../../assets/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("../../../assets/cylinder.stl");
const BRACKET: &[u8] = include_bytes!("../../../assets/bracket.stl");
const B: f64 = 2.0;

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

fn measure(nodes: &[Point], tet: [u32; 4]) -> (Point, f64, f64) {
    let p = tet.map(|node| nodes[node as usize]);
    let u = [0, 1, 2].map(|k| p[1][k] - p[0][k]);
    let v = [0, 1, 2].map(|k| p[2][k] - p[0][k]);
    let w = [0, 1, 2].map(|k| p[3][k] - p[0][k]);
    let denominator = 2.0 * dot(u, cross(v, w));
    let a = cross(v, w).map(|x| x * dot(u, u));
    let b = cross(w, u).map(|x| x * dot(v, v));
    let c = cross(u, v).map(|x| x * dot(w, w));
    let offset = [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / denominator);
    let center = [0, 1, 2].map(|k| p[0][k] + offset[k]);
    let shortest = (0..4)
        .flat_map(|i| (i + 1..4).map(move |j| (i, j)))
        .map(|(i, j)| {
            let d = [0, 1, 2].map(|k| p[i][k] - p[j][k]);
            dot(d, d)
        })
        .fold(f64::INFINITY, f64::min)
        .sqrt();
    let radius = dot(offset, offset).sqrt();
    (center, radius, radius / shortest)
}

fn check(name: &str, refined: &Refined, h: &SizeField) {
    let boundary: BTreeSet<_> = refined.boundary.iter().copied().map(face_key).collect();
    assert_eq!(boundary.len(), refined.boundary.len());
    assert_eq!(refined.boundary.len(), refined.face_ids.len());
    assert_eq!(refined.nodes.len(), refined.locks.len());

    let mut faces = BTreeMap::<[u32; 3], Vec<([u32; 3], u32)>>::new();
    for &tet in &refined.tets {
        assert!(
            volume(tet.map(|node| refined.nodes[node as usize])) > 0.0,
            "{name}: nonpositive tetrahedron {tet:?}"
        );
        for (face, opposite) in [
            ([tet[1], tet[3], tet[2]], tet[0]),
            ([tet[0], tet[2], tet[3]], tet[1]),
            ([tet[0], tet[3], tet[1]], tet[2]),
            ([tet[0], tet[1], tet[2]], tet[3]),
        ] {
            faces
                .entry(face_key(face))
                .or_default()
                .push((face, opposite));
        }
    }
    for tri in &refined.boundary {
        let incidents = faces.get(&face_key(*tri)).unwrap_or_else(|| {
            panic!("{name}: boundary triangle {tri:?} has no incident tetrahedron")
        });
        assert_eq!(
            incidents.len(),
            1,
            "{name}: boundary triangle {tri:?} has incidents {incidents:?}"
        );
        let &(incident_face, opposite) = &incidents[0];
        let [a, b, c] = tri.map(|node| refined.nodes[node as usize]);
        let normal = cross(
            [0, 1, 2].map(|k| b[k] - a[k]),
            [0, 1, 2].map(|k| c[k] - a[k]),
        );
        let opposite_point = refined.nodes[opposite as usize];
        let side = dot(normal, [0, 1, 2].map(|k| opposite_point[k] - a[k]));
        assert!(
            side < 0.0,
            "{name}: boundary triangle {tri:?} is not outward; incident face {incident_face:?}, opposite node {opposite}, signed side {side}, incidents {incidents:?}"
        );
    }
    for (face, incidents) in &faces {
        let expected = if boundary.contains(face) { 1 } else { 2 };
        assert_eq!(
            incidents.len(),
            expected,
            "{name}: face {face:?} has incidents {incidents:?}"
        );
    }

    let report = quality::report(&refined.nodes, &refined.tets);
    let surface_volume: f64 = refined
        .boundary
        .iter()
        .map(|tri| {
            let p = tri.map(|node| refined.nodes[node as usize]);
            dot(p[0], cross(p[1], p[2])) / 6.0
        })
        .sum();
    let volume_error = (report.volume - surface_volume).abs() / surface_volume.abs();
    assert!(
        volume_error <= 1.0e-9,
        "{name}: tetrahedron volume {}, surface volume {surface_volume}, relative error {volume_error}",
        report.volume
    );

    let mut maximum_ratio = 0.0_f64;
    let mut good_size = 0;
    for &tet in &refined.tets {
        let points = tet.map(|node| refined.nodes[node as usize]);
        let (center, radius, ratio) = measure(&refined.nodes, tet);
        let centroid = [0, 1, 2].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / 4.0);
        good_size += usize::from(radius <= 1.5 * h.at(centroid));
        if tet
            .iter()
            .all(|&node| refined.locks[node as usize] == Lock::Free)
        {
            maximum_ratio = maximum_ratio.max(ratio);
            assert!(
                ratio <= B * (1.0 + 1.0e-10),
                "{name}: interior tetrahedron {tet:?} has radius-edge ratio {ratio} at {center:?}"
            );
        }
    }
    let size_fraction = good_size as f64 / refined.tets.len() as f64;
    assert!(
        size_fraction > 0.5,
        "{name}: only {:.1} % of tetrahedra meet the relaxed size limit",
        100.0 * size_fraction
    );
    println!(
        "{name}: {} nodes, {} tetrahedra, {} interior points, {} surface points, maximum free radius-edge ratio {maximum_ratio:.4}, size fraction {:.2} %, dihedral angles {:.3} to {:.3} degrees, volume error {:.3e}, warnings {:?}",
        refined.nodes.len(),
        refined.tets.len(),
        refined.interior_inserted,
        refined.surface_inserted,
        100.0 * size_fraction,
        report.min_dihedral,
        report.max_dihedral,
        volume_error,
        refined.warnings
    );
}

fn run(name: &str, bytes: &[u8]) {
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
    let max_steiner = 4 * surface.nodes.len();
    let recovered = recover(surface, &geometry, &bvh, max_steiner);
    let start = Instant::now();
    let refined = refine(recovered, |p| size.at(p), &geometry, &bvh, B, 200_000);
    let elapsed = start.elapsed();
    check(name, &refined, &size);
    if name == "Cube" {
        assert!(
            refined.tets.len() <= 500,
            "the first cube mesh has {} tetrahedra, expected at most 500",
            refined.tets.len()
        );
    }
    println!("{name}: refinement {elapsed:?}");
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
