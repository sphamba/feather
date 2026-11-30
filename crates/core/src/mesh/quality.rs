use std::collections::{BTreeSet, HashMap, HashSet};

use super::stuff::{Stuffed, volume};
use super::surface::triangle_angle;
use super::{Lock, Params, Point, boundary_triangles};
use crate::geometry::bvh::{Bvh, closest_on_triangle};
use crate::geometry::{Geometry, cross, dot, sub, unit};
use crate::stl::Mesh;

/// Interior dihedral angles in degrees, at the edges 01, 02, 03, 12, 13, 23.
pub fn dihedral_angles(p: [Point; 4]) -> [f64; 6] {
    [
        (0, 1, 2, 3),
        (0, 2, 1, 3),
        (0, 3, 1, 2),
        (1, 2, 0, 3),
        (1, 3, 0, 2),
        (2, 3, 0, 1),
    ]
    .map(|(i, j, k, l)| {
        let e = sub(p[j], p[i]);
        let (n1, n2) = (cross(e, sub(p[k], p[i])), cross(e, sub(p[l], p[i])));
        (dot(n1, n2) / (dot(n1, n1) * dot(n2, n2)).sqrt())
            .clamp(-1.0, 1.0)
            .acos()
            .to_degrees()
    })
}

pub struct Report {
    pub min_dihedral: f64,
    pub max_dihedral: f64,
    pub volume: f64,
}

pub fn report(nodes: &[Point], tets: &[[u32; 4]]) -> Report {
    crate::par::map_reduce(
        tets.len(),
        4096,
        |range| {
            let mut r = Report {
                min_dihedral: f64::INFINITY,
                max_dihedral: f64::NEG_INFINITY,
                volume: 0.0,
            };
            for &t in &tets[range] {
                let p = t.map(|i| nodes[i as usize]);
                r.volume += volume(p) / 6.0;
                for a in dihedral_angles(p) {
                    r.min_dihedral = r.min_dihedral.min(a);
                    r.max_dihedral = r.max_dihedral.max(a);
                }
            }
            r
        },
        |a, b| Report {
            min_dihedral: a.min_dihedral.min(b.min_dihedral),
            max_dihedral: a.max_dihedral.max(b.max_dihedral),
            volume: a.volume + b.volume,
        },
    )
    .unwrap_or(Report {
        min_dihedral: f64::INFINITY,
        max_dihedral: f64::NEG_INFINITY,
        volume: 0.0,
    })
}

#[derive(Clone, Copy, Debug)]
struct Measure {
    min: f64,
    max: f64,
    volume: f64,
}

struct SmoothingVolume {
    reference: f64,
    mesh: f64,
    minimum: Option<f64>,
}

fn measure(nodes: &[Point], tets: impl IntoIterator<Item = [u32; 4]>) -> Option<Measure> {
    let mut result = Measure {
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
        volume: 0.0,
    };
    let mut count = 0;
    for t in tets {
        let p = t.map(|i| nodes[i as usize]);
        let v = volume(p);
        if !v.is_finite() || v <= 0.0 {
            return None;
        }
        result.volume += v;
        for a in dihedral_angles(p) {
            if !a.is_finite() {
                return None;
            }
            result.min = result.min.min(a);
            result.max = result.max.max(a);
        }
        count += 1;
    }
    (count != 0).then_some(result)
}

fn bad(nodes: &[Point], t: [u32; 4], theta: f64) -> bool {
    let angles = dihedral_angles(t.map(|i| nodes[i as usize]));
    let min = angles.into_iter().fold(f64::INFINITY, f64::min);
    let max = angles.into_iter().fold(f64::NEG_INFINITY, f64::max);
    min < theta || max > 180.0 - theta
}

fn better(new: Measure, old: Measure) -> bool {
    const EPS: f64 = 1e-10;
    new.min >= old.min - EPS
        && (new.min > old.min + EPS
            || ((new.min - old.min).abs() <= EPS && new.max < old.max - EPS))
}

fn same_volume(new: Measure, old: Measure) -> bool {
    (new.volume - old.volume).abs() <= 1e-8 * new.volume.max(old.volume)
}

fn positive(t: [u32; 4], nodes: &[Point]) -> Option<[u32; 4]> {
    let v = volume(t.map(|i| nodes[i as usize]));
    if v > 0.0 {
        Some(t)
    } else if v < 0.0 {
        Some([t[0], t[1], t[3], t[2]])
    } else {
        None
    }
}

fn flip_face(nodes: &[Point], cavity: &[[u32; 4]; 2], face: [u32; 3]) -> Option<Vec<[u32; 4]>> {
    let opposite = |t: [u32; 4]| {
        t.into_iter()
            .find(|v| !face.contains(v))
            .filter(|&v| nodes.get(v as usize).is_some())
    };
    let (d, e) = (opposite(cavity[0])?, opposite(cavity[1])?);
    if d == e {
        return None;
    }
    let [a, b, c] = face;
    let mut out = Vec::with_capacity(3);
    for t in [[d, e, a, b], [d, e, b, c], [d, e, c, a]] {
        out.push(positive(t, nodes)?);
    }
    Some(out)
}

#[derive(Clone)]
struct Triangulation {
    score: Measure,
    tets: Vec<[u32; 4]>,
}

fn join_score(a: Measure, b: Measure) -> Measure {
    Measure {
        min: a.min.min(b.min),
        max: a.max.max(b.max),
        volume: a.volume + b.volume,
    }
}

fn triangulation_better(a: &Triangulation, b: &Triangulation) -> bool {
    a.score.min > b.score.min + 1e-10
        || ((a.score.min - b.score.min).abs() <= 1e-10 && a.score.max < b.score.max)
}

/// Replaces an interior edge cavity by a triangulation of its opposite-vertex ring.
/// This includes 3-2, 4-4 and general n-to-(2n-4) edge removal.
fn flip_edge(nodes: &[Point], cavity: &[[u32; 4]], a: u32, b: u32) -> Option<Vec<[u32; 4]>> {
    let n = cavity.len();
    if n < 3 {
        return None;
    }
    let pa = *nodes.get(a as usize)?;
    let pb = *nodes.get(b as usize)?;
    let axis = sub(pb, pa);
    let mut next = HashMap::with_capacity(n);
    for &t in cavity {
        if !t.contains(&a) || !t.contains(&b) {
            return None;
        }
        let rest: Vec<u32> = t.into_iter().filter(|&v| v != a && v != b).collect();
        let [mut u, mut v] = rest.try_into().ok()?;
        if u == v || volume([pa, pb, nodes[u as usize], nodes[v as usize]]) < 0.0 {
            std::mem::swap(&mut u, &mut v);
        }
        if volume([pa, pb, nodes[u as usize], nodes[v as usize]]) <= 0.0
            || next.insert(u, v).is_some()
        {
            return None;
        }
    }
    let start = next.keys().min().copied()?;
    let mut ring = Vec::with_capacity(n);
    let mut current = start;
    for _ in 0..n {
        ring.push(current);
        current = *next.get(&current)?;
    }
    if current != start || {
        let unique: HashSet<u32> = ring.iter().copied().collect();
        unique.len() != n
    } {
        return None;
    }

    let empty = Measure {
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
        volume: 0.0,
    };
    let mut dp: Vec<Vec<Option<Triangulation>>> = vec![vec![None; n]; n];
    for i in 0..n - 1 {
        dp[i][i + 1] = Some(Triangulation {
            score: empty,
            tets: vec![],
        });
    }
    for len in 2..n {
        for i in 0..n - len {
            let j = i + len;
            for k in i + 1..j {
                let (Some(left), Some(right)) = (&dp[i][k], &dp[k][j]) else {
                    continue;
                };
                let r = [ring[i], ring[k], ring[j]];
                let p = r.map(|v| nodes[v as usize]);
                if dot(axis, cross(sub(p[1], p[0]), sub(p[2], p[0]))) <= 0.0 {
                    continue;
                }
                let (Some(ta), Some(tb)) = (
                    positive([a, r[0], r[1], r[2]], nodes),
                    positive([b, r[0], r[1], r[2]], nodes),
                ) else {
                    continue;
                };
                let Some(pair) = measure(nodes, [ta, tb]) else {
                    continue;
                };
                let score = join_score(pair, join_score(left.score, right.score));
                let mut tets = Vec::with_capacity(left.tets.len() + right.tets.len() + 2);
                tets.extend_from_slice(&left.tets);
                tets.extend_from_slice(&right.tets);
                tets.extend([ta, tb]);
                let candidate = Triangulation { score, tets };
                if dp[i][j]
                    .as_ref()
                    .is_none_or(|old| triangulation_better(&candidate, old))
                {
                    dp[i][j] = Some(candidate);
                }
            }
        }
    }
    Some(dp.into_iter().next()?.into_iter().last()??.tets)
}

fn face_key(t: [u32; 4], skip: usize) -> [u32; 3] {
    let mut f: [u32; 3] = std::array::from_fn(|k| t[if k >= skip { k + 1 } else { k }]);
    f.sort_unstable();
    f
}

struct Topology {
    node_tets: Vec<Vec<usize>>,
    faces: HashMap<[u32; 3], Vec<usize>>,
}

impl Topology {
    fn new(node_count: usize, tets: &[[u32; 4]]) -> Self {
        let mut topology = Topology {
            node_tets: vec![vec![]; node_count],
            faces: HashMap::new(),
        };
        for (i, &t) in tets.iter().enumerate() {
            topology.insert(i, t);
        }
        topology
    }

    fn insert(&mut self, i: usize, t: [u32; 4]) {
        if t[0] == u32::MAX {
            return;
        }
        for v in t {
            self.node_tets[v as usize].push(i);
        }
        for k in 0..4 {
            self.faces.entry(face_key(t, k)).or_default().push(i);
        }
    }

    fn remove(&mut self, i: usize, t: [u32; 4]) {
        for v in t {
            self.node_tets[v as usize].retain(|&j| j != i);
        }
        for k in 0..4 {
            let f = face_key(t, k);
            if let Some(ids) = self.faces.get_mut(&f) {
                ids.retain(|&j| j != i);
            }
            if self.faces.get(&f).is_some_and(Vec::is_empty) {
                self.faces.remove(&f);
            }
        }
    }

    fn replace(&mut self, tets: &mut Vec<[u32; 4]>, old: &[usize], new: &[[u32; 4]]) {
        for &i in old {
            self.remove(i, tets[i]);
            tets[i] = [u32::MAX; 4];
        }
        for (k, &t) in new.iter().enumerate() {
            let i = if k < old.len() {
                old[k]
            } else {
                tets.push(t);
                tets.len() - 1
            };
            tets[i] = t;
            self.insert(i, t);
        }
    }

    fn edge_cavity(&self, tets: &[[u32; 4]], a: u32, b: u32) -> Vec<usize> {
        let aa = &self.node_tets[a as usize];
        let bb = &self.node_tets[b as usize];
        let (small, large) = if aa.len() < bb.len() {
            (aa, bb)
        } else {
            (bb, aa)
        };
        let mut ids: Vec<usize> = small
            .iter()
            .copied()
            .filter(|&i| large.contains(&i) && tets[i].contains(&a) && tets[i].contains(&b))
            .collect();
        ids.sort_unstable();
        ids
    }
}

fn surface_edges(surface_triangles: &[[u32; 3]]) -> HashSet<(u32, u32)> {
    surface_triangles
        .iter()
        .flat_map(|t| {
            [
                (t[0].min(t[1]), t[0].max(t[1])),
                (t[1].min(t[2]), t[1].max(t[2])),
                (t[2].min(t[0]), t[2].max(t[0])),
            ]
        })
        .collect()
}

fn same_cavity_boundary(old: &[[u32; 4]], new: &[[u32; 4]]) -> bool {
    let faces = |tets: &[[u32; 4]]| {
        boundary_triangles(tets)
            .into_iter()
            .map(|mut face| {
                face.sort_unstable();
                face
            })
            .collect::<Vec<_>>()
    };
    faces(old) == faces(new)
}

fn perform_flips(
    nodes: &[Point],
    _locks: &[Lock],
    tets: &mut Vec<[u32; 4]>,
    theta: f64,
    topology: &mut Topology,
    boundary_edges: &HashSet<(u32, u32)>,
) -> bool {
    let mut faces = BTreeSet::new();
    let mut edges = BTreeSet::new();
    for &t in tets
        .iter()
        .filter(|&&t| t[0] != u32::MAX && bad(nodes, t, theta))
    {
        for k in 0..4 {
            let f = face_key(t, k);
            if topology.faces.get(&f).is_some_and(|ids| ids.len() == 2) {
                faces.insert(f);
            }
        }
        for i in 0..4 {
            for j in i + 1..4 {
                let (a, b) = (t[i].min(t[j]), t[i].max(t[j]));
                if !boundary_edges.contains(&(a, b)) {
                    edges.insert((a, b));
                }
            }
        }
    }
    let mut changed = false;
    for f in faces {
        let Some(ids) = topology.faces.get(&f) else {
            continue;
        };
        if ids.len() != 2 || !ids.iter().any(|&i| bad(nodes, tets[i], theta)) {
            continue;
        }
        let ids = ids.clone();
        let old_tets = [tets[ids[0]], tets[ids[1]]];
        let Some(old_measure) = measure(nodes, old_tets) else {
            continue;
        };
        let Some(new_tets) = flip_face(nodes, &old_tets, f) else {
            continue;
        };
        let Some(new_measure) = measure(nodes, new_tets.iter().copied()) else {
            continue;
        };
        if same_volume(new_measure, old_measure)
            && better(new_measure, old_measure)
            && same_cavity_boundary(&old_tets, &new_tets)
        {
            topology.replace(tets, &ids, &new_tets);
            changed = true;
        }
    }
    for (a, b) in edges {
        if boundary_edges.contains(&(a, b)) {
            continue;
        }
        let ids = topology.edge_cavity(tets, a, b);
        if ids.len() < 3 || !ids.iter().any(|&i| bad(nodes, tets[i], theta)) {
            continue;
        }
        let old_tets: Vec<[u32; 4]> = ids.iter().map(|&i| tets[i]).collect();
        let Some(old_measure) = measure(nodes, old_tets.iter().copied()) else {
            continue;
        };
        let Some(new_tets) = flip_edge(nodes, &old_tets, a, b) else {
            continue;
        };
        let Some(new_measure) = measure(nodes, new_tets.iter().copied()) else {
            continue;
        };
        if same_volume(new_measure, old_measure)
            && better(new_measure, old_measure)
            && same_cavity_boundary(&old_tets, &new_tets)
        {
            topology.replace(tets, &ids, &new_tets);
            changed = true;
        }
    }
    changed
}

pub(crate) fn project_face(
    geometry: &Geometry,
    bvh: &Bvh,
    face: u32,
    p: Point,
) -> Option<(Point, u32)> {
    let group = geometry.faces.get(face as usize)?;
    let (_, q, t) = bvh.closest(&geometry.mesh, p);
    if t != u32::MAX && geometry.triangle_face[t as usize] == face {
        return Some((q, t));
    }
    let mut best = (f64::INFINITY, p, u32::MAX);
    for &t in &group.triangles {
        let [a, b, c] =
            geometry.mesh.triangles[t as usize].map(|v| geometry.mesh.vertices[v as usize]);
        let q = closest_on_triangle(p, a, b, c);
        let d = dot(sub(q, p), sub(q, p));
        if d < best.0 {
            best = (d, q, t);
        }
    }
    (best.2 != u32::MAX).then_some((best.1, best.2))
}

pub(crate) fn project_edge(geometry: &Geometry, edge: u32, p: Point) -> Option<(Point, Point)> {
    let points = &geometry.edges.get(edge as usize)?.points;
    let mut best = (f64::INFINITY, p, [0.0; 3]);
    for w in points.windows(2) {
        let a = geometry.mesh.vertices[w[0] as usize];
        let b = geometry.mesh.vertices[w[1] as usize];
        let d = sub(b, a);
        let dd = dot(d, d);
        if dd <= 0.0 {
            continue;
        }
        let t = (dot(sub(p, a), d) / dd).clamp(0.0, 1.0);
        let q = [0, 1, 2].map(|k| a[k] + t * d[k]);
        let distance = dot(sub(q, p), sub(q, p));
        if distance < best.0 {
            best = (distance, q, unit(d));
        }
    }
    best.0.is_finite().then_some((best.1, best.2))
}

fn measure_at(nodes: &[Point], cavity: &[[u32; 4]], node: u32, p: Point) -> Option<Measure> {
    let mut result = Measure {
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
        volume: 0.0,
    };
    for &t in cavity {
        let points = t.map(|v| if v == node { p } else { nodes[v as usize] });
        let v = volume(points);
        if !v.is_finite() || v <= 0.0 {
            return None;
        }
        result.volume += v;
        for a in dihedral_angles(points) {
            if !a.is_finite() {
                return None;
            }
            result.min = result.min.min(a);
            result.max = result.max.max(a);
        }
    }
    (!cavity.is_empty()).then_some(result)
}

#[allow(clippy::too_many_arguments)]
fn smooth_node(
    nodes: &mut [Point],
    locks: &[Lock],
    node: u32,
    cavity: &[[u32; 4]],
    surface_triangles: &[[u32; 3]],
    geometry: &Geometry,
    bvh: &Bvh,
    volumes: &mut SmoothingVolume,
) -> bool {
    if matches!(locks[node as usize], Lock::Corner(_) | Lock::Inner) || cavity.is_empty() {
        return false;
    }
    let index = node as usize;
    let p = nodes[index];
    let at = |q: Point| measure_at(nodes, cavity, node, q);
    let Some(old) = at(p) else {
        return false;
    };
    let boundary: Vec<_> = if matches!(locks[index], Lock::Face(_) | Lock::Edge(_)) {
        surface_triangles
            .iter()
            .copied()
            .filter(|tri| tri.contains(&node))
            .collect()
    } else {
        Vec::new()
    };
    let boundary_min = |q: Point| {
        boundary
            .iter()
            .map(|tri| triangle_angle(tri.map(|v| if v == node { q } else { nodes[v as usize] })))
            .fold(f64::INFINITY, f64::min)
    };
    let old_boundary_min = boundary_min(p);
    let scale = cavity
        .iter()
        .flat_map(|t| t.iter().copied().filter(move |&v| v != node))
        .map(|v| {
            let d = sub(nodes[v as usize], p);
            dot(d, d).sqrt()
        })
        .sum::<f64>()
        / cavity
            .iter()
            .map(|t| t.iter().filter(|&&v| v != node).count())
            .sum::<usize>() as f64;
    if !scale.is_finite() || scale <= 0.0 {
        return false;
    }
    let h = 1e-5 * scale;
    let mut gradient = [0.0; 3];
    let mut volume_gradient = [0.0; 3];
    for k in 0..3 {
        let mut plus = p;
        let mut minus = p;
        plus[k] += h;
        minus[k] -= h;
        (gradient[k], volume_gradient[k]) = match (at(plus), at(minus)) {
            (Some(a), Some(b)) => (
                (a.min - b.min) / (2.0 * h),
                (a.volume - b.volume) / (2.0 * h),
            ),
            (Some(a), None) => ((a.min - old.min) / h, (a.volume - old.volume) / h),
            (None, Some(b)) => ((old.min - b.min) / h, (old.volume - b.volume) / h),
            (None, None) => (0.0, 0.0),
        };
    }
    let objective = if volumes.minimum.is_some() {
        let sign = if volumes.mesh > volumes.reference {
            -1.0
        } else {
            1.0
        };
        volume_gradient.map(|v| sign * v)
    } else {
        gradient
    };
    let direction = match locks[index] {
        Lock::Free => objective,
        Lock::Face(id) => {
            let Some((_, t)) = project_face(geometry, bvh, id, p) else {
                return false;
            };
            let [a, b, c] =
                geometry.mesh.triangles[t as usize].map(|v| geometry.mesh.vertices[v as usize]);
            let normal = unit(cross(sub(b, a), sub(c, a)));
            let d = dot(objective, normal);
            [0, 1, 2].map(|k| objective[k] - d * normal[k])
        }
        Lock::Edge(id) => {
            let Some((_, tangent)) = project_edge(geometry, id, p) else {
                return false;
            };
            let d = dot(objective, tangent);
            tangent.map(|v| v * d)
        }
        Lock::Corner(_) | Lock::Inner => return false,
    };
    if dot(direction, direction) <= 1e-24 {
        return false;
    }
    let direction = unit(direction);
    let mut best = (old, p);
    let mut step = 0.25 * scale;
    for _ in 0..12 {
        let moved = [0, 1, 2].map(|k| p[k] + step * direction[k]);
        let q = match locks[index] {
            Lock::Free => Some(moved),
            Lock::Face(id) => project_face(geometry, bvh, id, moved).map(|x| x.0),
            Lock::Edge(id) => project_edge(geometry, id, moved).map(|x| x.0),
            Lock::Corner(_) | Lock::Inner => None,
        };
        if let Some(q) = q
            && let Some(m) = at(q)
            && boundary_min(q) + 1e-10 >= old_boundary_min.min(20.0_f64.to_radians())
            && if let Some(minimum) = volumes.minimum {
                m.min >= minimum
                    && (volumes.mesh + m.volume - old.volume - volumes.reference).abs()
                        < (volumes.mesh + best.0.volume - old.volume - volumes.reference).abs()
            } else {
                better(m, best.0)
            }
        {
            best = (m, q);
        }
        step *= 0.5;
    }
    if best.1 == p {
        return false;
    }
    volumes.mesh += best.0.volume - old.volume;
    nodes[index] = best.1;
    true
}

/// Stage 8 (docs/mesh_octree.md section 10.2): topology improvement followed by constrained smoothing.
pub fn improve(
    nodes: &mut [Point],
    locks: &mut [Lock],
    tets: &mut Vec<[u32; 4]>,
    geometry: &Geometry,
    bvh: &Bvh,
    params: &Params,
) {
    improve_with_smoothing_hook(nodes, locks, tets, geometry, bvh, params, |_| {});
}

/// Calls `smoothing` with `true` before and `false` after each smoothing operation.
pub fn improve_with_smoothing_hook(
    nodes: &mut [Point],
    locks: &mut [Lock],
    tets: &mut Vec<[u32; 4]>,
    geometry: &Geometry,
    bvh: &Bvh,
    params: &Params,
    mut smoothing: impl FnMut(bool),
) {
    let mesh_volume = tets
        .iter()
        .map(|tet| volume(tet.map(|i| nodes[i as usize])))
        .sum();
    let mut volumes = SmoothingVolume {
        reference: mesh_volume,
        mesh: mesh_volume,
        minimum: None,
    };
    let surface_triangles = boundary_triangles(tets);
    let boundary_edges = surface_edges(&surface_triangles);
    for _ in 0..params.quality_rounds {
        let mut topology = Topology::new(nodes.len(), tets);
        let mut changed = perform_flips(
            nodes,
            locks,
            tets,
            params.theta_quality,
            &mut topology,
            &boundary_edges,
        );
        if tets.iter().any(|t| t[0] == u32::MAX) {
            tets.retain(|t| t[0] != u32::MAX);
            topology = Topology::new(nodes.len(), tets);
        }
        let mut smooth = BTreeSet::new();
        for &t in tets
            .iter()
            .filter(|&&t| bad(nodes, t, params.theta_quality))
        {
            smooth.extend(t);
        }
        for node in smooth {
            if matches!(locks[node as usize], Lock::Corner(_) | Lock::Inner) {
                continue;
            }
            let mut ids = topology.node_tets[node as usize].clone();
            ids.sort_unstable();
            let cavity: Vec<[u32; 4]> = ids.iter().map(|&i| tets[i]).collect();
            smoothing(true);
            changed |= smooth_node(
                nodes,
                locks,
                node,
                &cavity,
                &surface_triangles,
                geometry,
                bvh,
                &mut volumes,
            );
            smoothing(false);
        }
        if !changed {
            break;
        }
    }
    let minimum = report(nodes, tets).min_dihedral - 1.0;
    volumes.minimum = Some(minimum);
    let topology = Topology::new(nodes.len(), tets);
    for _ in 0..params.quality_rounds {
        let mut corrected = false;
        for node in 0..nodes.len() as u32 {
            if matches!(
                locks[node as usize],
                Lock::Free | Lock::Corner(_) | Lock::Inner
            ) {
                continue;
            }
            let mut ids = topology.node_tets[node as usize].clone();
            ids.sort_unstable();
            let cavity: Vec<[u32; 4]> = ids.iter().map(|&i| tets[i]).collect();
            smoothing(true);
            corrected |= smooth_node(
                nodes,
                locks,
                node,
                &cavity,
                &surface_triangles,
                geometry,
                bvh,
                &mut volumes,
            );
            smoothing(false);
        }
        if !corrected {
            break;
        }
    }
}

fn mean<const N: usize>(p: [Point; N]) -> Point {
    [0, 1, 2].map(|k| p.iter().map(|q| q[k]).sum::<f64>() / N as f64)
}

#[derive(Default)]
pub struct Verification {
    pub conflicts: Vec<Point>,
    pub feature_chains: usize,
    pub dihedral: usize,
    pub boundary: usize,
}

/// Stage 7 (docs/mesh_octree.md section 10.1). `paths`: the lattice paths of the feature segments,
/// from `Warp::paths`. `width(p)`: local lattice width. Returns the conflict positions.
pub fn verify(
    s: &Stuffed,
    paths: &[Vec<(u32, Point)>],
    mesh: &Mesh,
    bvh: &Bvh,
    params: &Params,
    width: impl Fn(Point) -> f64 + Sync,
) -> Verification {
    let mut out = Verification::default();
    let mut edges = HashSet::new();
    let mut faces: HashMap<[u32; 3], u32> = HashMap::new();
    for t in &s.tets {
        for i in 0..4 {
            for j in i + 1..4 {
                edges.insert((t[i].min(t[j]), t[i].max(t[j])));
            }
            let mut f: [u32; 3] = std::array::from_fn(|k| t[(i + 1 + k) % 4]);
            f.sort_unstable();
            *faces.entry(f).or_default() += 1;
        }
    }
    for path in paths {
        for w in path.windows(2) {
            let [a, b] = [w[0].0, w[1].0].map(|i| s.lattice_node[i as usize]);
            if a == u32::MAX || b == u32::MAX || !edges.contains(&(a.min(b), a.max(b))) {
                out.conflicts.push(mean([w[0].1, w[1].1]));
                out.feature_chains += 1;
            }
        }
    }
    let checks = crate::par::map_reduce(
        s.tets.len(),
        4096,
        |range| {
            let mut check = Verification::default();
            for &t in &s.tets[range] {
                let p = t.map(|i| s.nodes[i as usize]);
                let min = dihedral_angles(p).into_iter().fold(f64::INFINITY, f64::min);
                if volume(p) <= 0.0 || min < params.theta_reject {
                    check.conflicts.push(mean(p));
                    check.dihedral += 1;
                }
                for i in 0..4 {
                    let mut f: [u32; 3] = std::array::from_fn(|k| t[(i + 1 + k) % 4]);
                    f.sort_unstable();
                    let c = mean(f.map(|i| s.nodes[i as usize]));
                    if faces[&f] == 1 && bvh.closest(mesh, c).0 > params.d_max * width(c) {
                        check.conflicts.push(c);
                        check.boundary += 1;
                    }
                }
            }
            check
        },
        |mut a, mut b| {
            a.conflicts.append(&mut b.conflicts);
            a.dihedral += b.dihedral;
            a.boundary += b.boundary;
            a
        },
    );
    if let Some(mut checks) = checks {
        out.conflicts.append(&mut checks.conflicts);
        out.dihedral = checks.dihedral;
        out.boundary = checks.boundary;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Edge, Face};

    fn check_flip(nodes: &[Point], old: &[[u32; 4]], new: &[[u32; 4]], count: usize) {
        assert_eq!(new.len(), count);
        let before = measure(nodes, old.iter().copied()).unwrap();
        let after = measure(nodes, new.iter().copied()).unwrap();
        assert!((before.volume - after.volume).abs() < 1e-8 * before.volume);
        assert!(after.min >= before.min - 1e-10);
        assert!(better(after, before), "{before:?} -> {after:?}");
    }

    fn edge_cavity(nodes: &[Point], n: usize) -> Vec<[u32; 4]> {
        (0..n)
            .map(|i| positive([0, 1, 2 + i as u32, 2 + ((i + 1) % n) as u32], nodes).unwrap())
            .collect()
    }

    #[test]
    fn face_flip_2_3() {
        let r = 3.0_f64.sqrt() / 2.0;
        let nodes = vec![
            [1.0, 0.0, 0.0],
            [-0.5, r, 0.0],
            [-0.5, -r, 0.0],
            [0.0, 0.0, 0.1],
            [0.0, 0.0, -0.1],
        ];
        let old = [
            positive([0, 1, 2, 3], &nodes).unwrap(),
            positive([0, 1, 2, 4], &nodes).unwrap(),
        ];
        assert!(bad(&nodes, old[0], 15.0));
        let new = flip_face(&nodes, &old, [0, 1, 2]).unwrap();
        check_flip(&nodes, &old, &new, 3);
    }

    #[test]
    fn edge_flip_3_2() {
        let r = 3.0_f64.sqrt() / 2.0;
        let nodes = vec![
            [0.0, 0.0, 5.0],
            [0.0, 0.0, -5.0],
            [1.0, 0.0, 0.0],
            [-0.5, r, 0.0],
            [-0.5, -r, 0.0],
        ];
        let old = edge_cavity(&nodes, 3);
        assert!(old.iter().any(|&t| bad(&nodes, t, 15.0)));
        let new = flip_edge(&nodes, &old, 0, 1).unwrap();
        check_flip(&nodes, &old, &new, 2);
    }

    #[test]
    fn edge_flip_allows_interior_edge_between_surface_nodes() {
        let r = 3.0_f64.sqrt() / 2.0;
        let nodes = vec![
            [0.0, 0.0, 5.0],
            [0.0, 0.0, -5.0],
            [1.0, 0.0, 0.0],
            [-0.5, r, 0.0],
            [-0.5, -r, 0.0],
        ];
        let old = edge_cavity(&nodes, 3);
        let mut new = old.clone();
        let boundary_edges = surface_edges(&boundary_triangles(&old));
        assert!(!boundary_edges.contains(&(0, 1)));
        let locks = [
            Lock::Face(0),
            Lock::Face(0),
            Lock::Free,
            Lock::Free,
            Lock::Free,
        ];
        let mut topology = Topology::new(nodes.len(), &new);
        let changed = perform_flips(
            &nodes,
            &locks,
            &mut new,
            15.0,
            &mut topology,
            &boundary_edges,
        );
        assert!(changed);
        assert!(same_cavity_boundary(&old, &new));
        assert!(new.iter().all(|t| !t.contains(&0) || !t.contains(&1)));
    }

    #[test]
    fn edge_flip_4_4() {
        let nodes = vec![
            [0.0, 0.0, 2.062597891867349],
            [0.0, 0.0, -2.062597891867349],
            [0.39290780, 0.14842079, -0.34817235],
            [-0.44834401, 1.16978790, -0.14780134],
            [-1.01760504, -0.36935001, 0.52460577],
            [-0.09863190, -0.60253735, -0.09216968],
        ];
        let old = edge_cavity(&nodes, 4);
        assert!(old.iter().any(|&t| bad(&nodes, t, 15.0)));
        let new = flip_edge(&nodes, &old, 0, 1).unwrap();
        check_flip(&nodes, &old, &new, 4);
    }

    #[test]
    fn edge_flip_general_5_6() {
        let nodes = vec![
            [0.0, 0.0, 1.0242503007368475],
            [0.0, 0.0, -1.0242503007368475],
            [0.40330691, -0.12458083, 0.36823205],
            [0.13677274, 1.27389359, 0.25176083],
            [-0.54076557, 0.19340951, 0.06896794],
            [-0.83610826, -0.60365673, 0.35882486],
            [0.67363787, -1.30129815, -0.31397422],
        ];
        let old = edge_cavity(&nodes, 5);
        assert!(old.iter().any(|&t| bad(&nodes, t, 15.0)));
        let new = flip_edge(&nodes, &old, 0, 1).unwrap();
        check_flip(&nodes, &old, &new, 6);
    }

    fn surface() -> (Geometry, Bvh) {
        let geometry = Geometry {
            mesh: Mesh {
                vertices: vec![[-3.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0, 3.0, 0.0]],
                triangles: vec![[0, 1, 2]],
            },
            triangle_face: vec![0],
            faces: vec![Face { triangles: vec![0] }],
            edges: vec![Edge {
                points: vec![0, 1],
                faces: vec![0],
            }],
            vertices: vec![],
            smoothed_edges: Default::default(),
        };
        let bvh = Bvh::new(&geometry.mesh);
        (geometry, bvh)
    }

    fn smoothing_case(lock: Lock) -> (Vec<Point>, [u32; 4]) {
        let mut nodes = vec![
            [0.05, 0.05, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        if matches!(lock, Lock::Edge(_)) {
            nodes[0] = [0.05, 0.0, 0.0];
        }
        let tet = positive([0, 1, 2, 3], &nodes).unwrap();
        (nodes, tet)
    }

    #[test]
    fn smoothing_stays_on_locked_face() {
        let (geometry, bvh) = surface();
        let (mut nodes, tet) = smoothing_case(Lock::Face(0));
        let before = measure(&nodes, [tet]).unwrap();
        let mut volumes = SmoothingVolume {
            reference: 0.0,
            mesh: volume(tet.map(|i| nodes[i as usize])),
            minimum: None,
        };
        assert!(smooth_node(
            &mut nodes,
            &[Lock::Face(0), Lock::Free, Lock::Free, Lock::Free],
            0,
            &[tet],
            &boundary_triangles(&[tet]),
            &geometry,
            &bvh,
            &mut volumes,
        ));
        assert!(nodes[0][2].abs() < 1e-12);
        assert!(nodes[0] != [0.05, 0.05, 0.0]);
        assert!(measure(&nodes, [tet]).unwrap().min >= before.min - 1e-10);
    }

    #[test]
    fn smoothing_stays_on_locked_edge() {
        let (geometry, bvh) = surface();
        let (mut nodes, tet) = smoothing_case(Lock::Edge(0));
        let before = measure(&nodes, [tet]).unwrap();
        let mut volumes = SmoothingVolume {
            reference: 0.0,
            mesh: volume(tet.map(|i| nodes[i as usize])),
            minimum: None,
        };
        assert!(smooth_node(
            &mut nodes,
            &[Lock::Edge(0), Lock::Free, Lock::Free, Lock::Free],
            0,
            &[tet],
            &boundary_triangles(&[tet]),
            &geometry,
            &bvh,
            &mut volumes,
        ));
        assert!(nodes[0][1].abs() < 1e-12 && nodes[0][2].abs() < 1e-12);
        assert!(nodes[0][0] != 0.05);
        assert!(measure(&nodes, [tet]).unwrap().min >= before.min - 1e-10);
    }

    #[test]
    fn smoothing_does_not_move_corner() {
        let (geometry, bvh) = surface();
        let (mut nodes, tet) = smoothing_case(Lock::Corner(0));
        let p = nodes[0];
        let mut volumes = SmoothingVolume {
            reference: 0.0,
            mesh: volume(tet.map(|i| nodes[i as usize])),
            minimum: None,
        };
        assert!(!smooth_node(
            &mut nodes,
            &[Lock::Corner(0), Lock::Free, Lock::Free, Lock::Free],
            0,
            &[tet],
            &boundary_triangles(&[tet]),
            &geometry,
            &bvh,
            &mut volumes,
        ));
        assert_eq!(nodes[0], p);
    }
}
