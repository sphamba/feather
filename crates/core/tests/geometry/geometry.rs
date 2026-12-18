use std::collections::HashSet;

use feather_core::geometry::{Geometry, RenderMesh};
use feather_core::io::stl::{Mesh, orient, parse};

const CUBE: &[u8] = include_bytes!("../data/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("../data/cylinder.stl");
const BRACKET: &[u8] = include_bytes!("../../../../assets/bracket.stl");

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

/// Convex `profile` (counterclockwise in xy) extruded from z = 0 to z = `length`.
fn prism(profile: &[[f64; 2]], length: f64) -> Mesh {
    let n = profile.len() as u32;
    let c = [0, 1].map(|k| profile.iter().map(|p| p[k]).sum::<f64>() / n as f64);
    let mut vertices = vec![[c[0], c[1], 0.0], [c[0], c[1], length]];
    for p in profile {
        vertices.extend([[p[0], p[1], 0.0], [p[0], p[1], length]]);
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

/// `segments` + 1 points from `from` to `to` degrees.
fn arc(center: [f64; 2], radius: f64, from: f64, to: f64, segments: u32) -> Vec<[f64; 2]> {
    (0..=segments)
        .map(|i| {
            let a = (from + (to - from) * i as f64 / segments as f64).to_radians();
            [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
        })
        .collect()
}

fn cylinder_mesh(n: u32) -> Mesh {
    let mut profile = arc([0.0, 0.0], 1.0, 0.0, 360.0, n);
    profile.pop();
    prism(&profile, 1.0)
}

#[test]
fn tangent_fillet_is_its_own_face() {
    for segments in [3, 12] {
        let mut profile = vec![[0.0, 0.0], [1.0, 0.0]];
        profile.extend(arc([0.9, 0.9], 0.1, 0.0, 90.0, segments));
        profile.push([0.0, 1.0]);
        let g = Geometry::from_mesh(prism(&profile, 1.0));
        assert_eq!(topology(&g), (7, 15, 10), "{segments} segments");
        let fillet = g.triangle_face[4 * 2 + 2] as usize;
        assert_eq!(g.faces[fillet].triangles.len(), 2 * segments as usize);
    }
}

#[test]
fn curved_surfaces_stay_one_face() {
    for n in [16, 64] {
        assert_eq!(topology(&Geometry::from_mesh(cylinder_mesh(n))), (3, 2, 0));
    }
    let (around, rings) = (32, 16);
    let mut vertices = vec![[0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
    for k in 1..rings {
        let polar = std::f64::consts::PI * k as f64 / rings as f64;
        for i in 0..around {
            let a = std::f64::consts::TAU * i as f64 / around as f64;
            vertices.push([polar.sin() * a.cos(), polar.sin() * a.sin(), polar.cos()]);
        }
    }
    let at = |k: u32, i: u32| 2 + (k - 1) * around + i % around;
    let mut triangles = Vec::new();
    for i in 0..around {
        triangles.push([0, at(1, i), at(1, i + 1)]);
        triangles.push([1, at(rings - 1, i + 1), at(rings - 1, i)]);
        for k in 1..rings - 1 {
            triangles.push([at(k, i), at(k + 1, i), at(k + 1, i + 1)]);
            triangles.push([at(k, i), at(k + 1, i + 1), at(k, i + 1)]);
        }
    }
    let sphere = Geometry::from_mesh(Mesh {
        vertices,
        triangles,
    });
    assert_eq!(topology(&sphere), (1, 0, 0));
}

#[test]
fn planes_split_from_shallow_crease_and_large_radius() {
    let crease = [
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0 + 5f64.to_radians().tan()],
        [0.0, 1.0],
    ];
    assert_eq!(
        topology(&Geometry::from_mesh(prism(&crease, 1.0))),
        (7, 15, 10)
    );
    // Facets 0.5° apart on a radius of 5, tangent to a plane of width 2.
    let plate = arc([2.0, -2.0], 5.0, 70.0, 90.0, 40);
    let mut profile = vec![[0.0, 0.0], [plate[0][0], 0.0]];
    profile.extend(plate);
    profile.push([0.0, 3.0]);
    assert_eq!(
        topology(&Geometry::from_mesh(prism(&profile, 4.0))),
        (7, 15, 10)
    );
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
