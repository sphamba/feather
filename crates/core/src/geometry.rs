use std::collections::BTreeMap;

use crate::stl::Mesh;

/// Maximum angle between the normals of two adjacent triangles of the same face
/// (30° between normals = 150° dihedral angle).
pub const FACE_ANGLE_DEG: f64 = 30.0;
/// Maximum turning angle between two consecutive segments of the same edge.
pub const EDGE_ANGLE_DEG: f64 = 30.0;

pub struct Face {
    pub triangles: Vec<u32>,
}

/// `points`: mesh vertex polyline, closed loop if first == last.
/// `faces`: sorted unique adjacent face ids (1 = open boundary, 3+ = non-manifold).
pub struct Edge {
    pub points: Vec<u32>,
    pub faces: Vec<u32>,
}

pub struct Vertex {
    pub point: u32,
}

pub struct Geometry {
    pub mesh: Mesh,
    pub triangle_face: Vec<u32>,
    pub faces: Vec<Face>,
    pub edges: Vec<Edge>,
    pub vertices: Vec<Vertex>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    a.map(|c| c / n)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

impl Geometry {
    pub fn from_mesh(mesh: Mesh) -> Self {
        let p = |i: u32| mesh.vertices[i as usize];
        let normals: Vec<_> = mesh
            .triangles
            .iter()
            .map(|&[a, b, c]| unit(cross(sub(p(b), p(a)), sub(p(c), p(a)))))
            .collect();
        let mut edge_triangles: BTreeMap<(u32, u32), Vec<u32>> = BTreeMap::new();
        for (t, tri) in mesh.triangles.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                edge_triangles
                    .entry((a.min(b), a.max(b)))
                    .or_default()
                    .push(t as u32);
            }
        }

        let cos_face = FACE_ANGLE_DEG.to_radians().cos();
        let mut neighbours = vec![Vec::new(); mesh.triangles.len()];
        for tris in edge_triangles.values() {
            if let &[a, b] = &tris[..]
                && dot(normals[a as usize], normals[b as usize]) >= cos_face
            {
                neighbours[a as usize].push(b);
                neighbours[b as usize].push(a);
            }
        }
        let mut triangle_face = vec![u32::MAX; mesh.triangles.len()];
        let mut faces = Vec::new();
        for seed in 0..mesh.triangles.len() as u32 {
            if triangle_face[seed as usize] != u32::MAX {
                continue;
            }
            let id = faces.len() as u32;
            triangle_face[seed as usize] = id;
            let mut triangles = vec![seed];
            let mut i = 0;
            while i < triangles.len() {
                for &n in &neighbours[triangles[i] as usize] {
                    if triangle_face[n as usize] == u32::MAX {
                        triangle_face[n as usize] = id;
                        triangles.push(n);
                    }
                }
                i += 1;
            }
            faces.push(Face { triangles });
        }

        let mut feature: Vec<((u32, u32), Vec<u32>)> = Vec::new();
        for (&e, tris) in &edge_triangles {
            let mut f: Vec<u32> = tris.iter().map(|&t| triangle_face[t as usize]).collect();
            f.sort_unstable();
            f.dedup();
            if tris.len() != 2 || f.len() != 1 {
                feature.push((e, f));
            }
        }
        let mut incident = vec![Vec::new(); mesh.vertices.len()];
        for (i, &((a, b), _)) in feature.iter().enumerate() {
            incident[a as usize].push(i);
            incident[b as usize].push(i);
        }
        let other = |e: usize, v: u32| {
            let (a, b) = feature[e].0;
            if a == v { b } else { a }
        };

        let cos_edge = EDGE_ANGLE_DEG.to_radians().cos();
        let is_vertex: Vec<bool> = (0..mesh.vertices.len() as u32)
            .map(|v| match incident[v as usize][..] {
                [] => false,
                [e0, e1] => {
                    let d0 = unit(sub(p(v), p(other(e0, v))));
                    let d1 = unit(sub(p(other(e1, v)), p(v)));
                    feature[e0].1 != feature[e1].1 || dot(d0, d1) < cos_edge
                }
                _ => true,
            })
            .collect();

        let mut visited = vec![false; feature.len()];
        let walk = |visited: &mut [bool], start: u32, mut e: usize| {
            let mut points = vec![start];
            let mut cur = start;
            loop {
                visited[e] = true;
                cur = other(e, cur);
                points.push(cur);
                if is_vertex[cur as usize] || cur == start {
                    break;
                }
                let inc = &incident[cur as usize];
                e = if inc[0] == e { inc[1] } else { inc[0] };
            }
            Edge {
                points,
                faces: feature[e].1.clone(),
            }
        };
        let mut edges = Vec::new();
        for v in 0..mesh.vertices.len() as u32 {
            if is_vertex[v as usize] {
                for &e in &incident[v as usize] {
                    if !visited[e] {
                        edges.push(walk(&mut visited, v, e));
                    }
                }
            }
        }
        for e in 0..feature.len() {
            if !visited[e] {
                edges.push(walk(&mut visited, feature[e].0.0, e));
            }
        }

        let vertices = (0..mesh.vertices.len() as u32)
            .filter(|&v| is_vertex[v as usize])
            .map(|point| Vertex { point })
            .collect();
        Geometry {
            mesh,
            triangle_face,
            faces,
            edges,
            vertices,
        }
    }
}
