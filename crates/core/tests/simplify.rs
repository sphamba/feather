use std::collections::HashMap;

use feather_core::geometry::Geometry;
use feather_core::geometry::simplify::simplify;
use feather_core::mesh::features::check;
use feather_core::mesh::{Params, TetMesh};
use feather_core::stl::{Mesh, orient, parse};

fn polyhedron(faces: Vec<Vec<[f64; 3]>>) -> Geometry {
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    let mut ids = HashMap::new();
    for face in faces {
        let face_ids: Vec<u32> = face
            .into_iter()
            .map(|p| {
                *ids.entry(p.map(f64::to_bits)).or_insert_with(|| {
                    vertices.push(p);
                    vertices.len() as u32 - 1
                })
            })
            .collect();
        for i in 1..face_ids.len() - 1 {
            triangles.push([face_ids[0], face_ids[i], face_ids[i + 1]]);
        }
    }
    let mut mesh = Mesh {
        vertices,
        triangles,
    };
    orient(&mut mesh);
    Geometry::from_mesh(mesh)
}

fn cuboid(x: f64, y: f64, z: f64) -> Geometry {
    let p = |i, j, k| [i as f64 * x, j as f64 * y, k as f64 * z];
    let v: Vec<_> = (0..8)
        .map(|i| p(i & 1, (i >> 1) & 1, (i >> 2) & 1))
        .collect();
    polyhedron(vec![
        vec![v[0], v[4], v[6], v[2]],
        vec![v[1], v[3], v[7], v[5]],
        vec![v[0], v[1], v[5], v[4]],
        vec![v[2], v[6], v[7], v[3]],
        vec![v[0], v[2], v[3], v[1]],
        vec![v[4], v[5], v[7], v[6]],
    ])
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

fn cut_corner_cube() -> Geometry {
    let w = 0.001 * 3.0_f64.sqrt();
    let (a, b, c) = ([w, 0.0, 0.0], [0.0, w, 0.0], [0.0, 0.0, w]);
    let (d, e, f) = ([1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]);
    let (g, h, i) = ([1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]);
    let z = [0.0, 0.0, 1.0];
    polyhedron(vec![
        vec![a, b, c],
        vec![a, d, e, f, b],
        vec![a, d, g, z, c],
        vec![d, e, h, g],
        vec![e, f, i, h],
        vec![b, f, i, z, c],
        vec![z, g, h, i],
    ])
}

fn plate_with_hole() -> Geometry {
    const N: usize = 32;
    let radius = 0.0025 * 2.01_f64.sqrt();
    let outer = |i: usize| {
        let angle = i as f64 * std::f64::consts::TAU / N as f64;
        let (x, y) = (angle.cos(), angle.sin());
        let scale = 1.0 / x.abs().max(y.abs());
        [x * scale, y * scale]
    };
    let inner = |i: usize| {
        let angle = i as f64 * std::f64::consts::TAU / N as f64;
        [radius * angle.cos(), radius * angle.sin()]
    };
    let mut vertices = Vec::new();
    for z in [-0.05, 0.05] {
        for i in 0..N {
            vertices.push([outer(i)[0], outer(i)[1], z]);
        }
        for i in 0..N {
            vertices.push([inner(i)[0], inner(i)[1], z]);
        }
    }
    let id =
        |z: usize, inner: bool, i: usize| (2 * N * z + if inner { N } else { 0 } + i % N) as u32;
    let mut triangles = Vec::new();
    for i in 0..N {
        let next = i + 1;
        triangles.extend([
            [id(0, false, next), id(0, false, i), id(0, true, i)],
            [id(0, false, next), id(0, true, i), id(0, true, next)],
            [id(1, false, i), id(1, false, next), id(1, true, next)],
            [id(1, false, i), id(1, true, next), id(1, true, i)],
            [id(0, false, i), id(0, false, next), id(1, false, next)],
            [id(0, false, i), id(1, false, next), id(1, false, i)],
            [id(0, true, next), id(0, true, i), id(1, true, i)],
            [id(0, true, next), id(1, true, i), id(1, true, next)],
        ]);
    }
    Geometry::from_mesh(Mesh {
        vertices,
        triangles,
    })
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn triangle_quality(geometry: &Geometry) -> (f64, f64) {
    let mut min_angle = f64::INFINITY;
    let mut min_area = f64::INFINITY;
    for tri in &geometry.mesh.triangles {
        let p = tri.map(|i| geometry.mesh.vertices[i as usize]);
        let n = cross(
            [0, 1, 2].map(|k| p[1][k] - p[0][k]),
            [0, 1, 2].map(|k| p[2][k] - p[0][k]),
        );
        min_area = min_area.min(dot(n, n).sqrt() / 2.0);
        for k in 0..3 {
            let u = [0, 1, 2].map(|j| p[(k + 1) % 3][j] - p[k][j]);
            let v = [0, 1, 2].map(|j| p[(k + 2) % 3][j] - p[k][j]);
            let angle = dot(cross(u, v), cross(u, v))
                .sqrt()
                .atan2(dot(u, v))
                .to_degrees();
            min_angle = min_angle.min(angle);
        }
    }
    (min_angle, min_area)
}

fn volume(geometry: &Geometry) -> f64 {
    geometry
        .mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| geometry.mesh.vertices[i as usize]);
            dot(a, cross(b, c)) / 6.0
        })
        .sum()
}

type Topology = (Vec<Vec<u32>>, Vec<(Vec<u32>, Vec<u32>)>, Vec<u32>);

fn topology(geometry: &Geometry) -> Topology {
    (
        geometry.faces.iter().map(|f| f.triangles.clone()).collect(),
        geometry
            .edges
            .iter()
            .map(|e| (e.points.clone(), e.faces.clone()))
            .collect(),
        geometry.vertices.iter().map(|v| v.point).collect(),
    )
}

#[test]
fn close_edges_remove_thin_chamfer() {
    let simplified = simplify(&thin_chamfer_cube(), 0.01).unwrap();
    assert_eq!(
        (
            simplified.faces.len(),
            simplified.edges.len(),
            simplified.vertices.len()
        ),
        (6, 12, 8)
    );
    assert!(check(&simplified).is_ok());
}

#[test]
fn small_hole_only_changes_face_ids() {
    let original = plate_with_hole();
    assert!(
        original
            .edges
            .iter()
            .any(|e| e.points[0] == *e.points.last().unwrap())
    );
    let simplified = simplify(&original, 0.01).unwrap();
    assert!(
        simplified
            .edges
            .iter()
            .all(|e| e.points[0] != *e.points.last().unwrap())
    );
    assert_eq!(simplified.mesh.triangles, original.mesh.triangles);
    assert_eq!(simplified.mesh.vertices, original.mesh.vertices);
}

#[test]
fn short_edges_remove_cut_corner() {
    let original = cut_corner_cube();
    let simplified = simplify(&original, 0.01).unwrap();
    assert_eq!(original.vertices.len(), 10);
    assert_eq!(
        (
            simplified.faces.len(),
            simplified.edges.len(),
            simplified.vertices.len()
        ),
        (6, 12, 8)
    );
    assert!(check(&simplified).is_ok());
}

#[test]
fn thin_wall_does_not_close() {
    let thickness = (0.00005_f64 / (1.0 - 0.000025)).sqrt();
    let original = cuboid(1.0, 1.0, thickness);
    let simplified = simplify(&original, 0.01).unwrap();
    assert!((volume(&simplified) / volume(&original) - 1.0).abs() < 0.01);
    assert_eq!(simplified.mesh.triangles, original.mesh.triangles);
    assert_eq!(simplified.mesh.vertices, original.mesh.vertices);
}

#[test]
fn zero_size_keeps_original() {
    let original = thin_chamfer_cube();
    let simplified = simplify(&original, 0.0).unwrap();
    assert_eq!(simplified.triangle_face, original.triangle_face);
    assert_eq!(topology(&simplified), topology(&original));
    assert_eq!(simplified.mesh.triangles, original.mesh.triangles);
    assert_eq!(simplified.mesh.vertices, original.mesh.vertices);
}

fn bracket_mesh(geometry: &Geometry) -> TetMesh {
    feather_core::mesh::mesh(geometry, &Params::default(), None, &mut |_, _| {}).unwrap()
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn bracket_simplifies_and_meshes() {
    let original =
        Geometry::from_mesh(parse(include_bytes!("../../../assets/bracket.stl")).unwrap());
    let before = bracket_mesh(&original);
    assert!(!before.tets.is_empty());
    eprintln!(
        "bracket original: {} feature edges, {} vertices, {} tets, quality {:?}",
        original.edges.len(),
        original.vertices.len(),
        before.tets.len(),
        triangle_quality(&original)
    );
    let mut previous = (original.edges.len(), original.vertices.len());
    for size in [0.01, 0.03, 0.1] {
        let simplified = simplify(&original, size).unwrap();
        let counts = (simplified.edges.len(), simplified.vertices.len());
        assert!(counts.0 <= previous.0 && counts.1 <= previous.1);
        previous = counts;
        assert!(check(&simplified).is_ok());
        assert!((volume(&simplified) / volume(&original) - 1.0).abs() < 0.01);
        eprintln!(
            "bracket size {size}: {} feature edges, {} vertices, quality {:?}",
            simplified.edges.len(),
            simplified.vertices.len(),
            triangle_quality(&simplified)
        );
        if size == 0.1 {
            match feather_core::mesh::mesh(&simplified, &Params::default(), None, &mut |_, _| {}) {
                Err(error) => assert_eq!(
                    error.to_string(),
                    "the mesh has no elements. Use a smaller simplification size"
                ),
                Ok(mesh) => panic!("expected no elements, got {} tets", mesh.tets.len()),
            }
            eprintln!("bracket size {size}: 0 tets, expected no-elements error");
            continue;
        }
        let after = bracket_mesh(&simplified);
        assert!(!after.tets.is_empty());
        eprintln!("bracket size {size}: {} tets", after.tets.len());
    }
}
