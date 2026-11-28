use std::collections::HashMap;
use std::fmt;

use crate::geometry::{cross, dot, edge_triangles, sub};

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
        let mesh = parse(include_bytes!("../../../assets/cube_ascii.stl")).unwrap();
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
