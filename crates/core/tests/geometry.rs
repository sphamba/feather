use std::collections::HashSet;

use feather_core::geometry::{Geometry, RenderMesh};
use feather_core::stl::{Mesh, orient, parse};

const CUBE: &[u8] = include_bytes!("../../../assets/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("../../../assets/cylinder.stl");
const BRACKET: &[u8] = include_bytes!("../../../assets/bracket.stl");

fn counts(bytes: &[u8]) -> (usize, usize, usize) {
    topology(&Geometry::from_mesh(parse(bytes).unwrap()))
}

fn topology(g: &Geometry) -> (usize, usize, usize) {
    let corners: HashSet<u32> = g.vertices.iter().map(|v| v.point).collect();
    for e in &g.edges {
        assert!(e.points.len() >= 2 && !e.faces.is_empty());
        let (first, last) = (e.points[0], *e.points.last().unwrap());
        assert!(first == last || (corners.contains(&first) && corners.contains(&last)));
        assert!(
            e.points[1..e.points.len() - 1]
                .iter()
                .all(|p| !corners.contains(p))
        );
    }
    assert!(
        g.triangle_face
            .iter()
            .all(|&f| (f as usize) < g.faces.len())
    );
    (g.faces.len(), g.edges.len(), g.vertices.len())
}

#[test]
fn cube() {
    assert_eq!(counts(CUBE), (6, 12, 8));
}

#[test]
fn bracket() {
    assert_eq!(counts(BRACKET), (19, 41, 20));
}

#[test]
fn cylinder() {
    assert_eq!(counts(CYLINDER), (3, 2, 0));
}

fn render(bytes: &[u8]) -> (Geometry, RenderMesh) {
    let g = Geometry::from_mesh(parse(bytes).unwrap());
    let r = g.render();
    let n = r.positions.len() / 3;
    assert_eq!(r.normals.len(), 3 * n);
    assert_eq!(r.face_ids.len(), n);
    assert_eq!(r.indices.len(), 3 * g.mesh.triangles.len());
    assert!(r.indices.iter().all(|&i| (i as usize) < n));
    assert_eq!(r.edge_ids.len(), r.edge_positions.len() / 3);
    for (t, tri) in r.indices.as_chunks::<3>().0.iter().enumerate() {
        assert!(
            tri.iter()
                .all(|&i| r.face_ids[i as usize] == g.triangle_face[t])
        );
    }
    assert!(r.edge_ids.iter().all(|&e| (e as usize) < g.edges.len()));
    for nm in r.normals.as_chunks::<3>().0 {
        assert!((nm.iter().map(|c| c * c).sum::<f32>() - 1.0).abs() < 1e-5);
    }
    (g, r)
}

fn vertices(r: &RenderMesh) -> impl Iterator<Item = (&[f32; 3], &[f32; 3])> {
    r.positions
        .as_chunks::<3>()
        .0
        .iter()
        .zip(r.normals.as_chunks::<3>().0)
}

#[test]
fn cube_render() {
    let (_, r) = render(CUBE);
    assert_eq!(r.positions.len(), 3 * 24);
    assert_eq!(r.indices.len(), 3 * 12);
    for (p, n) in vertices(&r) {
        assert_eq!(n.iter().filter(|c| c.abs() > 1e-6).count(), 1);
        assert!((0..3).map(|i| p[i] * n[i]).sum::<f32>() > 0.0);
    }
    assert_eq!(r.edge_positions.len(), 6 * 12);
    assert_eq!(r.edge_ids.len(), 24);
}

#[test]
fn cylinder_render() {
    let (_, r) = render(CYLINDER);
    assert_eq!(r.positions.len(), 3 * 130);
    for (p, n) in vertices(&r) {
        if n[2].abs() > 0.5 {
            assert!((n[2] - if p[2] > 0.5 { 1.0 } else { -1.0 }).abs() < 1e-6);
        } else {
            let d = [n[0] - p[0], n[1] - p[1], n[2]];
            assert!(d.iter().map(|c| c * c).sum::<f32>().sqrt() < 1e-6);
        }
    }
    assert_eq!(r.edge_positions.len(), 6 * 64);
}

#[test]
fn bracket_render() {
    let (_, r) = render(BRACKET);
    assert!(r.normals.iter().all(|c| c.is_finite()));
}

fn assert_oriented(mesh: &Mesh) {
    let mut directed = HashSet::new();
    for t in &mesh.triangles {
        for k in 0..3 {
            assert!(directed.insert((t[k], t[(k + 1) % 3])));
        }
    }
    assert!(directed.iter().all(|&(a, b)| directed.contains(&(b, a))));
    let p = |i: u32| mesh.vertices[i as usize];
    let volume: f64 = mesh
        .triangles
        .iter()
        .map(|&[a, b, c]| {
            let (a, b, c) = (p(a), p(b), p(c));
            a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0])
        })
        .sum();
    assert!(volume > 0.0);
}

#[test]
fn orientation() {
    let mut mesh = parse(CUBE).unwrap();
    for t in &mut mesh.triangles {
        t.swap(1, 2);
    }
    mesh.triangles[0].swap(0, 1);
    orient(&mut mesh);
    assert_oriented(&mesh);
}

#[test]
fn assets_oriented() {
    for bytes in [CUBE, CYLINDER, BRACKET] {
        assert_oriented(&parse(bytes).unwrap());
    }
}

fn cylinder_mesh(n: u32) -> Mesh {
    let mut vertices = vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    for i in 0..n {
        let a = i as f64 * std::f64::consts::TAU / n as f64;
        vertices.push([a.cos(), a.sin(), 0.0]);
        vertices.push([a.cos(), a.sin(), 1.0]);
    }
    let mut triangles = Vec::new();
    for i in 0..n {
        let (b0, t0) = (2 + 2 * i, 3 + 2 * i);
        let (b1, t1) = (2 + 2 * ((i + 1) % n), 3 + 2 * ((i + 1) % n));
        triangles.extend([[0, b1, b0], [1, t0, t1], [b0, b1, t1], [b0, t1, t0]]);
    }
    Mesh {
        vertices,
        triangles,
    }
}

#[test]
fn face_angle_threshold() {
    // 360° / 8 = 45° between side normals: each side strip is a face.
    let coarse = Geometry::from_mesh(cylinder_mesh(8));
    assert_eq!(topology(&coarse), (10, 24, 16));
    let fine = Geometry::from_mesh(cylinder_mesh(13));
    assert_eq!(topology(&fine), (3, 2, 0));
    assert_eq!(fine.render().positions.len(), 3 * (2 * 14 + 2 * 13));
}

#[test]
fn ascii_and_binary_same_geometry() {
    let mesh = parse(CYLINDER).unwrap();
    let mut bytes = vec![0; 80];
    bytes.extend((mesh.triangles.len() as u32).to_le_bytes());
    for t in &mesh.triangles {
        bytes.extend([0; 12]);
        for &v in t {
            for c in mesh.vertices[v as usize] {
                bytes.extend((c as f32).to_le_bytes());
            }
        }
        bytes.extend([0; 2]);
    }
    assert_eq!(counts(&bytes), counts(CYLINDER));
}
