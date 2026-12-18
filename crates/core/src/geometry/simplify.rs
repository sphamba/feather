use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::bvh::{Bvh, intersect};
use super::{
    Edge, FACE_ANGLE_DEG, Face, Geometry, Vertex, cross, dot, edge_triangles, sub,
    triangle_normals, unit,
};
use crate::io::stl::Mesh;

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    norm(sub(a, b))
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

pub(crate) fn diagonal(mesh: &Mesh) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    dist(lo, hi)
}

fn bounding_diagonal(mesh: &Mesh, points: impl Iterator<Item = u32>) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in points.map(|i| mesh.vertices[i as usize]) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if lo[0] == f64::INFINITY {
        0.0
    } else {
        dist(lo, hi)
    }
}

pub(crate) fn vertex_triangles(mesh: &Mesh) -> Vec<Vec<u32>> {
    let mut incident = vec![Vec::new(); mesh.vertices.len()];
    for (t, tri) in mesh.triangles.iter().enumerate() {
        for &v in tri {
            incident[v as usize].push(t as u32);
        }
    }
    incident
}

fn set_triangle(mesh: &mut Mesh, incident: &mut Vec<Vec<u32>>, t: u32, tri: [u32; 3]) {
    if let Some(old) = mesh.triangles.get_mut(t as usize) {
        for v in std::mem::replace(old, tri) {
            incident[v as usize].retain(|&s| s != t);
        }
    } else {
        mesh.triangles.push(tri);
    }
    incident.resize(mesh.vertices.len(), Vec::new());
    for v in tri {
        let list = &mut incident[v as usize];
        if let Err(i) = list.binary_search(&t) {
            list.insert(i, t);
        }
    }
}

fn edge_triangles_at(mesh: &Mesh, incident: &[Vec<u32>], a: u32, b: u32) -> Vec<u32> {
    incident[a as usize]
        .iter()
        .flat_map(|&t| {
            let tri = mesh.triangles[t as usize];
            (0..3)
                .filter(move |&k| key(tri[k], tri[(k + 1) % 3]) == key(a, b))
                .map(move |_| t)
        })
        .collect()
}

fn neighbours(mesh: &Mesh, incident: &[Vec<u32>], v: u32) -> BTreeSet<u32> {
    incident[v as usize]
        .iter()
        .flat_map(|&t| mesh.triangles[t as usize])
        .filter(|&w| w != v)
        .collect()
}

fn pinch(
    mesh: &Mesh,
    incident: &[Vec<u32>],
    triangle_face: &[u32],
    a: u32,
    b: u32,
    removed: &BTreeSet<u32>,
    closed_face: Option<u32>,
) -> bool {
    let incident = |v: u32| {
        let mut sums = BTreeMap::<u32, [f64; 3]>::new();
        for &t in &incident[v as usize] {
            let face = triangle_face[t as usize];
            if !removed.contains(&t) && Some(face) != closed_face {
                let [p, q, r] = mesh.triangles[t as usize].map(|i| mesh.vertices[i as usize]);
                let normal = cross(sub(q, p), sub(r, p));
                if norm(normal) <= 1e-9 * dot(sub(q, p), sub(q, p)).max(dot(sub(r, p), sub(r, p))) {
                    continue;
                }
                let normal = unit(normal);
                let sum = sums.entry(face).or_insert([0.0; 3]);
                for k in 0..3 {
                    sum[k] += normal[k];
                }
            }
        }
        sums
    };
    let at_a = incident(a);
    let at_b = incident(b);
    at_a.values().any(|n1| {
        at_b.values()
            .any(|n2| dot(*n1, *n2) <= -0.5 * norm(*n1) * norm(*n2))
    })
}

#[allow(clippy::too_many_arguments)]
fn can_collapse(
    mesh: &Mesh,
    incident: &[Vec<u32>],
    triangle_face: &[u32],
    scale: f64,
    a: u32,
    b: u32,
    position: [f64; 3],
    closed_face: Option<u32>,
) -> bool {
    if a == b {
        return false;
    }
    let removed = edge_triangles_at(mesh, incident, a, b);
    if removed.len() != 2 {
        return false;
    }
    let opposite: BTreeSet<u32> = removed
        .iter()
        .map(|&t| {
            *mesh.triangles[t as usize]
                .iter()
                .find(|&&v| v != a && v != b)
                .expect("a triangle has 3 distinct nodes")
        })
        .collect();
    if neighbours(mesh, incident, a)
        .intersection(&neighbours(mesh, incident, b))
        .copied()
        .collect::<BTreeSet<_>>()
        != opposite
    {
        return false;
    }
    let removed: BTreeSet<_> = removed.into_iter().collect();
    if pinch(mesh, incident, triangle_face, a, b, &removed, closed_face) {
        return false;
    }
    for &t in incident[a as usize].iter().chain(&incident[b as usize]) {
        if removed.contains(&t) {
            continue;
        }
        let tri = mesh.triangles[t as usize];
        let old = tri.map(|i| mesh.vertices[i as usize]);
        let new = tri.map(|i| {
            if i == a || i == b {
                position
            } else {
                mesh.vertices[i as usize]
            }
        });
        let n0 = cross(sub(old[1], old[0]), sub(old[2], old[0]));
        let n1 = cross(sub(new[1], new[0]), sub(new[2], new[0]));
        let (l0, l1) = (norm(n0), norm(n1));
        if l1 <= scale * scale * 1e-12 {
            continue;
        }
        let limit = if Some(triangle_face[t as usize]) == closed_face {
            0.0
        } else {
            0.5
        };
        if l0 == 0.0 || dot(n0, n1) < limit * l0 * l1 {
            return false;
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn collapse(
    mesh: &mut Mesh,
    incident: &mut Vec<Vec<u32>>,
    triangle_face: &[u32],
    scale: f64,
    a: u32,
    b: u32,
    position: [f64; 3],
    closed_face: Option<u32>,
) -> bool {
    if !can_collapse(
        mesh,
        incident,
        triangle_face,
        scale,
        a,
        b,
        position,
        closed_face,
    ) {
        return false;
    }
    for t in std::mem::take(&mut incident[a as usize]) {
        let tri = mesh.triangles[t as usize].map(|v| if v == a { b } else { v });
        set_triangle(mesh, incident, t, tri);
        if dead(tri) {
            for v in tri {
                incident[v as usize].retain(|&s| s != t);
            }
        }
    }
    mesh.vertices[b as usize] = position;
    true
}

fn dead(tri: [u32; 3]) -> bool {
    tri[0] == tri[1] || tri[1] == tri[2] || tri[2] == tri[0]
}

fn restore(
    mesh: &mut Mesh,
    incident: &mut Vec<Vec<u32>>,
    triangle_face: &mut Vec<u32>,
    saved: BTreeMap<u32, [u32; 3]>,
    vertex_count: usize,
    triangle_count: usize,
) {
    for (t, tri) in saved {
        if (t as usize) < triangle_count {
            set_triangle(mesh, incident, t, tri);
        }
    }
    for tri in &mesh.triangles[triangle_count..] {
        for v in tri {
            incident[*v as usize].retain(|&s| (s as usize) < triangle_count);
        }
    }
    mesh.vertices.truncate(vertex_count);
    mesh.triangles.truncate(triangle_count);
    triangle_face.truncate(triangle_count);
    incident.truncate(vertex_count);
}

fn normals(mesh: &Mesh, incident: &[Vec<u32>], labels: &[u32], v: u32) -> BTreeMap<u32, [f64; 3]> {
    let mut sums = BTreeMap::<u32, [f64; 3]>::new();
    for &t in &incident[v as usize] {
        let tri = mesh.triangles[t as usize];
        let k = tri
            .iter()
            .position(|&i| i == v)
            .expect("the vertex is in its incident triangle");
        let [p, q, r] = [0, 1, 2].map(|j| mesh.vertices[tri[(k + j) % 3] as usize]);
        let n = cross(sub(q, p), sub(r, p));
        let length = norm(n);
        if length == 0.0 {
            continue;
        }
        let angle = length.atan2(dot(sub(q, p), sub(r, p)));
        let sum = sums.entry(labels[t as usize]).or_insert([0.0; 3]);
        for k in 0..3 {
            sum[k] += n[k] * angle / length;
        }
    }
    sums.retain(|_, n| norm(*n) > 0.0);
    sums.values_mut().for_each(|n| *n = unit(*n));
    sums
}

/// Least-squares point of the planes `(normal, point)`, from `start`. Directions with no
/// constraint (an eigenvalue below that of two planes at 20°) keep the `start` coordinate.
/// Returns the point and the number of constrained directions, or `None` if a plane is
/// farther than `tolerance`.
fn plane_point(
    planes: &[([f64; 3], [f64; 3])],
    start: [f64; 3],
    tolerance: f64,
) -> Option<([f64; 3], usize)> {
    let mut matrix = [[0.0; 3]; 3];
    let mut rhs = [0.0; 3];
    for &(n, p) in planes {
        let d = dot(n, sub(p, start));
        for i in 0..3 {
            rhs[i] += n[i] * d;
            for j in 0..3 {
                matrix[i][j] += n[i] * n[j];
            }
        }
    }
    let mut vectors = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..30 {
        let (p, q) = [(0, 1), (0, 2), (1, 2)]
            .into_iter()
            .max_by(|&(a, b), &(c, d)| matrix[a][b].abs().total_cmp(&matrix[c][d].abs()))
            .expect("a 3 by 3 matrix has off-diagonal terms");
        if matrix[p][q].abs() <= 1e-14 {
            break;
        }
        let tau = (matrix[q][q] - matrix[p][p]) / (2.0 * matrix[p][q]);
        let t = if tau >= 0.0 { 1.0 } else { -1.0 } / (tau.abs() + (1.0 + tau * tau).sqrt());
        let c = 1.0 / (1.0 + t * t).sqrt();
        let s = t * c;
        for row in &mut matrix {
            let (kp, kq) = (row[p], row[q]);
            row[p] = c * kp - s * kq;
            row[q] = s * kp + c * kq;
        }
        for k in 0..3 {
            let (pk, qk) = (matrix[p][k], matrix[q][k]);
            matrix[p][k] = c * pk - s * qk;
            matrix[q][k] = s * pk + c * qk;
            let (vp, vq) = (vectors[k][p], vectors[k][q]);
            vectors[k][p] = c * vp - s * vq;
            vectors[k][q] = s * vp + c * vq;
        }
    }
    let mut point = start;
    let mut rank = 0;
    for k in 0..3 {
        let lambda = matrix[k][k];
        if lambda >= 1.0 - 20f64.to_radians().cos() {
            let v = [vectors[0][k], vectors[1][k], vectors[2][k]];
            let step = dot(v, rhs) / lambda;
            for i in 0..3 {
                point[i] += v[i] * step;
            }
            rank += 1;
        }
    }
    planes
        .iter()
        .all(|&(n, p)| dot(n, sub(point, p)).abs() <= tolerance)
        .then_some((point, rank))
}

fn split(
    mesh: &mut Mesh,
    incident: &mut Vec<Vec<u32>>,
    triangle_face: &mut Vec<u32>,
    a: u32,
    b: u32,
    p: [f64; 3],
) -> Option<u32> {
    let triangles = edge_triangles_at(mesh, incident, a, b);
    if triangles.is_empty() {
        return None;
    }
    let m = mesh.vertices.len() as u32;
    mesh.vertices.push(p);
    for t in triangles {
        let tri = mesh.triangles[t as usize];
        let c = *tri
            .iter()
            .find(|&&v| v != a && v != b)
            .expect("a triangle has 3 distinct nodes");
        let forward = (0..3).any(|k| tri[k] == a && tri[(k + 1) % 3] == b);
        let pair = if forward {
            [[a, m, c], [m, b, c]]
        } else {
            [[b, m, c], [m, a, c]]
        };
        set_triangle(mesh, incident, t, pair[0]);
        set_triangle(mesh, incident, mesh.triangles.len() as u32, pair[1]);
        triangle_face.push(triangle_face[t as usize]);
    }
    Some(m)
}

pub(crate) fn compact(mesh: Mesh) -> Mesh {
    compact_kept(mesh).0
}

/// `compact`, and the old index of each triangle that stays.
fn compact_kept(mesh: Mesh) -> (Mesh, Vec<u32>) {
    let scale = diagonal(&mesh).max(1.0);
    let mut welded = HashMap::new();
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    let mut kept = Vec::new();
    for (t, tri) in mesh.triangles.into_iter().enumerate() {
        let mut new = [0; 3];
        for (k, &v) in tri.iter().enumerate() {
            let p = mesh.vertices[v as usize];
            let code = p.map(|c| if c == 0.0 { 0.0 } else { c }.to_bits());
            new[k] = *welded.entry(code).or_insert_with(|| {
                vertices.push(p);
                vertices.len() as u32 - 1
            });
        }
        if new[0] == new[1] || new[1] == new[2] || new[2] == new[0] {
            continue;
        }
        let p = new.map(|i| vertices[i as usize]);
        let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        if norm(n) > scale * scale * 1e-12 {
            triangles.push(new);
            kept.push(t as u32);
        }
    }
    (
        Mesh {
            vertices,
            triangles,
        },
        kept,
    )
}

/// True if, after `compact`, the triangles at `points` have closed edges and cross no other
/// triangle.
fn intact(mesh: &Mesh, points: impl Iterator<Item = [f64; 3]>) -> bool {
    let code = |p: [f64; 3]| p.map(|c| if c == 0.0 { 0.0 } else { c }.to_bits());
    let points: HashSet<_> = points.map(code).collect();
    let corners = |t: &[u32; 3]| t.map(|v| mesh.vertices[v as usize]);
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in mesh
        .triangles
        .iter()
        .map(corners)
        .filter(|c| c.iter().any(|&p| points.contains(&code(p))))
        .flatten()
    {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    // A triangle that shares an edge with a changed triangle or crosses it overlaps their box.
    let mesh = compact(Mesh {
        vertices: mesh.vertices.clone(),
        triangles: mesh
            .triangles
            .iter()
            .copied()
            .filter(|t| {
                let c = corners(t);
                (0..3).all(|k| c.iter().any(|p| p[k] <= hi[k]) && c.iter().any(|p| p[k] >= lo[k]))
            })
            .collect(),
    });
    let changed: BTreeSet<u32> = (0..mesh.triangles.len() as u32)
        .filter(|&t| {
            mesh.triangles[t as usize]
                .iter()
                .any(|&v| points.contains(&code(mesh.vertices[v as usize])))
        })
        .collect();
    let edges = edge_triangles(&mesh.triangles);
    let closed = changed.iter().all(|&t| {
        let tri = mesh.triangles[t as usize];
        (0..3).all(|k| edges[&key(tri[k], tri[(k + 1) % 3])].len() == 2)
    });
    let bvh = Bvh::new(&mesh);
    let at = |t: u32| mesh.triangles[t as usize].map(|v| mesh.vertices[v as usize]);
    let pierces = |a: [[f64; 3]; 3], b| {
        (0..3).any(|k| {
            intersect(a[k], sub(a[(k + 1) % 3], a[k]), b).is_some_and(|s| (0.0..=1.0).contains(&s))
        })
    };
    closed
        && changed.iter().all(|&t| {
            let tri = mesh.triangles[t as usize];
            bvh.nearby_candidates(&mesh, t, 0.0).into_iter().all(|s| {
                mesh.triangles[s as usize].iter().any(|v| tri.contains(v))
                    || !pierces(at(t), at(s)) && !pierces(at(s), at(t))
            })
        })
}

fn touched(incident: &[Vec<u32>], points: impl Iterator<Item = u32>) -> BTreeSet<u32> {
    points
        .flat_map(|v| incident[v as usize].iter().copied())
        .collect()
}

struct Close {
    c: u32,
    p: u32,
    q: u32,
    target: [f64; 3],
    closed_face: u32,
    delta: f64,
    touched: BTreeSet<u32>,
}

pub(crate) fn polyline_length(mesh: &Mesh, points: &[u32]) -> f64 {
    points
        .windows(2)
        .map(|w| dist(mesh.vertices[w[0] as usize], mesh.vertices[w[1] as usize]))
        .sum()
}

fn feature_graph(geometry: &Geometry, size: f64) -> BTreeMap<u32, Vec<(u32, f64)>> {
    let mut graph = BTreeMap::new();
    for edge in &geometry.edges {
        for w in edge.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let length = dist(
                geometry.mesh.vertices[a as usize],
                geometry.mesh.vertices[b as usize],
            );
            if length >= size {
                graph.entry(a).or_insert_with(Vec::new).push((b, length));
                graph.entry(b).or_insert_with(Vec::new).push((a, length));
            }
        }
    }
    graph
}

fn feature_distances(
    graph: &BTreeMap<u32, Vec<(u32, f64)>>,
    start: u32,
    limit: f64,
) -> BTreeMap<u32, f64> {
    let mut distances = BTreeMap::from([(start, 0.0)]);
    let mut visited = BTreeSet::new();
    loop {
        let next = distances
            .iter()
            .filter(|(v, d)| !visited.contains(*v) && **d <= limit)
            .min_by(|a, b| a.1.total_cmp(b.1).then_with(|| a.0.cmp(b.0)))
            .map(|(&v, &d)| (v, d));
        let Some((v, d)) = next else {
            break;
        };
        visited.insert(v);
        for &(w, length) in graph.get(&v).into_iter().flatten() {
            let candidate = d + length;
            if candidate <= limit && candidate < *distances.get(&w).unwrap_or(&f64::INFINITY) {
                distances.insert(w, candidate);
            }
        }
    }
    distances
}

fn same_face(a: &Edge, b: &Edge) -> bool {
    a.faces.iter().any(|f| b.faces.contains(f))
}

fn close_operations(geometry: &Geometry, size: f64) -> Vec<Close> {
    let graph = feature_graph(geometry, size);
    let incident = vertex_triangles(&geometry.mesh);
    let mut distance_cache = BTreeMap::new();
    let mut operations = Vec::new();
    for (edge_id, edge) in geometry.edges.iter().enumerate() {
        let count = if edge.points[0] == *edge.points.last().expect("an edge has points") {
            edge.points.len() - 1
        } else {
            edge.points.len()
        };
        for &c in &edge.points[..count] {
            let position = geometry.mesh.vertices[c as usize];
            let mut best: Option<Close> = None;
            for (other_id, other) in geometry.edges.iter().enumerate() {
                if edge_id == other_id || !same_face(edge, other) {
                    continue;
                }
                for segment in other.points.windows(2) {
                    let [p, q] = [segment[0], segment[1]];
                    if c == p || c == q {
                        continue;
                    }
                    let (pp, qq) = (
                        geometry.mesh.vertices[p as usize],
                        geometry.mesh.vertices[q as usize],
                    );
                    let direction = sub(qq, pp);
                    let length2 = dot(direction, direction);
                    if length2 == 0.0 {
                        continue;
                    }
                    let t = (dot(sub(position, pp), direction) / length2).clamp(0.0, 1.0);
                    let projection = [0, 1, 2].map(|k| pp[k] + t * direction[k]);
                    let delta = dist(position, projection);
                    if delta >= size {
                        continue;
                    }
                    let distances = distance_cache
                        .entry(c)
                        .or_insert_with(|| feature_distances(&graph, c, 3.0 * size));
                    let path = (distances.get(&p).unwrap_or(&f64::INFINITY) + dist(projection, pp))
                        .min(distances.get(&q).unwrap_or(&f64::INFINITY) + dist(projection, qq));
                    let path = if path > 3.0 * size {
                        f64::INFINITY
                    } else {
                        path
                    };
                    if delta >= path / 3.0 {
                        continue;
                    }
                    let target = if dist(projection, pp) < size / 4.0 {
                        pp
                    } else if dist(projection, qq) < size / 4.0 {
                        qq
                    } else {
                        projection
                    };
                    let closed_face = *edge
                        .faces
                        .iter()
                        .find(|&&face| other.faces.contains(&face))
                        .expect("the edges of a closed loop share a face");
                    let candidate = Close {
                        c,
                        p,
                        q,
                        target,
                        closed_face,
                        delta,
                        touched: BTreeSet::new(),
                    };
                    if best.as_ref().is_none_or(|old| {
                        (candidate.delta, candidate.c, candidate.p, candidate.q)
                            < (old.delta, old.c, old.p, old.q)
                    }) {
                        best = Some(candidate);
                    }
                }
            }
            if let Some(mut operation) = best {
                operation.touched = touched(&incident, [c, operation.p, operation.q].into_iter());
                operations.push(operation);
            }
        }
    }
    operations.sort_by(|a, b| {
        a.delta
            .total_cmp(&b.delta)
            .then_with(|| (a.c, a.p, a.q).cmp(&(b.c, b.p, b.q)))
    });
    operations
}

struct Short {
    points: Vec<u32>,
    target_first: bool,
    touched: BTreeSet<u32>,
}

fn short_operations(geometry: &Geometry, size: f64) -> Vec<Short> {
    let incident = vertex_triangles(&geometry.mesh);
    let mut valence = BTreeMap::new();
    for edge in &geometry.edges {
        for &v in [
            &edge.points[0],
            edge.points.last().expect("an edge has points"),
        ] {
            *valence.entry(v).or_insert(0) += 1;
        }
    }
    geometry
        .edges
        .iter()
        .filter(|edge| {
            edge.points[0] != *edge.points.last().expect("an edge has points")
                && polyline_length(&geometry.mesh, &edge.points) < size
        })
        .map(|edge| {
            let first = edge.points[0];
            let last = *edge.points.last().expect("an edge has points");
            let first_key = (valence.get(&first).copied().unwrap_or(0), !first);
            let last_key = (valence.get(&last).copied().unwrap_or(0), !last);
            Short {
                points: edge.points.clone(),
                target_first: first_key >= last_key,
                touched: touched(&incident, edge.points.iter().copied()),
            }
        })
        .collect()
}

fn segment_distance(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub(b, a);
    let t = (dot(sub(p, a), d) / dot(d, d).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
    dist(p, [0, 1, 2].map(|k| a[k] + t * d[k]))
}

type Boundaries = Vec<BTreeMap<u32, Vec<(u32, u32)>>>;

fn boundaries(edges: &BTreeMap<(u32, u32), Vec<u32>>, labels: &[u32], count: usize) -> Boundaries {
    let mut boundaries = vec![BTreeMap::new(); count];
    for (&(a, b), triangles) in edges {
        if let &[s, t] = &triangles[..] {
            let (l, m) = (labels[s as usize], labels[t as usize]);
            if l != m {
                boundaries[l as usize]
                    .entry(m)
                    .or_insert_with(Vec::new)
                    .push((a, b));
                boundaries[m as usize]
                    .entry(l)
                    .or_insert_with(Vec::new)
                    .push((a, b));
            }
        }
    }
    boundaries
}

/// The largest distance from a point on the boundary with one neighbour to the boundary with an
/// other neighbour, or a value of `size` or more. The points are the vertices, where the segments
/// at the vertex do not count, and the segment midpoints.
fn width(mesh: &Mesh, boundary: &BTreeMap<u32, Vec<(u32, u32)>>, size: f64) -> f64 {
    let p = |v: u32| mesh.vertices[v as usize];
    let sides: Vec<_> = boundary.values().collect();
    if sides.len() < 2 {
        return f64::INFINITY;
    }
    let mut width = 0.0;
    for (i, from) in sides.iter().enumerate() {
        for &(a, b) in from.iter() {
            let middle = [0, 1, 2].map(|k| (p(a)[k] + p(b)[k]) / 2.0);
            for (x, at) in [(p(a), a), (p(b), b), (middle, u32::MAX)] {
                let nearest = sides
                    .iter()
                    .enumerate()
                    .filter(|&(j, _)| j != i)
                    .flat_map(|(_, to)| to.iter())
                    .filter(|&&(c, d)| c != at && d != at)
                    .map(|&(c, d)| segment_distance(x, p(c), p(d)))
                    .try_fold(f64::INFINITY, |m, d| (d > width).then(|| m.min(d)));
                width = nearest.map_or(width, |d| d.max(width));
                if width >= size {
                    return width;
                }
            }
        }
    }
    width
}

/// Moves the vertices of a thin strip to the planes of the faces around it, then removes the
/// flat strip triangles. Returns false, with no change, if this is not possible.
#[allow(clippy::too_many_arguments)]
fn sharpen(
    mesh: &mut Mesh,
    incident: &mut Vec<Vec<u32>>,
    labels: &mut Vec<u32>,
    triangles: &[u32],
    width: &[f64],
    smooth: &BTreeSet<(u32, u32)>,
    scale: f64,
    size: f64,
    keep: &dyn Fn(&Mesh) -> bool,
) -> bool {
    let strip: BTreeSet<u32> = triangles.iter().map(|&t| labels[t as usize]).collect();
    let limit = strip.iter().map(|&l| width[l as usize]).fold(0.0, f64::max);
    let reach = (1.1 * limit).min(size);
    let points: BTreeSet<u32> = triangles
        .iter()
        .flat_map(|&t| mesh.triangles[t as usize])
        .collect();
    let mut links = BTreeMap::<u32, BTreeSet<u32>>::new();
    for &t in triangles {
        let tri = mesh.triangles[t as usize];
        for k in 0..3 {
            links.entry(tri[k]).or_default().insert(tri[(k + 1) % 3]);
            links.entry(tri[(k + 1) % 3]).or_default().insert(tri[k]);
        }
    }
    let p = |mesh: &Mesh, v: u32| mesh.vertices[v as usize];
    let mut targets = BTreeMap::new();
    for &v in &points {
        let mut nearest = BTreeMap::<u32, ((f64, f64), u32)>::new();
        let mut seen = BTreeSet::from([v]);
        let mut stack = vec![v];
        while let Some(w) = stack.pop() {
            for &t in &incident[w as usize] {
                let l = labels[t as usize];
                let tri = mesh.triangles[t as usize].map(|i| p(mesh, i));
                let d = (0..3)
                    .map(|k| segment_distance(p(mesh, v), tri[k], tri[(k + 1) % 3]))
                    .fold(f64::INFINITY, f64::min);
                if width[l as usize] > limit && d < reach {
                    let e = nearest.entry(l).or_insert(((d, f64::INFINITY), w));
                    e.0.0 = e.0.0.min(d);
                    if dist(p(mesh, v), p(mesh, w)) < e.0.1 {
                        (e.0.1, e.1) = (dist(p(mesh, v), p(mesh, w)), w);
                    }
                }
            }
            for &x in &links[&w] {
                if segment_distance(p(mesh, v), p(mesh, w), p(mesh, x)) < reach && seen.insert(x) {
                    stack.push(x);
                }
            }
        }
        let mut planes: Vec<_> = nearest
            .iter()
            .filter_map(|(&l, &(d, w))| {
                normals(mesh, incident, labels, w)
                    .get(&l)
                    .map(|&n| (d, l, (n, p(mesh, w))))
            })
            .collect();
        planes.sort_by(|a, b| a.0.0.total_cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)));
        let mut kept: Vec<usize> = Vec::new();
        for (i, &(_, l, (normal, _))) in planes.iter().enumerate() {
            if kept.iter().all(|&j| {
                let (_, k, (n, _)) = planes[j];
                !smooth.contains(&key(k, l)) && dot(n, normal) < 20f64.to_radians().cos()
            }) {
                kept.push(i);
            }
        }
        let planes: Vec<_> = kept.into_iter().map(|i| planes[i].2).collect();
        let Some(target) = (2..=planes.len()).rev().find_map(|n| {
            plane_point(&planes[..n], p(mesh, v), 1e-3 * size)
                .filter(|&(x, rank)| rank >= 2 && dist(x, p(mesh, v)) <= size)
        }) else {
            return false;
        };
        targets.insert(v, target);
    }
    let old: BTreeMap<u32, [f64; 3]> = points.iter().map(|&v| (v, p(mesh, v))).collect();
    for (&v, &(x, _)) in &targets {
        mesh.vertices[v as usize] = x;
    }
    let epsilon = scale * scale * 1e-12;
    let area = |mesh: &Mesh, t: u32| {
        let [a, b, c] = mesh.triangles[t as usize].map(|i| mesh.vertices[i as usize]);
        norm(cross(sub(b, a), sub(c, a)))
    };
    let around = touched(incident, points.iter().copied());
    let turned = around.iter().any(|&t| {
        if strip.contains(&labels[t as usize]) {
            return false;
        }
        let tri = mesh.triangles[t as usize];
        let [a, b, c] = tri.map(|i| *old.get(&i).unwrap_or(&mesh.vertices[i as usize]));
        let [d, e, f] = tri.map(|i| mesh.vertices[i as usize]);
        let (n0, n1) = (cross(sub(b, a), sub(c, a)), cross(sub(e, d), sub(f, d)));
        let (l0, l1) = (norm(n0), norm(n1));
        l1 > epsilon && (l0 == 0.0 || dot(n0, n1) < 0.5 * l0 * l1)
    });
    let (vertex_count, triangle_count) = (mesh.vertices.len(), mesh.triangles.len());
    let old_labels: Vec<(u32, u32)> = triangles.iter().map(|&t| (t, labels[t as usize])).collect();
    let closed = *strip.first().expect("the strip has a face");
    for &t in triangles {
        labels[t as usize] = closed;
    }
    let mut saved = BTreeMap::new();
    let rank = |v: u32| targets.get(&v).map_or(4, |&(_, r)| r);
    let mut work: Vec<u32> = around.iter().copied().collect();
    let mut budget = 20 * work.len() + 100;
    let welded = !turned
        && 'weld: {
            while let Some(t) = work.pop() {
                budget -= 1;
                if budget == 0 {
                    break 'weld false;
                }
                let tri = mesh.triangles[t as usize];
                if dead(tri) || !strip.contains(&labels[t as usize]) && area(mesh, t) > epsilon {
                    continue;
                }
                let edge = |k: usize| (tri[k], tri[(k + 1) % 3]);
                let lengths = [0, 1, 2].map(|k| dist(p(mesh, tri[k]), p(mesh, tri[(k + 1) % 3])));
                let length = |k: usize| lengths[k];
                let order = |a: &usize, b: &usize| length(*a).total_cmp(&length(*b));
                let shortest = (0..3).min_by(order).expect("a triangle has 3 edges");
                let mut kept = None;
                if length(shortest) <= size / 4.0 {
                    let (a, b) = edge(shortest);
                    let (a, b) = if rank(a) > rank(b) { (b, a) } else { (a, b) };
                    for &s in &incident[a as usize] {
                        saved.entry(s).or_insert(mesh.triangles[s as usize]);
                    }
                    let position = p(mesh, b);
                    if collapse(mesh, incident, labels, scale, a, b, position, Some(closed)) {
                        kept = Some(b);
                    }
                }
                let kept = match kept {
                    Some(kept) => kept,
                    None => {
                        let longest = (0..3).max_by(order).expect("a triangle has 3 edges");
                        let ((a, b), c) = (edge(longest), tri[(longest + 2) % 3]);
                        for &s in &incident[a as usize] {
                            saved.entry(s).or_insert(mesh.triangles[s as usize]);
                        }
                        let position = p(mesh, c);
                        let Some(m) = split(mesh, incident, labels, a, b, position) else {
                            break 'weld false;
                        };
                        if !collapse(mesh, incident, labels, scale, m, c, position, Some(closed)) {
                            break 'weld (0..labels.len() as u32).all(|t| {
                                let tri = mesh.triangles[t as usize];
                                !strip.contains(&labels[t as usize])
                                    || dead(tri)
                                    || (0..3).any(|k| p(mesh, tri[k]) == p(mesh, tri[(k + 1) % 3]))
                            });
                        }
                        c
                    }
                };
                work.extend(incident[kept as usize].iter().copied());
            }
            points
                .iter()
                .copied()
                .chain(vertex_count as u32..mesh.vertices.len() as u32)
                .all(|v| {
                    incident[v as usize]
                        .iter()
                        .all(|&t| !strip.contains(&labels[t as usize]) && area(mesh, t) > epsilon)
                })
                && (0..labels.len() as u32).all(|t| {
                    !strip.contains(&labels[t as usize]) || dead(mesh.triangles[t as usize])
                })
                && keep(mesh)
        }
        && intact(
            mesh,
            points
                .iter()
                .copied()
                .chain(vertex_count as u32..mesh.vertices.len() as u32)
                .map(|v| p(mesh, v)),
        );
    if !welded {
        restore(mesh, incident, labels, saved, vertex_count, triangle_count);
        for (v, x) in old {
            mesh.vertices[v as usize] = x;
        }
        for (t, l) in old_labels {
            labels[t as usize] = l;
        }
    }
    welded
}

struct Strips {
    mesh: Mesh,
    incident: Vec<Vec<u32>>,
    labels: Vec<u32>,
    /// The triangles around the strips that did not sharpen.
    kept: BTreeSet<u32>,
    sharpened: bool,
}

/// Sharpens the strips of `thin` faces, the narrowest first. The faces of a strip touch at smooth
/// edges.
fn sharpen_strips(
    geometry: &Geometry,
    edges: &BTreeMap<(u32, u32), Vec<u32>>,
    width: &[f64],
    thin: &[bool],
    size: f64,
    keep: &dyn Fn(&Mesh) -> bool,
) -> Strips {
    let mut mesh = geometry.mesh.clone();
    let mut incident = vertex_triangles(&mesh);
    let scale = diagonal(&mesh).max(1.0);
    let mut used = BTreeSet::new();
    let mut labels = geometry.triangle_face.clone();
    let mut parent: Vec<u32> = (0..thin.len() as u32).collect();
    let triangle_normals = triangle_normals(&mesh.vertices, &mesh.triangles);
    let mut smooth = BTreeSet::new();
    for triangles in edges.values() {
        if let &[s, t] = &triangles[..] {
            let (l, m) = (labels[s as usize], labels[t as usize]);
            if l != m
                && dot(triangle_normals[s as usize], triangle_normals[t as usize])
                    >= FACE_ANGLE_DEG.to_radians().cos()
            {
                smooth.insert(key(l, m));
                if thin[l as usize] && thin[m as usize] {
                    merge(&mut parent, l, m);
                }
            }
        }
    }
    let mut components = BTreeMap::<u32, Vec<u32>>::new();
    for (t, &l) in labels.iter().enumerate() {
        if thin[l as usize] {
            components
                .entry(root(&mut parent, l))
                .or_default()
                .push(t as u32);
        }
    }
    let strip_width = |triangles: &Vec<u32>| {
        triangles
            .iter()
            .map(|&t| width[labels[t as usize] as usize])
            .fold(0.0, f64::max)
    };
    let mut components: Vec<_> = components.into_values().collect();
    components.sort_by(|a, b| strip_width(a).total_cmp(&strip_width(b)));
    let mut sharpened = false;
    let mut kept = BTreeSet::new();
    for triangles in &components {
        let around = touched(
            &incident,
            triangles.iter().flat_map(|&t| mesh.triangles[t as usize]),
        );
        let points: BTreeSet<u32> = triangles
            .iter()
            .flat_map(|&t| mesh.triangles[t as usize])
            .collect();
        let points = &points;
        let near: BTreeSet<u32> = around
            .iter()
            .flat_map(|&t| {
                let tri = mesh.triangles[t as usize];
                let p = |v: u32| mesh.vertices[v as usize];
                tri.into_iter().filter(move |&u| {
                    tri.iter()
                        .any(|&q| points.contains(&q) && dist(p(u), p(q)) < size)
                })
            })
            .collect();
        if !used.is_disjoint(&near) {
            continue;
        }
        if sharpen(
            &mut mesh,
            &mut incident,
            &mut labels,
            triangles,
            width,
            &smooth,
            scale,
            size,
            keep,
        ) {
            used.extend(near);
            sharpened = true;
        } else {
            kept.extend(around);
        }
    }
    Strips {
        mesh,
        incident,
        labels,
        kept,
        sharpened,
    }
}

fn collapse_round(
    geometry: &Geometry,
    size: f64,
    keep: &dyn Fn(&Mesh) -> bool,
) -> Option<(Mesh, bool)> {
    let edges = edge_triangles(&geometry.mesh.triangles);
    let width: Vec<f64> = boundaries(&edges, &geometry.triangle_face, geometry.faces.len())
        .iter()
        .map(|b| width(&geometry.mesh, b, size))
        .collect();
    let thin: Vec<bool> = width.iter().map(|&w| w < size).collect();
    let Strips {
        mut mesh,
        mut incident,
        kept,
        sharpened,
        ..
    } = sharpen_strips(geometry, &edges, &width, &thin, size, keep);
    if sharpened {
        return Some((compact(mesh), true));
    }
    let scale = diagonal(&mesh).max(1.0);
    let mut used = kept;
    let mut triangle_face = geometry.triangle_face.clone();
    let mut changed = false;
    let position = |mesh: &Mesh,
                    incident: &[Vec<u32>],
                    triangle_face: &[u32],
                    points: &[u32],
                    target: u32,
                    closed: Option<u32>| {
        let planes: Vec<_> = points
            .iter()
            .flat_map(|&v| {
                normals(mesh, incident, triangle_face, v)
                    .into_iter()
                    .filter(|&(face, _)| Some(face) != closed)
                    .map(move |(_, n)| (n, mesh.vertices[v as usize]))
            })
            .collect();
        let start = mesh.vertices[target as usize];
        plane_point(&planes, start, 1e-3 * size)
            .filter(|&(x, _)| dist(x, start) <= size)
            .map_or(start, |(x, _)| x)
    };
    for operation in close_operations(geometry, size) {
        if !used.is_disjoint(&operation.touched) {
            continue;
        }
        let (vertex_count, triangle_count) = (mesh.vertices.len(), mesh.triangles.len());
        let saved = edge_triangles_at(&mesh, &incident, operation.p, operation.q)
            .into_iter()
            .map(|t| (t, mesh.triangles[t as usize]))
            .collect();
        let target = if operation.target == mesh.vertices[operation.p as usize] {
            operation.p
        } else if operation.target == mesh.vertices[operation.q as usize] {
            operation.q
        } else {
            split(
                &mut mesh,
                &mut incident,
                &mut triangle_face,
                operation.p,
                operation.q,
                operation.target,
            )
            .unwrap_or(u32::MAX)
        };
        if target != u32::MAX && {
            let x = position(
                &mesh,
                &incident,
                &triangle_face,
                &[operation.c, target],
                target,
                Some(operation.closed_face),
            );
            collapse(
                &mut mesh,
                &mut incident,
                &triangle_face,
                scale,
                operation.c,
                target,
                x,
                Some(operation.closed_face),
            )
        } {
            used.extend(operation.touched);
            changed = true;
        } else {
            restore(
                &mut mesh,
                &mut incident,
                &mut triangle_face,
                saved,
                vertex_count,
                triangle_count,
            );
        }
    }
    for operation in short_operations(geometry, size) {
        if !used.is_disjoint(&operation.touched) {
            continue;
        }
        let target = if operation.target_first {
            operation.points[0]
        } else {
            *operation.points.last().expect("an edge has points")
        };
        let order: Box<dyn Iterator<Item = u32>> = if operation.target_first {
            Box::new(operation.points[1..].iter().copied())
        } else {
            Box::new(
                operation.points[..operation.points.len() - 1]
                    .iter()
                    .rev()
                    .copied(),
            )
        };
        let x = position(
            &mesh,
            &incident,
            &triangle_face,
            &operation.points,
            target,
            None,
        );
        let mut applied = false;
        for point in order {
            if !collapse(
                &mut mesh,
                &mut incident,
                &triangle_face,
                scale,
                point,
                target,
                x,
                None,
            ) {
                break;
            }
            applied = true;
            changed = true;
        }
        if applied {
            used.extend(operation.touched);
        }
    }
    changed.then(|| (compact(mesh), false))
}

pub(crate) fn root(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}

pub(crate) fn merge(parent: &mut [u32], a: u32, b: u32) {
    let (a, b) = (root(parent, a), root(parent, b));
    if a != b {
        parent[b as usize] = a;
    }
}

fn face_diagonal(geometry: &Geometry, face: &Face) -> f64 {
    bounding_diagonal(
        &geometry.mesh,
        face.triangles
            .iter()
            .flat_map(|&t| geometry.mesh.triangles[t as usize]),
    )
}

fn merge_small_features(geometry: &Geometry, size: f64) -> Geometry {
    let small: Vec<bool> = geometry
        .faces
        .iter()
        .map(|face| face_diagonal(geometry, face) < size)
        .collect();
    merge_faces(geometry, &small, size)
}

/// Merges each `small` face into a neighbour face, and the two faces at a closed edge smaller than
/// `size`.
fn merge_faces(geometry: &Geometry, small: &[bool], size: f64) -> Geometry {
    let lengths: Vec<f64> = geometry
        .edges
        .iter()
        .map(|edge| polyline_length(&geometry.mesh, &edge.points))
        .collect();
    let mut parent: Vec<u32> = (0..geometry.faces.len() as u32).collect();
    let mut merged = vec![false; geometry.faces.len()];
    let mut smoothed_edges = geometry.smoothed_edges.clone();
    for edge in &geometry.edges {
        if edge.points[0] == *edge.points.last().expect("an edge has points")
            && bounding_diagonal(&geometry.mesh, edge.points.iter().copied()) < size
            && edge.faces.len() == 2
        {
            smoothed_edges.extend(edge.points.windows(2).map(|w| key(w[0], w[1])));
            if edge.faces[0] != edge.faces[1] {
                merge(&mut parent, edge.faces[0], edge.faces[1]);
                merged[edge.faces[0] as usize] = true;
                merged[edge.faces[1] as usize] = true;
            }
        }
    }
    for face in 0..geometry.faces.len() as u32 {
        if !small[face as usize] || merged[face as usize] {
            continue;
        }
        let mut adjacent = None;
        for (edge, &length) in geometry.edges.iter().zip(&lengths) {
            if !edge.faces.contains(&face) {
                continue;
            }
            let Some(&other) = edge.faces.iter().find(|&&other| other != face) else {
                continue;
            };
            let rank = (!small[other as usize], length);
            if adjacent.is_none_or(|(_, best)| rank > best) {
                adjacent = Some((other, rank));
            }
        }
        if let Some((other, _)) = adjacent {
            merge(&mut parent, face, other);
            merged[face as usize] = true;
            merged[other as usize] = true;
        }
    }
    let triangle_face: Vec<u32> = geometry
        .triangle_face
        .iter()
        .map(|&face| root(&mut parent, face))
        .collect();
    let edges = edge_triangles(&geometry.mesh.triangles);
    for (&edge, triangles) in &edges {
        if let &[a, b] = &triangles[..] {
            let before = [
                geometry.triangle_face[a as usize],
                geometry.triangle_face[b as usize],
            ];
            let after = [triangle_face[a as usize], triangle_face[b as usize]];
            if before[0] != before[1] && after[0] == after[1] {
                smoothed_edges.insert(edge);
            }
        }
    }
    // The mesher remeshes a face as one smooth surface, so a sharp STL edge stays a feature edge.
    let normals = triangle_normals(&geometry.mesh.vertices, &geometry.mesh.triangles);
    smoothed_edges.retain(|edge| match edges.get(edge).map(|t| &t[..]) {
        Some(&[a, b]) => {
            dot(normals[a as usize], normals[b as usize]) >= FACE_ANGLE_DEG.to_radians().cos()
        }
        _ => false,
    });
    Geometry::from_faces_with_smoothed_edges(
        geometry.mesh.clone(),
        triangle_face,
        smoothed_edges,
        &BTreeSet::new(),
    )
}

fn volume(mesh: &Mesh) -> f64 {
    mesh.triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| mesh.vertices[i as usize]);
            dot(a, cross(b, c)) / 6.0
        })
        .sum()
}

/// Removes feature details smaller than `size` times the bounding box diagonal.
/// `geometry` without the removed edges and vertices. The edits make new feature ids.
fn present(geometry: &Geometry) -> Geometry {
    let mut present = geometry.clone();
    present.edges.retain(|edge| !edge.points.is_empty());
    present
        .vertices
        .retain(|vertex| vertex.point != Vertex::REMOVED);
    present
}

pub fn simplify(geometry: &Geometry, size: f64) -> Result<Geometry, String> {
    if size <= 0.0 {
        return Ok(geometry.clone());
    }
    let size = size * diagonal(&geometry.mesh);
    let original_volume = volume(&geometry.mesh);
    let change = |mesh: &Mesh| {
        (volume(mesh) - original_volume).abs() / original_volume.abs().max(f64::MIN_POSITIVE)
    };
    let keep = |mesh: &Mesh| change(mesh) < 0.01;
    let mut current = present(geometry);
    for _ in 0..5 {
        let Some((mesh, strips)) = collapse_round(&current, size, &keep) else {
            break;
        };
        if !keep(&mesh) {
            break;
        }
        let next = Geometry::from_mesh(mesh);
        if !strips
            && (next.edges.len() > current.edges.len()
                || next.vertices.len() > current.vertices.len())
        {
            break;
        }
        current = next;
    }
    let merged = merge_small_features(&current, size);
    if merged.edges.len() <= current.edges.len() && merged.vertices.len() <= current.vertices.len()
    {
        current = merged;
    }
    crate::mesh::surface::features::check(&current).map_err(|error| error.to_string())?;
    let change = change(&current.mesh);
    if change >= 0.01 {
        return Err(format!(
            "The volume changes by {:.3} %. It must change by less than 1 %",
            100.0 * change
        ));
    }
    Ok(current)
}

/// The size of each face that `delete_faces` and `simplify` use: the strip width of a face with two
/// or more neighbour faces, else the bounding box diagonal. A size of the part diagonal or more can
/// be larger than the true value.
pub fn face_sizes(geometry: &Geometry) -> Vec<f64> {
    let edges = edge_triangles(&geometry.mesh.triangles);
    let cap = diagonal(&geometry.mesh);
    boundaries(&edges, &geometry.triangle_face, geometry.faces.len())
        .iter()
        .zip(&geometry.faces)
        .map(|(boundary, face)| match boundary.len() {
            0 | 1 => face_diagonal(geometry, face),
            _ => width(&geometry.mesh, boundary, cap),
        })
        .collect()
}

/// Deletes the given faces. A strip collapses to a sharp edge between the faces at its sides. An
/// other face, or a strip that cannot collapse, merges into a neighbour face.
pub fn delete_faces(geometry: &Geometry, faces: &[u32]) -> Result<Geometry, String> {
    let mut current = present(geometry);
    let mut selected: BTreeSet<u32> = faces
        .iter()
        .copied()
        .filter(|&face| (face as usize) < geometry.faces.len())
        .collect();
    for _ in 0..5 {
        let edges = edge_triangles(&current.mesh.triangles);
        let width: Vec<f64> = boundaries(&edges, &current.triangle_face, current.faces.len())
            .iter()
            .enumerate()
            .map(|(face, boundary)| {
                if selected.contains(&(face as u32)) {
                    width(&current.mesh, boundary, f64::INFINITY)
                } else {
                    f64::INFINITY
                }
            })
            .collect();
        let thin: Vec<bool> = width.iter().map(|w| w.is_finite()).collect();
        let limit = width
            .iter()
            .copied()
            .filter(|w| w.is_finite())
            .fold(0.0, f64::max);
        if limit == 0.0 {
            break;
        }
        let strips = sharpen_strips(&current, &edges, &width, &thin, 1.1 * limit, &|_| true);
        if !strips.sharpened {
            break;
        }
        let (mesh, kept) = compact_kept(strips.mesh);
        let labels: Vec<u32> = kept.iter().map(|&t| strips.labels[t as usize]).collect();
        let present: BTreeSet<u32> = labels.iter().copied().collect();
        if (0..current.faces.len() as u32).any(|f| !selected.contains(&f) && !present.contains(&f))
        {
            break;
        }
        let next = Geometry::from_faces(mesh, labels.clone());
        selected = labels
            .iter()
            .zip(&next.triangle_face)
            .filter(|(label, _)| selected.contains(label))
            .map(|(_, &face)| face)
            .collect();
        current = next;
    }
    let small: Vec<bool> = (0..current.faces.len() as u32)
        .map(|face| selected.contains(&face))
        .collect();
    let merged = merge_faces(&current, &small, 0.0);
    if merged.faces.len() >= geometry.faces.len() {
        return Err("The selected faces cannot be deleted".into());
    }
    crate::mesh::surface::features::check(&merged).map_err(|error| error.to_string())?;
    Ok(merged)
}
