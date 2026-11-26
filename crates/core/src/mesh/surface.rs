use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use super::features::{FeatureNode, FeatureSegment};
use super::{Lock, Point};
use crate::geometry::bvh::{Bvh, closest_on_triangle};
use crate::geometry::{Geometry, cross, dot, edge_triangles, sub};

#[derive(Clone)]
struct FeatureInfo {
    edge: u32,
}

/// Closed surface triangles with their geometric locks and STL face ids.
pub struct SurfaceMesh {
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    /// Outward triangles.
    pub triangles: Vec<[u32; 3]>,
    pub face_ids: Vec<u32>,
}

struct Work<'a> {
    geometry: &'a Geometry,
    bvh: &'a Bvh,
    nodes: Vec<Point>,
    locks: Vec<Lock>,
    triangles: Vec<[u32; 3]>,
    face_ids: Vec<u32>,
    feature: BTreeMap<(u32, u32), FeatureInfo>,
    fixed: Vec<bool>,
    old_feature: Vec<bool>,
    diag: f64,
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

fn norm(a: Point) -> f64 {
    dot(a, a).sqrt()
}

fn dist(a: Point, b: Point) -> f64 {
    norm(sub(a, b))
}

fn mid(a: Point, b: Point) -> Point {
    [0, 1, 2].map(|k| (a[k] + b[k]) * 0.5)
}

fn normal(a: Point, b: Point, c: Point) -> Point {
    cross(sub(b, a), sub(c, a))
}

fn third(tri: [u32; 3], a: u32, b: u32) -> u32 {
    *tri.iter().find(|&&v| v != a && v != b).unwrap()
}

impl Work<'_> {
    fn edges(&self) -> BTreeMap<(u32, u32), Vec<u32>> {
        edge_triangles(&self.triangles)
    }

    fn node_at(&self, p: Point) -> Option<u32> {
        let eps = self.diag * 1e-10;
        self.nodes
            .iter()
            .position(|&q| dist(p, q) <= eps)
            .map(|i| i as u32)
    }

    fn point_on_edge(&self, p: Point, a: u32, b: u32) -> bool {
        let (pa, pb) = (self.nodes[a as usize], self.nodes[b as usize]);
        let d = sub(pb, pa);
        let l2 = dot(d, d);
        if l2 == 0.0 {
            return false;
        }
        let t = (dot(sub(p, pa), d) / l2).clamp(0.0, 1.0);
        let q = [0, 1, 2].map(|k| pa[k] + t * d[k]);
        t > 1e-9 && t < 1.0 - 1e-9 && dist(p, q) <= self.diag * 1e-8
    }

    /// Inserts a point on an original feature edge and gives both halves its owner.
    fn split_feature_at(&mut self, p: Point, edge: u32, lock: Lock) -> u32 {
        let candidate = self
            .feature
            .iter()
            .filter(|(ab, info)| info.edge == edge && self.point_on_edge(p, ab.0, ab.1))
            .min_by(|(a, _), (b, _)| {
                let la = dist(self.nodes[a.0 as usize], self.nodes[a.1 as usize]);
                let lb = dist(self.nodes[b.0 as usize], self.nodes[b.1 as usize]);
                la.total_cmp(&lb)
            })
            .map(|(ab, _)| *ab)
            .expect("feature node must lie inside its edge polyline");
        self.split(candidate.0, candidate.1, Some(p), Some(lock))
    }

    fn split(&mut self, a: u32, b: u32, point: Option<Point>, lock: Option<Lock>) -> u32 {
        let incident: Vec<u32> = self
            .triangles
            .iter()
            .enumerate()
            .filter(|(_, tri)| tri.contains(&a) && tri.contains(&b))
            .map(|(i, _)| i as u32)
            .collect();
        let m = self.nodes.len() as u32;
        self.nodes
            .push(point.unwrap_or_else(|| mid(self.nodes[a as usize], self.nodes[b as usize])));
        let info = self.feature.remove(&key(a, b));
        self.locks.push(lock.unwrap_or_else(|| {
            if let Some(info) = &info {
                Lock::Edge(info.edge)
            } else {
                Lock::Face(self.face_ids[incident[0] as usize])
            }
        }));
        self.fixed.push(false);
        self.old_feature.push(false);
        if let Some(info) = info {
            self.feature.insert(key(a, m), info.clone());
            self.feature.insert(key(m, b), info);
        }
        let old = incident.to_vec();
        for t in old.into_iter().rev() {
            let tri = self.triangles[t as usize];
            let c = third(tri, a, b);
            let forward = (0..3).any(|k| tri[k] == a && tri[(k + 1) % 3] == b);
            let pair = if forward {
                [[a, m, c], [m, b, c]]
            } else {
                [[b, m, c], [m, a, c]]
            };
            self.triangles[t as usize] = pair[0];
            self.triangles.push(pair[1]);
            self.face_ids.push(self.face_ids[t as usize]);
        }
        m
    }

    fn feature_node(&mut self, node: &FeatureNode, geometry: &Geometry) -> u32 {
        if let Lock::Corner(id) = node.lock {
            let i = geometry.vertices[id as usize].point;
            self.locks[i as usize] = node.lock;
            self.fixed[i as usize] = true;
            return i;
        }
        let Lock::Edge(edge) = node.lock else {
            panic!("feature nodes must have corner or edge locks");
        };
        let i = self
            .node_at(node.position)
            .unwrap_or_else(|| self.split_feature_at(node.position, edge, node.lock));
        self.locks[i as usize] = node.lock;
        self.fixed[i as usize] = true;
        self.old_feature[i as usize] = false;
        i
    }

    fn polyline_node(&mut self, p: Point, edge: u32) -> u32 {
        let i = self
            .node_at(p)
            .unwrap_or_else(|| self.split_feature_at(p, edge, Lock::Edge(edge)));
        if !matches!(self.locks[i as usize], Lock::Corner(_)) {
            self.locks[i as usize] = Lock::Edge(edge);
            if !self.fixed[i as usize] {
                self.old_feature[i as usize] = true;
            }
        }
        i
    }

    fn incident(&self, v: u32) -> Vec<u32> {
        self.triangles
            .iter()
            .enumerate()
            .filter(|(_, tri)| tri.contains(&v))
            .map(|(i, _)| i as u32)
            .collect()
    }

    fn neighbours(&self, v: u32) -> BTreeSet<u32> {
        self.triangles
            .iter()
            .filter(|tri| tri.contains(&v))
            .flat_map(|tri| tri.iter().copied().filter(|&w| w != v))
            .collect()
    }

    fn valid_face(&self, p: [Point; 3], face: u32) -> bool {
        let center = [0, 1, 2].map(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
        let closest = self.bvh.closest(&self.geometry.mesh, center);
        self.geometry.triangle_face[closest.2 as usize] == face
    }

    fn valid_move(&self, v: u32, p: Point, incident: &[u32]) -> bool {
        incident.iter().all(|&t| {
            let old = self.triangles[t as usize];
            let p0 = old.map(|i| self.nodes[i as usize]);
            let n0 = normal(p0[0], p0[1], p0[2]);
            let pts = old.map(|i| if i == v { p } else { self.nodes[i as usize] });
            let n1 = normal(pts[0], pts[1], pts[2]);
            let l0 = norm(n0);
            let l1 = norm(n1);
            l1 > self.diag * self.diag * 1e-12
                && dot(n0, n1) > 1e-8 * l0 * l1
                && self.valid_face(pts, self.face_ids[t as usize])
        })
    }

    fn can_collapse(
        &self,
        a: u32,
        b: u32,
        limit: Option<&dyn Fn(Point) -> f64>,
    ) -> Option<(Vec<u32>, Vec<u32>)> {
        if self.fixed[a as usize] || a == b {
            return None;
        }
        let k = key(a, b);
        let feature = self.feature.get(&k);
        match (self.locks[a as usize], self.locks[b as usize], feature) {
            (Lock::Edge(ea), Lock::Edge(eb), Some(info)) if ea == eb && ea == info.edge => {}
            (Lock::Edge(e), Lock::Corner(_), Some(info)) if e == info.edge => {}
            (Lock::Corner(_), Lock::Corner(_), Some(_)) => return None,
            (Lock::Face(fa), Lock::Face(fb), None) if fa == fb => {}
            _ => return None,
        }
        let edges = self.edges();
        let removed_t = edges.get(&k)?.clone();
        if removed_t.len() != 2 {
            return None;
        }
        let removed: BTreeSet<u32> = removed_t.iter().copied().collect();
        let incident: Vec<u32> = self
            .incident(a)
            .into_iter()
            .filter(|t| !removed.contains(t))
            .collect();
        let opposite: BTreeSet<u32> = removed_t
            .iter()
            .map(|&t| third(self.triangles[t as usize], a, b))
            .collect();
        if matches!(self.locks[a as usize], Lock::Face(_))
            && matches!(self.locks[b as usize], Lock::Face(_))
            && opposite
                .iter()
                .all(|&v| matches!(self.locks[v as usize], Lock::Corner(_) | Lock::Edge(_)))
        {
            return None;
        }
        let na = self.neighbours(a);
        let nb = self.neighbours(b);
        let common: BTreeSet<u32> = na.intersection(&nb).copied().collect();
        if common != opposite {
            return None;
        }
        if !self.valid_move(a, self.nodes[b as usize], &incident) {
            return None;
        }
        let affected: BTreeSet<u32> = incident
            .iter()
            .copied()
            .chain(self.incident(b))
            .filter(|t| !removed.contains(t))
            .collect();
        let quality = |tri: [u32; 3], moved: bool| {
            let p = tri.map(|i| {
                if moved && i == a {
                    self.nodes[b as usize]
                } else {
                    self.nodes[i as usize]
                }
            });
            triangle_angle(p)
        };
        let before = affected
            .iter()
            .map(|&t| quality(self.triangles[t as usize], false))
            .fold(f64::INFINITY, f64::min);
        let after = affected
            .iter()
            .map(|&t| quality(self.triangles[t as usize], true))
            .fold(f64::INFINITY, f64::min);
        if after + 1e-10 < before.min(20.0_f64.to_radians()) {
            return None;
        }
        if let Some(h) = limit {
            for x in na.difference(&opposite).filter(|&&x| x != b) {
                let (p, q) = (self.nodes[b as usize], self.nodes[*x as usize]);
                if dist(p, q) > 4.0 / 3.0 * h(mid(p, q)) {
                    return None;
                }
            }
        }
        Some((removed_t, incident))
    }

    fn try_collapse(&mut self, a: u32, b: u32, h: Option<&dyn Fn(Point) -> f64>) -> bool {
        if let Some((removed, _)) = self.can_collapse(a, b, h) {
            let moved: Vec<_> = self
                .feature
                .iter()
                .filter(|(ab, _)| ab.0 == a || ab.1 == a)
                .map(|(ab, info)| (*ab, info.clone()))
                .collect();
            self.collapse_with_info(a, b, &removed, &moved);
            true
        } else {
            false
        }
    }

    fn collapse_with_info(
        &mut self,
        a: u32,
        b: u32,
        removed: &[u32],
        moved: &[((u32, u32), FeatureInfo)],
    ) {
        let removed_set: BTreeSet<u32> = removed.iter().copied().collect();
        for (ab, info) in moved {
            self.feature.remove(ab);
            let x = if ab.0 == a { ab.1 } else { ab.0 };
            if x != b {
                self.feature.insert(key(b, x), info.clone());
            }
        }
        let old_faces = self.face_ids.clone();
        let mut faces = Vec::with_capacity(old_faces.len() - removed.len());
        let mut triangles = Vec::with_capacity(self.triangles.len() - removed.len());
        for (i, mut tri) in self.triangles.iter().copied().enumerate() {
            if removed_set.contains(&(i as u32)) {
                continue;
            }
            for v in &mut tri {
                if *v == a {
                    *v = b;
                }
            }
            triangles.push(tri);
            faces.push(old_faces[i]);
        }
        self.triangles = triangles;
        self.face_ids = faces;
    }

    fn flip_data(
        &self,
        a: u32,
        b: u32,
        edges: &BTreeMap<(u32, u32), Vec<u32>>,
    ) -> Option<([u32; 2], u32, u32)> {
        if self.feature.contains_key(&key(a, b)) {
            return None;
        }
        let ts = edges.get(&key(a, b))?;
        if ts.len() != 2 || self.face_ids[ts[0] as usize] != self.face_ids[ts[1] as usize] {
            return None;
        }
        let t0 = self.triangles[ts[0] as usize];
        let (aa, bb) = if (0..3).any(|k| t0[k] == a && t0[(k + 1) % 3] == b) {
            (a, b)
        } else {
            (b, a)
        };
        let t0 = self.oriented_edge_triangle(ts[0], aa, bb)?;
        let t1 = self.oriented_edge_triangle(ts[1], bb, aa)?;
        let (c, d) = (third(t0, aa, bb), third(t1, bb, aa));
        if c == d || edges.contains_key(&key(c, d)) {
            return None;
        }
        let pair = [[d, c, aa], [c, d, bb]];
        let old_normals = [t0, t1].map(|t| {
            let p = t.map(|i| self.nodes[i as usize]);
            normal(p[0], p[1], p[2])
        });
        let new_normals = pair.map(|t| {
            let p = t.map(|i| self.nodes[i as usize]);
            normal(p[0], p[1], p[2])
        });
        for (n0, n1) in old_normals.into_iter().zip(new_normals) {
            if norm(n1) <= self.diag * self.diag * 1e-12
                || dot(n0, n1) <= 1e-8 * norm(n0) * norm(n1)
            {
                return None;
            }
        }
        if pair.into_iter().enumerate().any(|(i, tri)| {
            let p = tri.map(|v| self.nodes[v as usize]);
            !self.valid_face(p, self.face_ids[ts[i] as usize])
        }) {
            return None;
        }
        Some(([ts[0], ts[1]], c, d))
    }

    fn oriented_edge_triangle(&self, t: u32, a: u32, b: u32) -> Option<[u32; 3]> {
        let tri = self.triangles[t as usize];
        (0..3)
            .any(|k| tri[k] == a && tri[(k + 1) % 3] == b)
            .then_some(tri)
    }

    fn flip(
        &mut self,
        a: u32,
        b: u32,
        edges: &mut BTreeMap<(u32, u32), Vec<u32>>,
    ) -> Option<(u32, u32)> {
        let (ts, c, d) = self.flip_data(a, b, edges)?;
        let t0 = self.triangles[ts[0] as usize];
        let (aa, bb) = if (0..3).any(|k| t0[k] == a && t0[(k + 1) % 3] == b) {
            (a, b)
        } else {
            (b, a)
        };
        let old = [
            self.triangles[ts[0] as usize],
            self.triangles[ts[1] as usize],
        ];
        for (t, tri) in ts.into_iter().zip(old) {
            for k in 0..3 {
                let kth = key(tri[k], tri[(k + 1) % 3]);
                if let Some(incident) = edges.get_mut(&kth) {
                    incident.retain(|&v| v != t);
                }
                if edges.get(&kth).is_some_and(Vec::is_empty) {
                    edges.remove(&kth);
                }
            }
        }
        let new = [[d, c, aa], [c, d, bb]];
        for (t, tri) in ts.into_iter().zip(new) {
            self.triangles[t as usize] = tri;
            for k in 0..3 {
                edges
                    .entry(key(tri[k], tri[(k + 1) % 3]))
                    .or_default()
                    .push(t);
            }
        }
        Some((c, d))
    }

    fn repair_angle(&mut self, v: u32) {
        let Lock::Face(face) = self.locks[v as usize] else {
            return;
        };
        let incident = self.incident(v);
        if incident.is_empty() {
            return;
        }
        let local_angle = |work: &Self, p: Point| {
            incident
                .iter()
                .map(|&t| {
                    triangle_angle(
                        work.triangles[t as usize]
                            .map(|i| if i == v { p } else { work.nodes[i as usize] }),
                    )
                })
                .fold(f64::INFINITY, f64::min)
        };
        let local_score = |work: &Self, p: Point| {
            incident
                .iter()
                .map(|&t| {
                    let a = triangle_angle(
                        work.triangles[t as usize]
                            .map(|i| if i == v { p } else { work.nodes[i as usize] }),
                    );
                    let capped = a.min(20.5_f64.to_radians());
                    capped * capped + 1e-3 * a * a
                })
                .sum::<f64>()
        };
        let p = self.nodes[v as usize];
        let mut best = (local_score(self, p), p);
        if local_angle(self, p) >= 20.5_f64.to_radians() {
            return;
        }
        let mut normal_sum = [0.0; 3];
        let mut edge = 0.0;
        for &t in &incident {
            let pts = self.triangles[t as usize].map(|i| self.nodes[i as usize]);
            let n = normal(pts[0], pts[1], pts[2]);
            for k in 0..3 {
                normal_sum[k] += n[k];
            }
            for i in self.triangles[t as usize] {
                if i != v {
                    edge += dist(p, self.nodes[i as usize]);
                }
            }
        }
        if norm(normal_sum) == 0.0 || edge == 0.0 {
            return;
        }
        let n = normal_sum.map(|x| x / norm(normal_sum));
        let axis = if n[0].abs() < 0.8 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let cross_axis = cross(n, axis);
        let u = cross_axis.map(|x| x / norm(cross_axis));
        let w = cross(n, u);
        let edge = edge / (2 * incident.len()) as f64;
        // Tangent samples repair small angles; a local optimizer is the upgrade path.
        for step in [0.05, 0.1, 0.2] {
            for k in 0..8 {
                let theta = k as f64 * PI / 4.0;
                let direction =
                    [0, 1, 2].map(|i| step * edge * (theta.cos() * u[i] + theta.sin() * w[i]));
                let geometry = self.geometry;
                let candidate =
                    self.project_face([0, 1, 2].map(|i| p[i] + direction[i]), face, geometry);
                let quality = local_score(self, candidate);
                if quality > best.0 + 1e-8 && self.valid_move(v, candidate, &incident) {
                    best = (quality, candidate);
                }
            }
        }
        self.nodes[v as usize] = best.1;
    }

    fn project_face(&self, p: Point, face: u32, geometry: &Geometry) -> Point {
        geometry.faces[face as usize]
            .triangles
            .iter()
            .map(|&t| {
                let [a, b, c] =
                    geometry.mesh.triangles[t as usize].map(|i| geometry.mesh.vertices[i as usize]);
                let q = closest_on_triangle(p, a, b, c);
                (dist(p, q), q)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(p, |x| x.1)
    }

    fn compact(mut self) -> SurfaceMesh {
        let mut map = vec![u32::MAX; self.nodes.len()];
        let mut nodes = Vec::new();
        let mut locks = Vec::new();
        for tri in &mut self.triangles {
            for v in tri {
                if map[*v as usize] == u32::MAX {
                    map[*v as usize] = nodes.len() as u32;
                    nodes.push(self.nodes[*v as usize]);
                    locks.push(self.locks[*v as usize]);
                }
                *v = map[*v as usize];
            }
        }
        SurfaceMesh {
            nodes,
            locks,
            triangles: self.triangles,
            face_ids: self.face_ids,
        }
    }
}

fn angle(a: Point, b: Point, c: Point) -> f64 {
    let (u, v) = (sub(b, a), sub(c, a));
    norm(cross(u, v)).atan2(dot(u, v))
}

fn triangle_angle(p: [Point; 3]) -> f64 {
    [
        angle(p[0], p[1], p[2]),
        angle(p[1], p[2], p[0]),
        angle(p[2], p[0], p[1]),
    ]
    .into_iter()
    .fold(f64::INFINITY, f64::min)
}

/// Remeshes the outward STL surface and preserves the supplied feature segments.
pub fn remesh(
    geometry: &Geometry,
    bvh: &Bvh,
    h: impl Fn(Point) -> f64,
    nodes: &[FeatureNode],
    segments: &[FeatureSegment],
    rounds: u32,
) -> SurfaceMesh {
    let stl = &geometry.mesh;
    let diag = stl.vertices.iter().fold([f64::INFINITY; 3], |mut lo, p| {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
        }
        lo
    });
    let hi = stl
        .vertices
        .iter()
        .fold([f64::NEG_INFINITY; 3], |mut hi, p| {
            for k in 0..3 {
                hi[k] = hi[k].max(p[k]);
            }
            hi
        });
    let diag = dist(diag, hi).max(1.0);
    let mut locks = vec![Lock::Face(u32::MAX); stl.vertices.len()];
    for (t, tri) in stl.triangles.iter().enumerate() {
        for &v in tri {
            if locks[v as usize] == Lock::Face(u32::MAX) {
                locks[v as usize] = Lock::Face(geometry.triangle_face[t]);
            }
        }
    }
    let mut feature = BTreeMap::new();
    for (e, edge) in geometry.edges.iter().enumerate() {
        for w in edge.points.windows(2) {
            feature.insert(key(w[0], w[1]), FeatureInfo { edge: e as u32 });
        }
    }
    let mut work = Work {
        geometry,
        bvh,
        nodes: stl.vertices.clone(),
        locks,
        triangles: stl.triangles.clone(),
        face_ids: geometry.triangle_face.clone(),
        feature,
        fixed: vec![false; stl.vertices.len()],
        old_feature: vec![false; stl.vertices.len()],
        diag,
    };
    for node in nodes {
        work.feature_node(node, geometry);
    }
    for segment in segments {
        let mut ids = Vec::new();
        for &p in &segment.polyline {
            let i = work.polyline_node(p, segment.edge);
            if ids.last() != Some(&i) {
                ids.push(i);
            }
        }
        for w in ids.windows(2) {
            let k = key(w[0], w[1]);
            work.feature
                .get(&k)
                .expect("feature segment must be a chain of STL edges");
        }
    }

    let old: Vec<u32> = (0..work.nodes.len() as u32)
        .filter(|&i| work.old_feature[i as usize] && !work.fixed[i as usize])
        .collect();
    for a in old {
        if !work.triangles.iter().any(|tri| tri.contains(&a)) {
            continue;
        }
        let neighbours: Vec<u32> = work
            .feature
            .iter()
            .filter(|(ab, _)| ab.0 == a || ab.1 == a)
            .map(|(ab, _)| if ab.0 == a { ab.1 } else { ab.0 })
            .collect();
        for b in neighbours {
            if work.try_collapse(a, b, None) {
                break;
            }
        }
    }

    for _ in 0..rounds {
        let edges = work.edges();
        let long: Vec<_> = edges
            .iter()
            .filter(|(ab, ts)| {
                ts.len() == 2 && {
                    let (a, b) = (work.nodes[ab.0 as usize], work.nodes[ab.1 as usize]);
                    dist(a, b) > 4.0 / 3.0 * h(mid(a, b))
                }
            })
            .map(|(ab, _)| *ab)
            .collect();
        for (a, b) in long {
            work.split(a, b, None, None);
        }

        let short: Vec<_> = work
            .edges()
            .into_keys()
            .filter(|ab| {
                let (a, b) = (work.nodes[ab.0 as usize], work.nodes[ab.1 as usize]);
                dist(a, b) < 4.0 / 5.0 * h(mid(a, b))
            })
            .collect();
        for (a, b) in short {
            if !work.try_collapse(a, b, Some(&h)) {
                work.try_collapse(b, a, Some(&h));
            }
        }

        let mut edge_map = work.edges();
        let candidates: Vec<_> = edge_map.keys().copied().collect();
        for (a, b) in candidates {
            let Some((ts, c, d)) = work.flip_data(a, b, &edge_map) else {
                continue;
            };
            let valences = |v: u32| work.neighbours(v).len() as i32;
            let target = |v: u32| match work.locks[v as usize] {
                Lock::Corner(_) | Lock::Edge(_) => 4,
                _ => 6,
            };
            let before: i32 = [a, b, c, d]
                .iter()
                .map(|&v| (valences(v) - target(v)).pow(2))
                .sum();
            let after: i32 = [(a, -1), (b, -1), (c, 1), (d, 1)]
                .iter()
                .map(|&(v, change)| (valences(v) + change - target(v)).pow(2))
                .sum();
            let t0 = work.triangles[ts[0] as usize];
            let (aa, bb) = if (0..3).any(|k| t0[k] == a && t0[(k + 1) % 3] == b) {
                (a, b)
            } else {
                (b, a)
            };
            let old_min =
                triangle_angle(work.triangles[ts[0] as usize].map(|i| work.nodes[i as usize])).min(
                    triangle_angle(work.triangles[ts[1] as usize].map(|i| work.nodes[i as usize])),
                );
            let new_min = triangle_angle([d, c, aa].map(|i| work.nodes[i as usize]))
                .min(triangle_angle([c, d, bb].map(|i| work.nodes[i as usize])));
            if after < before && new_min + 1e-10 >= old_min.min(20.0_f64.to_radians()) {
                work.flip(a, b, &mut edge_map);
            }
        }

        let incident: Vec<Vec<u32>> = (0..work.nodes.len() as u32)
            .map(|v| work.incident(v))
            .collect();
        for v in 0..work.nodes.len() as u32 {
            let Lock::Face(face) = work.locks[v as usize] else {
                continue;
            };
            if incident[v as usize].is_empty() {
                continue;
            }
            let p = work.nodes[v as usize];
            let mut center = [0.0; 3];
            let mut area = 0.0;
            let mut normal_sum = [0.0; 3];
            for &t in &incident[v as usize] {
                let tri = work.triangles[t as usize];
                let pts = tri.map(|i| work.nodes[i as usize]);
                let n = normal(pts[0], pts[1], pts[2]);
                let a = norm(n);
                let c = [0, 1, 2].map(|k| (pts[0][k] + pts[1][k] + pts[2][k]) / 3.0);
                for k in 0..3 {
                    center[k] += a * c[k];
                    normal_sum[k] += n[k];
                }
                area += a;
            }
            if area == 0.0 || norm(normal_sum) == 0.0 {
                continue;
            }
            center = center.map(|x| x / area);
            let n = normal_sum.map(|x| x / norm(normal_sum));
            let delta = sub(center, p);
            let tangent = sub(delta, n.map(|x| x * dot(delta, n)));
            let candidate = work.project_face([0, 1, 2].map(|k| p[k] + tangent[k]), face, geometry);
            if dist(candidate, p) > diag * 1e-12
                && work.valid_move(v, candidate, &incident[v as usize])
            {
                work.nodes[v as usize] = candidate;
            }
            work.repair_angle(v);
        }
    }

    let max_flips = work.triangles.len() * 4 + 16;
    let mut edge_map = work.edges();
    for _ in 0..max_flips {
        let mut changed = false;
        let candidates: Vec<_> = edge_map.keys().copied().collect();
        for (a, b) in candidates {
            let Some((ts, c, d)) = work.flip_data(a, b, &edge_map) else {
                continue;
            };
            let t0 = work.triangles[ts[0] as usize];
            let (aa, bb) = if (0..3).any(|k| t0[k] == a && t0[(k + 1) % 3] == b) {
                (a, b)
            } else {
                (b, a)
            };
            let pa = work.nodes[aa as usize];
            let pb = work.nodes[bb as usize];
            let pc = work.nodes[c as usize];
            let pd = work.nodes[d as usize];
            if angle(pc, pa, pb) + angle(pd, pa, pb) > PI + 1e-10 {
                work.flip(a, b, &mut edge_map);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    work.compact()
}
