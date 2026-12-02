pub mod bvh;
pub mod simplify;

use std::collections::{BTreeMap, BTreeSet};

use crate::stl::Mesh;

/// Maximum angle between the normals of two adjacent triangles of the same face
/// (30° between normals = 150° dihedral angle).
pub const FACE_ANGLE_DEG: f64 = 30.0;
/// Maximum turning angle between two consecutive segments of the same edge.
pub const EDGE_ANGLE_DEG: f64 = 30.0;

#[derive(Clone)]
pub struct Face {
    pub triangles: Vec<u32>,
}

/// `points`: mesh vertex polyline, closed loop if first == last.
/// `faces`: one adjacent face id per triangle, sorted, with duplicates kept
/// (1 = open boundary, 3+ = non-manifold).
#[derive(Clone)]
pub struct Edge {
    pub points: Vec<u32>,
    pub faces: Vec<u32>,
}

#[derive(Clone)]
pub struct Vertex {
    pub point: u32,
}

#[derive(Clone)]
pub struct Geometry {
    pub mesh: Mesh,
    pub triangle_face: Vec<u32>,
    pub faces: Vec<Face>,
    pub edges: Vec<Edge>,
    pub vertices: Vec<Vertex>,
    /// STL edges with sorted vertex ids that simplification makes smooth.
    pub smoothed_edges: BTreeSet<(u32, u32)>,
}

pub struct RenderMesh {
    /// 3 per render vertex.
    pub positions: Vec<f32>,
    /// 3 per render vertex, unit.
    pub normals: Vec<f32>,
    /// 3 per triangle, same order as `mesh.triangles`.
    pub indices: Vec<u32>,
    /// 1 per render vertex.
    pub face_ids: Vec<u32>,
    /// 6 per segment (2 end points).
    pub edge_positions: Vec<f32>,
    /// 1 per segment end point, index in `Geometry::edges`.
    pub edge_ids: Vec<u32>,
}

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    a.map(|c| c / n)
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn triangle_normals(positions: &[[f64; 3]], triangles: &[[u32; 3]]) -> Vec<[f64; 3]> {
    let p = |i: u32| positions[i as usize];
    triangles
        .iter()
        .map(|&[a, b, c]| unit(cross(sub(p(b), p(a)), sub(p(c), p(a)))))
        .collect()
}

/// Undirected mesh edge `(min, max)` -> incident triangles.
pub(crate) fn edge_triangles(triangles: &[[u32; 3]]) -> BTreeMap<(u32, u32), Vec<u32>> {
    let mut map: BTreeMap<(u32, u32), Vec<u32>> = BTreeMap::new();
    for (t, tri) in triangles.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            map.entry((a.min(b), a.max(b))).or_default().push(t as u32);
        }
    }
    map
}

/// Body label per triangle, from 0. A body is a connected triangle set. An inward shell (a cavity)
/// joins the smallest outward shell around it.
pub(crate) fn bodies(vertices: &[[f64; 3]], triangles: &[[u32; 3]]) -> Vec<u32> {
    let mut parent: Vec<u32> = (0..vertices.len() as u32).collect();
    fn root(parent: &mut [u32], mut v: u32) -> u32 {
        while parent[v as usize] != v {
            parent[v as usize] = parent[parent[v as usize] as usize];
            v = parent[v as usize];
        }
        v
    }
    for tri in triangles {
        for &v in &tri[1..] {
            let (a, b) = (root(&mut parent, tri[0]), root(&mut parent, v));
            parent[a.max(b) as usize] = a.min(b);
        }
    }
    let mut label = vec![u32::MAX; vertices.len()];
    /// Signed volume, bounding box and triangles.
    type Shell = (f64, [f64; 3], [f64; 3], Vec<usize>);
    let mut shells: Vec<Shell> = Vec::new();
    let body: Vec<u32> = triangles
        .iter()
        .enumerate()
        .map(|(t, tri)| {
            let r = root(&mut parent, tri[0]) as usize;
            if label[r] == u32::MAX {
                label[r] = shells.len() as u32;
                shells.push((0.0, [f64::INFINITY; 3], [f64::NEG_INFINITY; 3], Vec::new()));
            }
            let shell = &mut shells[label[r] as usize];
            let [a, b, c] = tri.map(|v| vertices[v as usize]);
            shell.0 += dot(a, cross(b, c));
            for p in [a, b, c] {
                for k in 0..3 {
                    shell.1[k] = shell.1[k].min(p[k]);
                    shell.2[k] = shell.2[k].max(p[k]);
                }
            }
            shell.3.push(t);
            label[r]
        })
        .collect();
    let inside = |outer: &Shell, p: [f64; 3]| {
        (0..3).all(|k| outer.1[k] <= p[k] && p[k] <= outer.2[k])
            && outer
                .3
                .iter()
                .map(|&t| bvh::solid_angle(p, triangles[t].map(|v| vertices[v as usize])))
                .sum::<f64>()
                > 2.0 * std::f64::consts::PI
    };
    let joined: Vec<u32> = (0..shells.len())
        .map(|s| {
            let sample = vertices[triangles[shells[s].3[0]][0] as usize];
            (0..shells.len())
                .filter(|&o| shells[s].0 < 0.0 && shells[o].0 > 0.0 && inside(&shells[o], sample))
                .min_by(|&a, &b| shells[a].0.total_cmp(&shells[b].0))
                .unwrap_or(s) as u32
        })
        .collect();
    let mut dense = vec![u32::MAX; shells.len()];
    let mut count = 0;
    body.iter()
        .map(|&s| {
            let j = joined[s as usize] as usize;
            if dense[j] == u32::MAX {
                dense[j] = count;
                count += 1;
            }
            dense[j]
        })
        .collect()
}

/// Splits render vertices at STL faces. Normals are angle-weighted inside each face.
pub fn render_surface(
    positions: &[[f64; 3]],
    triangles: &[[u32; 3]],
    triangle_face: &[u32],
) -> RenderMesh {
    let p = |i: u32| positions[i as usize];
    let normals = triangle_normals(positions, triangles);
    let cos_face = FACE_ANGLE_DEG.to_radians().cos();
    let corner = |t: u32, v: u32| {
        3 * t as usize + triangles[t as usize].iter().position(|&w| w == v).unwrap()
    };
    let mut parent: Vec<usize> = (0..3 * triangles.len()).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (&(a, b), tris) in &edge_triangles(triangles) {
        if let &[t1, t2] = &tris[..]
            && triangle_face[t1 as usize] == triangle_face[t2 as usize]
            && dot(normals[t1 as usize], normals[t2 as usize]) >= cos_face
        {
            for v in [a, b] {
                let (r1, r2) = (
                    find(&mut parent, corner(t1, v)),
                    find(&mut parent, corner(t2, v)),
                );
                parent[r1] = r2;
            }
        }
    }

    let mut out = RenderMesh {
        positions: Vec::new(),
        normals: Vec::new(),
        indices: Vec::with_capacity(3 * triangles.len()),
        face_ids: Vec::new(),
        edge_positions: Vec::new(),
        edge_ids: Vec::new(),
    };
    let mut render_vertex = vec![u32::MAX; parent.len()];
    let mut sums: Vec<[f64; 3]> = Vec::new();
    for (t, tri) in triangles.iter().enumerate() {
        for k in 0..3 {
            let root = find(&mut parent, 3 * t + k);
            if render_vertex[root] == u32::MAX {
                render_vertex[root] = sums.len() as u32;
                sums.push([0.0; 3]);
                out.positions.extend(p(tri[k]).map(|c| c as f32));
                out.face_ids.push(triangle_face[t]);
            }
            let r = render_vertex[root];
            out.indices.push(r);
            let e1 = sub(p(tri[(k + 1) % 3]), p(tri[k]));
            let e2 = sub(p(tri[(k + 2) % 3]), p(tri[k]));
            let angle = dot(cross(e1, e2), cross(e1, e2)).sqrt().atan2(dot(e1, e2));
            let s = &mut sums[r as usize];
            for i in 0..3 {
                s[i] += angle * normals[t][i];
            }
        }
    }
    out.normals = sums
        .into_iter()
        .flat_map(|s| unit(s).map(|c| c as f32))
        .collect();
    out
}

impl Geometry {
    pub fn from_mesh(mesh: Mesh) -> Self {
        let normals = triangle_normals(&mesh.vertices, &mesh.triangles);
        let edge_triangles = edge_triangles(&mesh.triangles);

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
        let mut face_count = 0;
        for seed in 0..mesh.triangles.len() as u32 {
            if triangle_face[seed as usize] != u32::MAX {
                continue;
            }
            let id = face_count;
            face_count += 1;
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
        }
        Self::from_faces(mesh, triangle_face)
    }

    pub fn from_faces(mesh: Mesh, triangle_face: Vec<u32>) -> Self {
        Self::from_faces_with_smoothed_edges(mesh, triangle_face, BTreeSet::new(), &BTreeSet::new())
    }

    /// `corners`: STL vertices that become geometry vertices.
    pub(crate) fn from_faces_with_smoothed_edges(
        mesh: Mesh,
        triangle_face: Vec<u32>,
        smoothed_edges: BTreeSet<(u32, u32)>,
        corners: &BTreeSet<u32>,
    ) -> Self {
        let p = |i: u32| mesh.vertices[i as usize];
        let edge_triangles = edge_triangles(&mesh.triangles);
        assert_eq!(triangle_face.len(), mesh.triangles.len());
        let mut grouped: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for (t, &face) in triangle_face.iter().enumerate() {
            grouped.entry(face).or_default().push(t as u32);
        }
        let remap: BTreeMap<u32, u32> = grouped
            .keys()
            .enumerate()
            .map(|(id, &face)| (face, id as u32))
            .collect();
        let triangle_face = triangle_face
            .iter()
            .map(|face| remap[face])
            .collect::<Vec<_>>();
        let faces = grouped
            .into_values()
            .map(|triangles| Face { triangles })
            .collect::<Vec<_>>();

        let normals = triangle_normals(&mesh.vertices, &mesh.triangles);
        let cos_face = FACE_ANGLE_DEG.to_radians().cos();
        let mut feature: Vec<((u32, u32), Vec<u32>)> = Vec::new();
        for (&e, tris) in &edge_triangles {
            let mut f: Vec<u32> = tris.iter().map(|&t| triangle_face[t as usize]).collect();
            f.sort_unstable();
            let sharp = tris.len() == 2
                && dot(normals[tris[0] as usize], normals[tris[1] as usize]) < cos_face;
            if !smoothed_edges.contains(&e) && (tris.len() != 2 || f[0] != f[1] || sharp) {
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
            .map(|v| {
                corners.contains(&v)
                    || match incident[v as usize][..] {
                        [] => false,
                        [e0, e1] => {
                            let d0 = unit(sub(p(v), p(other(e0, v))));
                            let d1 = unit(sub(p(other(e1, v)), p(v)));
                            feature[e0].1 != feature[e1].1 || dot(d0, d1) < cos_edge
                        }
                        _ => true,
                    }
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
            smoothed_edges,
        }
    }

    pub fn render(&self) -> RenderMesh {
        let mut out = render_surface(
            &self.mesh.vertices,
            &self.mesh.triangles,
            &self.triangle_face,
        );
        let p = |i: u32| self.mesh.vertices[i as usize];
        for (id, edge) in self.edges.iter().enumerate() {
            for w in edge.points.windows(2) {
                out.edge_positions
                    .extend(w.iter().flat_map(|&v| p(v).map(|c| c as f32)));
                out.edge_ids.extend([id as u32; 2]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::render_surface;

    #[test]
    fn surface_vertices_split_at_stl_faces() {
        let positions = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
        ];
        let triangles = [[0, 1, 2], [0, 3, 1]];
        let merged = render_surface(&positions, &triangles, &[0, 0]);
        let split = render_surface(&positions, &triangles, &[0, 1]);
        assert_eq!(merged.positions.len(), 12);
        assert_eq!(
            merged.normals,
            vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0]
        );
        assert_eq!(split.positions.len(), 18);
        assert_eq!(split.indices, vec![0, 1, 2, 3, 4, 5]);
    }
}
