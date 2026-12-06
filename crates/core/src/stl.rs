use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use crate::geometry::bvh::Bvh;
use crate::geometry::{cross, dot, edge_triangles, sub, triangle_normals};

type Point = [f64; 3];

#[derive(Clone)]
pub struct Mesh {
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum StlError {
    Empty,
    Truncated,
    InvalidNumber,
    VertexCountNotMultipleOf3,
}

impl fmt::Display for StlError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            StlError::Empty => "the file contains no triangles",
            StlError::Truncated => "the file ends before the last vertex",
            StlError::InvalidNumber => "the file contains an invalid number",
            StlError::VertexCountNotMultipleOf3 => "the number of vertices is not a multiple of 3",
        })
    }
}

impl std::error::Error for StlError {}

pub fn parse(bytes: &[u8]) -> Result<Mesh, StlError> {
    let points = if is_binary(bytes) {
        parse_binary(bytes)
    } else {
        parse_ascii(bytes)?
    };
    if points.is_empty() {
        return Err(StlError::Empty);
    }
    if points.len() % 3 != 0 {
        return Err(StlError::VertexCountNotMultipleOf3);
    }
    let mut mesh = merge(&points);
    orient(&mut mesh);
    Ok(mesh)
}

/// Barycentric coordinates of `p` in the triangle `[a, b, c]`.
pub fn barycentric(vertices: &[Point], [a, b, c]: [u32; 3], p: Point) -> [f64; 3] {
    let [a, b, c] = [a, b, c].map(|v| vertices[v as usize]);
    let n = cross(sub(b, a), sub(c, a));
    let u = dot(cross(sub(b, p), sub(c, p)), n) / dot(n, n);
    let v = dot(cross(sub(c, p), sub(a, p)), n) / dot(n, n);
    [u, v, 1.0 - u - v]
}

fn orientation(vertices: &[Point], n: Point, [a, b, c]: [u32; 3]) -> f64 {
    let [a, b, c] = [a, b, c].map(|v| vertices[v as usize]);
    dot(cross(sub(b, a), sub(c, a)), n)
}

fn crosses(vertices: &[Point], n: Point, [a, b]: [u32; 2], [p, q]: [u32; 2]) -> bool {
    let side = |a, b, c| orientation(vertices, n, [a, b, c]);
    side(a, b, p) * side(a, b, q) < 0.0 && side(p, q, a) * side(p, q, b) < 0.0
}

fn centroid(vertices: &[Point], tri: [u32; 3]) -> Point {
    [0, 1, 2].map(|k| tri.iter().map(|&v| vertices[v as usize][k]).sum::<f64>() / 3.0)
}

fn split_edge(mesh: &mut Mesh, a: u32, b: u32, v: u32) {
    for t in 0..mesh.triangles.len() {
        let tri = mesh.triangles[t];
        if let Some(k) = (0..3).find(|&k| {
            let edge = [tri[k], tri[(k + 1) % 3]];
            edge == [a, b] || edge == [b, a]
        }) {
            let [x, y, z] = [0, 1, 2].map(|i| tri[(k + i) % 3]);
            mesh.triangles[t] = [x, v, z];
            mesh.triangles.push([v, y, z]);
        }
    }
}

/// Joins faces that face each other across a gap narrower than the bounding box diagonal / 1000, as a printer fuses them.
/// Returns the narrowest joined gap and its position. The mesh does not change if a gap can not be joined.
pub fn fuse_gaps(mesh: &mut Mesh) -> Option<(f64, Point)> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let tol = dot(sub(hi, lo), sub(hi, lo)).sqrt() / 1000.0;
    let bvh = Bvh::new(mesh);
    let normals = triangle_normals(&mesh.vertices, &mesh.triangles);
    let hits: Vec<Option<(f64, usize)>> = mesh
        .triangles
        .iter()
        .enumerate()
        .map(|(t, &tri)| {
            let (gap, hit) = bvh.ray(mesh, centroid(&mesh.vertices, tri), normals[t])?;
            let hit = hit as usize;
            (gap < tol
                && dot(normals[hit], normals[t]) < -0.9
                && !mesh.triangles[hit].iter().any(|v| tri.contains(v)))
            .then_some((gap, hit))
        })
        .collect();
    // Of two faces that face each other, only the one with the positive normal moves.
    let contacts: Vec<([u32; 3], Point, Point, f64)> = (0..mesh.triangles.len())
        .filter_map(|t| {
            let (gap, hit) = hits[t]?;
            let positive = normals[t] > [0.0; 3];
            (hits[hit].is_none() || positive).then_some((
                mesh.triangles[t],
                normals[hit],
                mesh.vertices[mesh.triangles[hit][0] as usize],
                gap,
            ))
        })
        .collect();
    let &(tri, _, _, gap) = contacts.iter().min_by(|a, b| a.3.total_cmp(&b.3))?;
    let position = centroid(&mesh.vertices, tri);
    let original = mesh.clone();
    if fuse(mesh, contacts, tol) {
        *mesh = crate::geometry::simplify::compact(mesh.clone());
        Some((gap, position))
    } else {
        *mesh = original;
        None
    }
}

fn fuse(mesh: &mut Mesh, mut contacts: Vec<([u32; 3], Point, Point, f64)>, tol: f64) -> bool {
    let eps = tol * 1e-6;
    let on_plane = |vertices: &[Point], tri: [u32; 3], n: Point, p0: Point| {
        orientation(vertices, n, tri) > 0.0
            && tri
                .iter()
                .all(|&v| dot(sub(vertices[v as usize], p0), n).abs() < eps)
    };
    let mut planes = BTreeMap::new();
    for &(tri, n, p0, _) in &contacts {
        for v in tri {
            let p = mesh.vertices[v as usize];
            let d = dot(sub(p, p0), n);
            if d.abs() > 2.0 * tol {
                return false;
            }
            mesh.vertices[v as usize] = [0, 1, 2].map(|k| p[k] - d * n[k]);
            planes.entry(v).or_insert((n, p0));
        }
    }
    let mut weld = HashMap::new();
    for (&v, &(n, p0)) in &planes {
        let p = mesh.vertices[v as usize];
        let Some((t, u)) = (0..mesh.triangles.len())
            .filter(|&t| {
                !mesh.triangles[t].contains(&v)
                    && on_plane(&mesh.vertices, mesh.triangles[t], n, p0)
            })
            .map(|t| (t, barycentric(&mesh.vertices, mesh.triangles[t], p)))
            .find(|(_, u)| u.iter().all(|&x| x > -1e-9))
        else {
            return false;
        };
        let tri = mesh.triangles[t];
        match (0..3).filter(|&k| u[k] < 1e-9).collect::<Vec<_>>()[..] {
            [] => {
                mesh.triangles[t] = [tri[0], tri[1], v];
                mesh.triangles.push([tri[1], tri[2], v]);
                mesh.triangles.push([tri[2], tri[0], v]);
            }
            [k] => split_edge(mesh, tri[(k + 1) % 3], tri[(k + 2) % 3], v),
            _ => {
                let k = (0..3).max_by(|&i, &j| u[i].total_cmp(&u[j])).unwrap();
                weld.insert(v, tri[k]);
            }
        }
    }
    let remap = |tri: [u32; 3]| tri.map(|v| *weld.get(&v).unwrap_or(&v));
    for tri in &mut mesh.triangles {
        *tri = remap(*tri);
    }
    mesh.triangles
        .retain(|&[a, b, c]| a != b && b != c && c != a);
    for contact in &mut contacts {
        contact.0 = remap(contact.0);
    }
    let mut boundary: BTreeMap<[u32; 2], (usize, Point, Point)> = BTreeMap::new();
    for &(tri, n, p0, _) in &contacts {
        for k in 0..3 {
            let mut edge = [tri[k], tri[(k + 1) % 3]];
            edge.sort_unstable();
            boundary.entry(edge).or_insert((0, n, p0)).0 += 1;
        }
    }
    // Ceiling: every flip scans all triangles. Upgrade: an edge map if large contact regions become common.
    for (&[a, b], &(_, n, p0)) in boundary.iter().filter(|(_, e)| e.0 == 1) {
        loop {
            let plane: Vec<usize> = (0..mesh.triangles.len())
                .filter(|&t| on_plane(&mesh.vertices, mesh.triangles[t], n, p0))
                .collect();
            if plane
                .iter()
                .any(|&t| mesh.triangles[t].contains(&a) && mesh.triangles[t].contains(&b))
            {
                break;
            }
            let vertices = &mesh.vertices;
            let triangles = &mesh.triangles;
            let flip = plane
                .iter()
                .flat_map(|&t| (0..3).map(move |k| (t, k)))
                .find_map(|(t, k)| {
                    let [p, q, r] = [0, 1, 2].map(|i| triangles[t][(k + i) % 3]);
                    if !crosses(vertices, n, [a, b], [p, q]) {
                        return None;
                    }
                    let (o, s) = plane.iter().find_map(|&o| {
                        let k = (0..3)
                            .find(|&k| [triangles[o][k], triangles[o][(k + 1) % 3]] == [q, p])?;
                        Some((o, triangles[o][(k + 2) % 3]))
                    })?;
                    crosses(vertices, n, [p, q], [r, s]).then_some((t, o, [p, q, r, s]))
                });
            let Some((t, o, [p, q, r, s])) = flip else {
                return false;
            };
            mesh.triangles[t] = [p, s, r];
            mesh.triangles[o] = [s, q, r];
        }
    }
    let vertices = &mesh.vertices;
    mesh.triangles.retain(|&tri| {
        !contacts.iter().any(|&(contact, n, p0, _)| {
            contact.iter().all(|v| tri.contains(v))
                || on_plane(vertices, tri, n, p0)
                    && barycentric(vertices, contact, centroid(vertices, tri))
                        .iter()
                        .all(|&u| u > -1e-9)
        })
    });
    let mut directed = HashSet::new();
    mesh.triangles
        .iter()
        .all(|tri| (0..3).all(|k| directed.insert([tri[k], tri[(k + 1) % 3]])))
        && edge_triangles(&mesh.triangles)
            .values()
            .all(|t| t.len() == 2)
}

/// Makes adjacent triangles consistent and each connected component outward-facing.
pub fn orient(mesh: &mut Mesh) {
    let n = mesh.triangles.len();
    let mut adjacent = vec![Vec::new(); n];
    for (&(a, b), tris) in &edge_triangles(&mesh.triangles) {
        if let &[t1, t2] = &tris[..] {
            adjacent[t1 as usize].push((t2 as usize, a, b));
            adjacent[t2 as usize].push((t1 as usize, a, b));
        }
    }
    let forward =
        |tri: &[u32; 3], a: u32, b: u32| (0..3).any(|k| tri[k] == a && tri[(k + 1) % 3] == b);
    let mut seen = vec![false; n];
    for seed in 0..n {
        if seen[seed] {
            continue;
        }
        seen[seed] = true;
        let mut component = vec![seed];
        let mut i = 0;
        while i < component.len() {
            let t = component[i];
            for &(u, a, b) in &adjacent[t] {
                if !seen[u] {
                    seen[u] = true;
                    if forward(&mesh.triangles[t], a, b) == forward(&mesh.triangles[u], a, b) {
                        mesh.triangles[u].swap(1, 2);
                    }
                    component.push(u);
                }
            }
            i += 1;
        }
        let p = |i: u32| mesh.vertices[i as usize];
        let volume: f64 = component
            .iter()
            .map(|&t| {
                let [a, b, c] = mesh.triangles[t];
                dot(p(a), cross(p(b), p(c))) / 6.0
            })
            .sum();
        if volume < 0.0 {
            for &t in &component {
                mesh.triangles[t].swap(1, 2);
            }
        }
    }
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes.len() >= 84
        && 84 + 50 * u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as u64
            == bytes.len() as u64
}

fn parse_binary(bytes: &[u8]) -> Vec<[f64; 3]> {
    bytes[84..]
        .as_chunks::<50>()
        .0
        .iter()
        .flat_map(|t| t[12..48].as_chunks::<4>().0.as_chunks::<3>().0)
        .map(|p| p.map(|c| f32::from_le_bytes(c) as f64))
        .collect()
}

fn parse_ascii(bytes: &[u8]) -> Result<Vec<[f64; 3]>, StlError> {
    let mut tokens = bytes
        .split(|b| b.is_ascii_whitespace())
        .filter(|t| !t.is_empty());
    let mut points = Vec::new();
    while let Some(token) = tokens.next() {
        if token != b"vertex" {
            continue;
        }
        let mut p = [0.0; 3];
        for c in &mut p {
            let t = tokens.next().ok_or(StlError::Truncated)?;
            *c = std::str::from_utf8(t)
                .ok()
                .and_then(|s| s.parse().ok())
                .ok_or(StlError::InvalidNumber)?;
        }
        points.push(p);
    }
    Ok(points)
}

fn merge(points: &[[f64; 3]]) -> Mesh {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let diag = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt();
    let tol = (1e-9 * diag).max(f64::MIN_POSITIVE);
    // Ceiling: points that straddle a cell boundary are not merged. Upgrade: also check the neighbour cells.
    let mut index: HashMap<[i64; 3], u32> = HashMap::new();
    let mut vertices = Vec::new();
    let ids: Vec<u32> = points
        .iter()
        .map(|p| {
            *index
                .entry(p.map(|c| (c / tol).round() as i64))
                .or_insert_with(|| {
                    vertices.push(*p);
                    vertices.len() as u32 - 1
                })
        })
        .collect();
    let triangles = ids
        .as_chunks::<3>()
        .0
        .iter()
        .copied()
        .filter(|&[a, b, c]| {
            let p = |i: u32| vertices[i as usize];
            let n = cross(sub(p(b), p(a)), sub(p(c), p(a)));
            dot(n, n).sqrt() > tol * diag
        })
        .collect();
    Mesh {
        vertices,
        triangles,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_ascii_and_binary() {
        let mesh = parse(include_bytes!("../tests/data/cube_ascii.stl")).unwrap();
        assert_eq!((mesh.vertices.len(), mesh.triangles.len()), (8, 12));

        let mut bytes = b"solid binary".to_vec();
        bytes.resize(80, 0);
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
        let binary = parse(&bytes).unwrap();
        assert_eq!((binary.vertices.len(), binary.triangles.len()), (8, 12));
    }

    #[test]
    fn bracket_binary() {
        parse(include_bytes!("../../../assets/bracket.stl")).unwrap();
    }

    #[test]
    fn errors() {
        assert_eq!(parse(b"solid x endsolid x").err(), Some(StlError::Empty));
        assert_eq!(parse(b"vertex 1 2").err(), Some(StlError::Truncated));
        assert_eq!(parse(b"vertex 1 a 3").err(), Some(StlError::InvalidNumber));
        let mesh =
            parse(b"vertex 0 0 0 vertex 1 0 0 vertex 2 0 0 vertex 0 0 0 vertex 1 0 0 vertex 0 1 0");
        assert_eq!(mesh.unwrap().triangles, vec![[0, 1, 3]]);
    }
}
