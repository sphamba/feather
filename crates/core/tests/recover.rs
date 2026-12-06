use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Instant;

use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::geometry::simplify::simplify;
use feather_core::mesh::features::{FeatureError, delaunay_feature_nodes};
use feather_core::mesh::recover::{Recovered, recover_with_enclosure};
use feather_core::mesh::size::SizeField;
use feather_core::mesh::surface::remesh;
use feather_core::mesh::volume;
use feather_core::mesh::{Params, Point, mesh};
use feather_core::stl::{Mesh, fuse_gaps, orient, parse};

const CUBE: &[u8] = include_bytes!("data/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("data/cylinder.stl");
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

fn run_geometry_with_enclosure(name: &str, geometry: Geometry, enclosure: f64) {
    let surface_start = Instant::now();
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
    let surface = remesh(&geometry, &bvh, |p| size.at(p), &nodes, &segments, 5).unwrap();
    let surface_time = surface_start.elapsed();
    let max_steiner = 4 * surface.nodes.len();

    let recovery_start = Instant::now();
    let recovered = recover_with_enclosure(surface, &geometry, &bvh, max_steiner, enclosure);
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

fn run_geometry(name: &str, geometry: Geometry) {
    run_geometry_with_enclosure(name, geometry, 4.0);
}

fn run(name: &str, bytes: &[u8]) {
    run_geometry(name, Geometry::from_mesh(parse(bytes).unwrap()));
}

fn polyhedron(faces: Vec<Vec<Point>>) -> Geometry {
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    let mut ids = HashMap::new();
    for face in faces {
        let face: Vec<u32> = face
            .into_iter()
            .map(|point| {
                *ids.entry(point.map(f64::to_bits)).or_insert_with(|| {
                    vertices.push(point);
                    vertices.len() as u32 - 1
                })
            })
            .collect();
        for i in 1..face.len() - 1 {
            triangles.push([face[0], face[i], face[i + 1]]);
        }
    }
    let mut mesh = Mesh {
        vertices,
        triangles,
    };
    orient(&mut mesh);
    Geometry::from_mesh(mesh)
}

fn thin_chamfer_cube() -> Geometry {
    let w = 0.001 * 3.0_f64.sqrt();
    let (a, b, c, d, e) = (
        [w, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, w, 0.0],
    );
    let (f, g, h, i, j) = (
        [w, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
        [0.0, w, 1.0],
    );
    polyhedron(vec![
        vec![a, e, d, c, b],
        vec![f, g, h, i, j],
        vec![a, b, g, f],
        vec![b, c, h, g],
        vec![c, d, i, h],
        vec![e, j, i, d],
        vec![a, f, j, e],
    ])
}

/// Box cells of the grid `xs` x `ys` x `zs` for which `solid` is true.
fn cells(xs: &[f64], ys: &[f64], zs: &[f64], solid: impl Fn(usize, usize) -> bool) -> Geometry {
    let (nx, ny) = (xs.len(), ys.len());
    let node = |x: usize, y: usize, z: usize| (x + nx * (y + ny * z)) as u32;
    let vertices = zs
        .iter()
        .flat_map(|&z| {
            ys.iter()
                .flat_map(move |&y| xs.iter().map(move |&x| [x, y, z]))
        })
        .collect();
    let mut tets = Vec::new();
    for z in 0..zs.len() - 1 {
        for y in 0..ny - 1 {
            for x in (0..nx - 1).filter(|&x| solid(x, y)) {
                let hex =
                    [0, 1, 2, 3, 4, 5, 6, 7].map(|k| node(x + k % 2, y + k / 2 % 2, z + k / 4));
                for tet in [
                    [0, 1, 3, 7],
                    [0, 3, 2, 7],
                    [0, 2, 6, 7],
                    [0, 6, 4, 7],
                    [0, 4, 5, 7],
                    [0, 5, 1, 7],
                ] {
                    tets.push(tet.map(|local| hex[local]));
                }
            }
        }
    }
    let triangles = feather_core::mesh::boundary_triangles(&tets);
    Geometry::from_mesh(Mesh {
        vertices,
        triangles,
    })
}

#[test]
fn narrow_slot_between_tongues_meshes() {
    let geometry = cells(
        &[0.0, 1.7, 2.0, 3.7, 10.0],
        &[0.0, 6.0, 10.0],
        &[0.0, 7.0],
        |x, y| y == 1 || x == 0 || x == 2,
    );
    mesh(&geometry, &Params::default(), None, &mut |_, _| {}).expect("narrow slot mesh");
}

#[test]
fn thin_ledge_beside_a_narrow_slot_meshes() {
    let geometry = cells(
        &[0.0, 1.7, 2.0, 3.7, 5.0, 10.0],
        &[0.0, 5.892, 6.0, 10.0],
        &[0.0, 7.0],
        |x, y| y == 2 || x == 0 || x == 2 || (x == 3 && y == 1),
    );
    mesh(&geometry, &Params::default(), None, &mut |_, _| {}).expect("thin ledge mesh");
}

#[test]
fn gap_below_the_smallest_size_is_an_error() {
    let geometry = cells(
        &[0.0, 10.0, 10.01, 20.0],
        &[0.0, 5.0, 15.0],
        &[0.0, 7.0],
        |x, y| x != 1 || y != 1,
    );
    let start = Instant::now();
    let Err(error) = mesh(&geometry, &Params::default(), None, &mut |_, _| {}) else {
        panic!("narrow gap meshed");
    };
    assert!(
        matches!(error, FeatureError::NarrowGap { gap, .. } if (gap - 0.01).abs() < 1e-6),
        "{error}"
    );
    assert!(start.elapsed().as_secs_f64() < 5.0);
}

#[test]
fn fused_gap_meshes() {
    let mut surface = cells(
        &[0.0, 2.0, 8.0, 8.01, 10.0],
        &[0.0, 2.0, 4.0, 6.0, 8.0],
        &[0.0, 3.0],
        |x, y| x == 0 || x == 3 || y == 0 || y == 3 || (x == 1 && y == 1),
    )
    .mesh;
    let (gap, _) = fuse_gaps(&mut surface).expect("fused gap");
    assert!((gap - 0.01).abs() < 1e-6);
    mesh(
        &Geometry::from_mesh(surface),
        &Params::default(),
        None,
        &mut |_, _| {},
    )
    .expect("fused gap mesh");
}

#[test]
fn size_field_stops_at_the_smallest_size() {
    let geometry = cells(&[0.0, 100.0], &[0.0, 100.0], &[0.0, 0.05], |_, _| true);
    let size = SizeField::new(
        &geometry,
        &Bvh::new(&geometry.mesh),
        10.0,
        0.5,
        true,
        0.0,
        1.5,
        None,
    );
    assert!((size.h_min - 0.1 * 2.0_f64.sqrt()).abs() < 1e-3);
    assert!(size.at([50.0, 50.0, 0.025]) >= size.h_min);
}

#[test]
fn thin_chamfer_cube_recovers_a_closed_interior() {
    run_geometry_with_enclosure("Thin chamfer cube", thin_chamfer_cube(), 16.0);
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

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn simplified_bracket_recovery_failure_recommends_smaller_size() {
    let original = Geometry::from_mesh(parse(BRACKET).unwrap());
    let geometry = simplify(&original, 0.1).unwrap();
    let params = Params {
        follow_curvature: true,
        ..Params::default()
    };
    let error = match mesh(&geometry, &params, None, &mut |_, _| {}) {
        Err(error) => error,
        Ok(mesh) => panic!("expected recovery failure, got {} tets", mesh.tets.len()),
    };
    assert!(
        matches!(
            error,
            FeatureError::NoElements {
                boundary_recovered: false,
                ..
            }
        ),
        "{error}"
    );
    assert!(error.to_string().contains("smaller simplification size"));
}
