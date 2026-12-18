use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use robust::{Coord3D, orient3d};

use crate::geometry::bvh::Bvh;
use crate::geometry::{bodies, cross, dot, edge_triangles, sub, triangle_normals};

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
    NothingLeft,
    Holes(usize),
    NonManifold(usize),
    NotOriented,
    NoVolume,
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

const REPAIR: &str = "Repair the STL file in your CAD tool";

impl fmt::Display for StlError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            StlError::Empty => f.write_str("the file contains no triangles"),
            StlError::Truncated => f.write_str("the file ends before the last vertex"),
            StlError::InvalidNumber => f.write_str("the file contains an invalid number"),
            StlError::VertexCountNotMultipleOf3 => {
                f.write_str("the number of vertices is not a multiple of 3")
            }
            StlError::NothingLeft => f.write_str(
                "no triangles are left after the removal of the triangles that are not valid",
            ),
            StlError::Holes(n) => write!(
                f,
                "the part has {} that cannot be closed. {REPAIR}",
                plural(*n, "hole")
            ),
            StlError::NonManifold(n) => write!(
                f,
                "the part has {} with three or more faces. {REPAIR}",
                plural(*n, "edge")
            ),
            StlError::NotOriented => {
                write!(f, "the part has no consistent inside and outside. {REPAIR}")
            }
            StlError::NoVolume => write!(f, "the part has no volume. {REPAIR}"),
        }
    }
}

impl std::error::Error for StlError {}

/// What `load` changed or found, as notes for the user.
#[derive(Default)]
struct Repairs {
    non_finite: usize,
    degenerate: usize,
    duplicate: usize,
    inner: usize,
    welded: usize,
    holes: usize,
    nested: usize,
    intersecting: usize,
}

impl Repairs {
    fn notes(&self) -> Vec<String> {
        [
            (
                self.non_finite,
                "Removed {} with invalid coordinates.",
                "triangle",
            ),
            (self.degenerate, "Removed {} with no area.", "triangle"),
            (self.duplicate, "Removed {}.", "duplicate triangle"),
            (
                self.inner,
                "Removed {} between touching shells.",
                "inner triangle",
            ),
            (self.welded, "Joined {} at open edges.", "near point"),
            (self.holes, "Closed {}.", "hole"),
            (
                self.nested,
                "The part has {} inside other shells. The mesh fills them with material.",
                "shell",
            ),
            (
                self.intersecting,
                "The part has {} that intersect other triangles. The mesh can fail there.",
                "triangle",
            ),
        ]
        .into_iter()
        .filter(|&(n, _, _)| n > 0)
        .map(|(n, text, word)| text.replace("{}", &plural(n, word)))
        .collect()
    }
}

pub fn parse(bytes: &[u8]) -> Result<Mesh, StlError> {
    load(bytes).map(|(mesh, _)| mesh)
}

/// Reads an STL file and repairs it into a closed, outward-oriented solid. Also returns notes about the repairs.
pub fn load(bytes: &[u8]) -> Result<(Mesh, Vec<String>), StlError> {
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
    let mut repairs = Repairs::default();
    let finite: Vec<Point> = points
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|tri| tri.as_flattened().iter().all(|c| c.is_finite()))
        .flatten()
        .copied()
        .collect();
    repairs.non_finite = (points.len() - finite.len()) / 3;
    let mut mesh = merge(&finite);
    let diag = diagonal(&mesh.vertices);
    repairs.welded = weld(&mut mesh, 1e-6 * diag);
    mesh.triangles
        .retain(|&[a, b, c]| a != b && b != c && c != a);
    repairs.degenerate = finite.len() / 3 - mesh.triangles.len();
    dedup(&mut mesh, &mut repairs);
    if mesh.triangles.is_empty() {
        return Err(StlError::NothingLeft);
    }
    orient(&mut mesh);
    let edges = edge_triangles(&mesh.triangles);
    let non_manifold = edges.values().filter(|t| t.len() > 2).count();
    if non_manifold > 0 {
        return Err(StlError::NonManifold(non_manifold));
    }
    let open = close_holes(&mut mesh, 0.1 * diag, &mut repairs);
    if open > 0 {
        return Err(StlError::Holes(open));
    }
    orient(&mut mesh);
    let mut directed = HashSet::new();
    if !mesh
        .triangles
        .iter()
        .all(|tri| (0..3).all(|k| directed.insert([tri[k], tri[(k + 1) % 3]])))
    {
        return Err(StlError::NotOriented);
    }
    let p = |i: u32| mesh.vertices[i as usize];
    let volume: f64 = mesh
        .triangles
        .iter()
        .map(|&[a, b, c]| dot(p(a), cross(p(b), p(c))) / 6.0)
        .sum();
    if volume <= 1e-12 * diag.powi(3) {
        return Err(StlError::NoVolume);
    }
    check_shells(&mesh, &mut repairs);
    Ok((mesh, repairs.notes()))
}

fn diagonal(points: &[Point]) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    dot(sub(hi, lo), sub(hi, lo)).sqrt()
}

/// Joins the points on open edges that are nearer than `tol` to each other. Returns the number of joined points.
fn weld(mesh: &mut Mesh, tol: f64) -> usize {
    let open: BTreeSet<u32> = edge_triangles(&mesh.triangles)
        .into_iter()
        .filter(|(_, t)| t.len() == 1)
        .flat_map(|((a, b), _)| [a, b])
        .collect();
    let cell = |p: Point| p.map(|c| (c / tol).floor() as i64);
    let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    for &v in &open {
        cells
            .entry(cell(mesh.vertices[v as usize]))
            .or_default()
            .push(v);
    }
    let mut target = HashMap::new();
    for &v in &open {
        if target.contains_key(&v) {
            continue;
        }
        let p = mesh.vertices[v as usize];
        let c = cell(p);
        for d in 0..27 {
            let key = [c[0] + d % 3 - 1, c[1] + d / 3 % 3 - 1, c[2] + d / 9 - 1];
            for &w in cells.get(&key).into_iter().flatten() {
                let q = sub(mesh.vertices[w as usize], p);
                if w > v && dot(q, q) <= tol * tol {
                    target.entry(w).or_insert(v);
                }
            }
        }
    }
    for tri in &mut mesh.triangles {
        *tri = tri.map(|v| *target.get(&v).unwrap_or(&v));
    }
    target.len()
}

/// Removes repeated triangles. Two copies with opposite directions are an inner wall between touching shells, so both go.
// Ceiling: the direction decides, so a repeated triangle with a flipped direction in a file without consistent directions
// leaves a hole that `close_holes` then closes.
fn dedup(mesh: &mut Mesh, repairs: &mut Repairs) {
    let mut groups: HashMap<[u32; 3], (Vec<usize>, Vec<usize>)> = HashMap::new();
    for (t, &tri) in mesh.triangles.iter().enumerate() {
        let mut key = tri;
        key.sort_unstable();
        let group = groups.entry(key).or_default();
        if (0..3).any(|k| [tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]] == key) {
            group.0.push(t);
        } else {
            group.1.push(t);
        }
    }
    let mut keep = vec![true; mesh.triangles.len()];
    for (forward, backward) in groups.values() {
        let pairs = forward.len().min(backward.len());
        let rest = if forward.len() > pairs {
            forward
        } else {
            backward
        };
        repairs.inner += 2 * pairs;
        repairs.duplicate += rest.len().saturating_sub(pairs + 1);
        for &t in forward
            .iter()
            .chain(backward)
            .filter(|&&t| Some(&t) != rest.get(pairs))
        {
            keep[t] = false;
        }
    }
    let mut keep = keep.into_iter();
    mesh.triangles
        .retain(|_| keep.next().expect("each triangle has a flag"));
}

/// Closes the holes with a perimeter up to `max_perimeter`. Returns the number of holes that stay open.
// Ceiling: a fan from the centroid can fold on a large concave hole, so only small holes close.
fn close_holes(mesh: &mut Mesh, max_perimeter: f64, repairs: &mut Repairs) -> usize {
    let mut next = BTreeMap::new();
    let mut pinched = HashSet::new();
    for (&(a, b), t) in &edge_triangles(&mesh.triangles) {
        let tri = mesh.triangles[t[0] as usize];
        let (a, b) = if (0..3).any(|k| [tri[k], tri[(k + 1) % 3]] == [a, b]) {
            (a, b)
        } else {
            (b, a)
        };
        if t.len() == 1 && next.insert(a, b).is_some() {
            pinched.insert(a);
        }
    }
    let mut open = 0;
    let mut seen = HashSet::new();
    for &start in next.keys() {
        if !seen.insert(start) {
            continue;
        }
        let mut hole = vec![start];
        let closed = loop {
            match next.get(hole.last().expect("a hole starts with a vertex")) {
                Some(&v) if v == start => break true,
                Some(&v) if seen.insert(v) => hole.push(v),
                _ => break false,
            }
        };
        let p = |i: usize| mesh.vertices[hole[i % hole.len()] as usize];
        let perimeter: f64 = (0..hole.len())
            .map(|i| dot(sub(p(i + 1), p(i)), sub(p(i + 1), p(i))).sqrt())
            .sum();
        if !closed || perimeter > max_perimeter || hole.iter().any(|v| pinched.contains(v)) {
            open += 1;
            continue;
        }
        repairs.holes += 1;
        if let &[a, b, c] = &hole[..] {
            mesh.triangles.push([a, c, b]);
            continue;
        }
        let center =
            [0, 1, 2].map(|k| (0..hole.len()).map(|i| p(i)[k]).sum::<f64>() / hole.len() as f64);
        let c = mesh.vertices.len() as u32;
        mesh.vertices.push(center);
        for i in 0..hole.len() {
            mesh.triangles
                .push([hole[(i + 1) % hole.len()], hole[i], c]);
        }
    }
    open
}

fn coord([x, y, z]: Point) -> Coord3D<f64> {
    Coord3D { x, y, z }
}

/// True if the segment `p -> q` crosses the inside of the triangle.
fn pierces(p: Point, q: Point, [a, b, c]: [Point; 3]) -> bool {
    let side = |x| orient3d(coord(a), coord(b), coord(c), coord(x));
    let edge = |u, v| orient3d(coord(p), coord(q), coord(u), coord(v));
    let (sp, sq) = (side(p), side(q));
    let s = [edge(a, b), edge(b, c), edge(c, a)];
    (sp > 0.0 && sq < 0.0 || sp < 0.0 && sq > 0.0)
        && (s.iter().all(|&x| x > 0.0) || s.iter().all(|&x| x < 0.0))
}

/// Counts the shells inside other shells and the triangles that intersect other triangles.
fn check_shells(mesh: &Mesh, repairs: &mut Repairs) {
    let bvh = Bvh::new(mesh);
    let p = |v: u32| mesh.vertices[v as usize];
    let body = bodies(&mesh.vertices, &mesh.triangles);
    let mut first = BTreeMap::new();
    for (t, &b) in body.iter().enumerate() {
        first.entry(b).or_insert(t);
    }
    let normals = triangle_normals(&mesh.vertices, &mesh.triangles);
    let depth = 1e-6 * diagonal(&mesh.vertices);
    // Just inside a face, the own shell gives a winding number of 1 and each enclosing shell adds 1.
    repairs.nested = first
        .values()
        .filter(|&&t| {
            let c = centroid(&mesh.vertices, mesh.triangles[t]);
            bvh.winding_number(mesh, [0, 1, 2].map(|k| c[k] - depth * normals[t][k])) > 1.5
        })
        .count();
    repairs.intersecting = (0..mesh.triangles.len() as u32)
        .filter(|&t| {
            let tri = mesh.triangles[t as usize];
            bvh.nearby_candidates(mesh, t, 0.0).into_iter().any(|o| {
                let other = mesh.triangles[o as usize];
                let cross = |x: [u32; 3], y: [u32; 3]| {
                    (0..3).any(|k| pierces(p(x[k]), p(x[(k + 1) % 3]), y.map(p)))
                };
                !other.iter().any(|v| tri.contains(v)) && (cross(tri, other) || cross(other, tri))
            })
        })
        .count();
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
    let tol = diagonal(&mesh.vertices) / 1000.0;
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
                let k = (0..3)
                    .max_by(|&i, &j| u[i].total_cmp(&u[j]))
                    .expect("the range of 3 axes is not empty");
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

/// The binary STL file of `mesh`.
pub fn binary(mesh: &Mesh) -> Vec<u8> {
    let mut bytes = vec![0; 80];
    bytes.extend((mesh.triangles.len() as u32).to_le_bytes());
    for triangle in &mesh.triangles {
        let [a, b, c] = triangle.map(|v| mesh.vertices[v as usize]);
        let normal = cross(sub(b, a), sub(c, a));
        let length = dot(normal, normal).sqrt();
        let normal = normal.map(|value| if length > 0.0 { value / length } else { 0.0 });
        for point in [normal, a, b, c] {
            for value in point {
                bytes.extend((value as f32).to_le_bytes());
            }
        }
        bytes.extend([0, 0]);
    }
    bytes
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes.len() >= 84
        && 84
            + 50 * u32::from_le_bytes(bytes[80..84].try_into().expect("the range has 4 bytes"))
                as u64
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
    let diag = diagonal(points);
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
        let mesh = parse(include_bytes!("../../tests/data/cube_ascii.stl")).unwrap();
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
        let (_, notes) = load(include_bytes!("../../../../assets/bracket.stl")).unwrap();
        assert!(notes.is_empty());
    }

    #[test]
    fn errors() {
        assert_eq!(parse(b"solid x endsolid x").err(), Some(StlError::Empty));
        assert_eq!(parse(b"vertex 1 2").err(), Some(StlError::Truncated));
        assert_eq!(parse(b"vertex 1 a 3").err(), Some(StlError::InvalidNumber));
        let mesh =
            parse(b"vertex 0 0 0 vertex 1 0 0 vertex 2 0 0 vertex 0 0 0 vertex 1 0 0 vertex 0 1 0");
        assert_eq!(mesh.err(), Some(StlError::Holes(1)));
    }

    fn ascii(triangles: &[[Point; 3]]) -> Vec<u8> {
        triangles
            .iter()
            .flatten()
            .map(|[x, y, z]| format!("vertex {x} {y} {z}\n"))
            .collect::<String>()
            .into_bytes()
    }

    fn corners(mesh: &Mesh) -> Vec<[Point; 3]> {
        mesh.triangles
            .iter()
            .map(|tri| tri.map(|v| mesh.vertices[v as usize]))
            .collect()
    }

    fn cube(f: impl Fn(Point) -> Point) -> Vec<[Point; 3]> {
        corners(&parse(include_bytes!("../../tests/data/cube_ascii.stl")).unwrap())
            .into_iter()
            .map(|tri| tri.map(|p| f(p.map(|c| (c + 1.0) / 2.0))))
            .collect()
    }

    fn notes(triangles: &[[Point; 3]]) -> Result<(usize, Vec<String>), StlError> {
        load(&ascii(triangles)).map(|(mesh, notes)| (mesh.triangles.len(), notes))
    }

    #[test]
    fn removes_bad_triangles() {
        let unit = cube(|p| p);
        let bad = |c: f64| [[c, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let with = |extra: &[[Point; 3]]| [&unit[..], extra].concat();
        let note = |text: &str| Ok((12, vec![text.to_string()]));
        assert_eq!(
            notes(&with(&[bad(f64::NAN)])),
            note("Removed 1 triangle with invalid coordinates.")
        );
        assert_eq!(
            notes(&with(&[bad(f64::INFINITY), bad(f64::NEG_INFINITY)])),
            note("Removed 2 triangles with invalid coordinates.")
        );
        assert_eq!(
            notes(&with(&[
                [[0.0; 3], [0.5; 3], [1.0; 3]],
                [[0.0; 3], [0.0; 3], [1.0; 3]]
            ])),
            note("Removed 2 triangles with no area.")
        );
        assert_eq!(notes(&with(&unit)), note("Removed 12 duplicate triangles."));
        assert_eq!(
            notes(&[
                [[0.0; 3], [1.0; 3], [2.0; 3]],
                [[f64::NAN; 3], [0.0; 3], [1.0, 0.0, 0.0]]
            ])
            .err(),
            Some(StlError::NothingLeft)
        );
    }

    #[test]
    fn joins_touching_shells_and_rejects_non_manifold_edges() {
        let mirror = cube(|[x, y, z]| [2.0 - x, y, z]);
        let mirror: Vec<_> = mirror.into_iter().map(|[a, b, c]| [a, c, b]).collect();
        assert_eq!(
            notes(&[cube(|p| p), mirror].concat()),
            Ok((
                20,
                vec!["Removed 4 inner triangles between touching shells.".to_string()]
            ))
        );
        let corner = cube(|[x, y, z]| [x + 1.0, y + 1.0, z]);
        assert_eq!(
            notes(&[cube(|p| p), corner].concat()).err(),
            Some(StlError::NonManifold(1))
        );
    }

    #[test]
    fn closes_small_holes_only() {
        let bracket = corners(&parse(include_bytes!("../../../../assets/bracket.stl")).unwrap());
        assert_eq!(
            notes(&bracket[1..]),
            Ok((bracket.len(), vec!["Closed 1 hole.".to_string()]))
        );
        let unit = cube(|p| p);
        let open: Vec<_> = unit
            .iter()
            .copied()
            .filter(|tri| tri.iter().any(|p| p[2] != 0.0))
            .collect();
        let error = notes(&open).unwrap_err();
        assert_eq!(error, StlError::Holes(1));
        assert_eq!(
            error.to_string(),
            "the part has 1 hole that cannot be closed. Repair the STL file in your CAD tool"
        );
    }

    #[test]
    fn finds_nested_and_intersecting_shells() {
        let unit = cube(|p| p);
        let inner = cube(|p| p.map(|c| 0.25 + 0.5 * c));
        assert_eq!(
            notes(&[&unit[..], &inner].concat()).unwrap().1,
            ["The part has 1 shell inside other shells. The mesh fills them with material."]
        );
        let shifted = cube(|[x, y, z]| [x + 0.5, y + 0.3, z + 0.2]);
        assert!(
            notes(&[unit, shifted].concat())
                .unwrap()
                .1
                .iter()
                .any(|note| note.contains("intersect"))
        );
    }
}
