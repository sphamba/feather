pub mod features;
pub mod imprint;

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use super::{Lock, Point};
use crate::geometry::bvh::{Bvh, closest_on_triangle};
use crate::geometry::{Geometry, cross, dot, edge_triangles, sub, unit};
use crate::io::stl::Mesh;
use features::{FeatureError, FeatureNode, FeatureSegment};

#[derive(Clone)]
struct FeatureInfo {
    edge: u32,
}

/// Closed surface triangles with their geometric locks and STL face ids.
#[derive(Clone)]
pub struct SurfaceMesh {
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    /// Outward triangles.
    pub triangles: Vec<[u32; 3]>,
    pub face_ids: Vec<u32>,
}

struct FaceData {
    mesh: Mesh,
    bvh: Bvh,
    normal: Point,
    planar: bool,
}

struct Work<'a> {
    nodes: Vec<Point>,
    locks: Vec<Lock>,
    triangles: Vec<[u32; 3]>,
    face_ids: Vec<u32>,
    edge_map: BTreeMap<(u32, u32), Vec<u32>>,
    vertex_triangles: Vec<BTreeSet<u32>>,
    faces: &'a [FaceData],
    feature: BTreeMap<(u32, u32), FeatureInfo>,
    fixed: Vec<bool>,
    old_feature: Vec<bool>,
    provenance: Vec<Option<u32>>,
    diag: f64,
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

#[cfg(feature = "threads")]
fn ordered_map<T, R, F>(items: Vec<T>, f: F) -> Vec<R>
where
    T: Send,
    R: Send,
    F: Fn(T) -> R + Send + Sync,
{
    use rayon::prelude::*;
    items.into_par_iter().map(f).collect()
}

#[cfg(not(feature = "threads"))]
fn ordered_map<T, R, F>(items: Vec<T>, f: F) -> Vec<R>
where
    F: Fn(T) -> R,
{
    items.into_iter().map(f).collect()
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
    *tri.iter()
        .find(|&&v| v != a && v != b)
        .expect("a triangle has 3 distinct nodes")
}

impl<'a> Work<'a> {
    fn add_triangle(&mut self, t: u32, tri: [u32; 3]) {
        for k in 0..3 {
            let incident = self
                .edge_map
                .entry(key(tri[k], tri[(k + 1) % 3]))
                .or_default();
            incident.push(t);
            incident.sort_unstable();
        }
        for v in tri {
            self.vertex_triangles[v as usize].insert(t);
        }
    }

    fn remove_triangle(&mut self, t: u32, tri: [u32; 3]) {
        for k in 0..3 {
            let kth = key(tri[k], tri[(k + 1) % 3]);
            if let Some(incident) = self.edge_map.get_mut(&kth) {
                incident.retain(|&v| v != t);
            }
            if self.edge_map.get(&kth).is_some_and(Vec::is_empty) {
                self.edge_map.remove(&kth);
            }
        }
        for v in tri {
            self.vertex_triangles[v as usize].remove(&t);
        }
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
            .incident(a)
            .into_iter()
            .filter(|&t| self.triangles[t as usize].contains(&b))
            .collect();
        let m = self.nodes.len() as u32;
        self.nodes
            .push(point.unwrap_or_else(|| mid(self.nodes[a as usize], self.nodes[b as usize])));
        let info = self.feature.remove(&key(a, b));
        self.provenance.push(info.as_ref().map(|_| m));
        self.locks.push(lock.unwrap_or_else(|| {
            if let Some(info) = &info {
                Lock::Edge(info.edge)
            } else {
                Lock::Face(self.face_ids[incident[0] as usize])
            }
        }));
        self.fixed.push(false);
        self.old_feature.push(false);
        self.vertex_triangles.push(BTreeSet::new());
        if let Some(info) = info {
            self.feature.insert(key(a, m), info.clone());
            self.feature.insert(key(m, b), info);
        }
        for t in incident {
            let tri = self.triangles[t as usize];
            self.remove_triangle(t, tri);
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
            self.add_triangle(t, pair[0]);
            self.add_triangle(self.triangles.len() as u32 - 1, pair[1]);
        }
        m
    }

    fn insert(&mut self, t: u32, p: Point, face: u32) -> u32 {
        let [a, b, c] = self.triangles[t as usize];
        let m = self.nodes.len() as u32;
        self.nodes.push(p);
        self.locks.push(Lock::Face(face));
        self.fixed.push(false);
        self.old_feature.push(false);
        self.provenance.push(None);
        self.vertex_triangles.push(BTreeSet::new());
        self.remove_triangle(t, [a, b, c]);
        self.triangles[t as usize] = [a, b, m];
        self.add_triangle(t, [a, b, m]);
        for tri in [[b, c, m], [c, a, m]] {
            self.triangles.push(tri);
            self.face_ids.push(face);
            self.add_triangle(self.triangles.len() as u32 - 1, tri);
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
        self.vertex_triangles[v as usize].iter().copied().collect()
    }

    fn neighbours(&self, v: u32) -> BTreeSet<u32> {
        self.vertex_triangles[v as usize]
            .iter()
            .flat_map(|&t| self.triangles[t as usize])
            .filter(|&w| w != v)
            .collect()
    }

    fn valid_face(&self, p: [Point; 3], face: u32) -> bool {
        let n = normal(p[0], p[1], p[2]);
        let length = norm(n);
        if length <= self.diag * self.diag * 1e-12 {
            return false;
        }
        let data = &self.faces[face as usize];
        if data.planar {
            return dot(unit(n), data.normal) > 1.0 - 1e-8;
        }
        let center = [0, 1, 2].map(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
        let closest = data.bvh.closest(&data.mesh, center);
        let original =
            data.mesh.triangles[closest.2 as usize].map(|v| data.mesh.vertices[v as usize]);
        let original_normal = normal(original[0], original[1], original[2]);
        let alignment = dot(unit(n), unit(original_normal));
        let edge = dist(p[0], p[1]).max(dist(p[1], p[2])).max(dist(p[2], p[0]));
        // Curved chords use local tests; exact face overlap tests are the upgrade path.
        alignment > 0.5 && closest.0 < 0.25 * edge + self.diag * 1e-10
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
        let removed_t = self.edge_map.get(&k)?.clone();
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
        if self.feature.contains_key(&key(a, b)) {
            return false;
        }
        self.try_feature_collapse(a, b, h)
    }

    fn try_feature_collapse(&mut self, a: u32, b: u32, h: Option<&dyn Fn(Point) -> f64>) -> bool {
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
        let affected = self.incident(a);
        for (ab, info) in moved {
            self.feature.remove(ab);
            let x = if ab.0 == a { ab.1 } else { ab.0 };
            if x != b {
                self.feature.insert(key(b, x), info.clone());
            }
        }
        for t in affected {
            let mut tri = self.triangles[t as usize];
            self.remove_triangle(t, tri);
            if removed_set.contains(&t) {
                tri = [u32::MAX; 3];
            } else {
                for v in &mut tri {
                    if *v == a {
                        *v = b;
                    }
                }
            }
            self.triangles[t as usize] = tri;
            if !removed_set.contains(&t) {
                self.add_triangle(t, tri);
            }
        }
    }

    fn flip_data(&self, a: u32, b: u32) -> Option<([u32; 2], u32, u32)> {
        if self.feature.contains_key(&key(a, b)) {
            return None;
        }
        let ts = self.edge_map.get(&key(a, b))?;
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
        if c == d || self.edge_map.contains_key(&key(c, d)) {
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

    fn flip(&mut self, a: u32, b: u32) -> Option<(u32, u32)> {
        let (ts, c, d) = self.flip_data(a, b)?;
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
            self.remove_triangle(t, tri);
        }
        let new = [[d, c, aa], [c, d, bb]];
        for (t, tri) in ts.into_iter().zip(new) {
            self.triangles[t as usize] = tri;
            self.add_triangle(t, tri);
        }
        Some((c, d))
    }

    fn repair_angle(&mut self, v: u32, optimize_minimum: bool) {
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
        let steps: &[f64] = if optimize_minimum {
            &[0.025, 0.05, 0.1, 0.2, 0.4]
        } else {
            &[0.05, 0.1, 0.2]
        };
        let directions = if optimize_minimum { 16 } else { 8 };
        for &step in steps {
            for k in 0..directions {
                let theta = k as f64 * PI / (directions / 2) as f64;
                let direction =
                    [0, 1, 2].map(|i| step * edge * (theta.cos() * u[i] + theta.sin() * w[i]));
                let candidate = self.project_face([0, 1, 2].map(|i| p[i] + direction[i]), face);
                let quality = local_score(self, candidate);
                if quality > best.0 + 1e-8 && self.valid_move(v, candidate, &incident) {
                    best = (quality, candidate);
                }
            }
        }
        best = (local_angle(self, best.1), best.1);
        if optimize_minimum && best.0 < 20.0_f64.to_radians() {
            for step in [0.025, 0.05, 0.1, 0.2, 0.4] {
                for k in 0..16 {
                    let theta = k as f64 * PI / 8.0;
                    let direction =
                        [0, 1, 2].map(|i| step * edge * (theta.cos() * u[i] + theta.sin() * w[i]));
                    let candidate = self.project_face([0, 1, 2].map(|i| p[i] + direction[i]), face);
                    let quality = local_angle(self, candidate);
                    if quality > best.0 + 1e-8 && self.valid_move(v, candidate, &incident) {
                        best = (quality, candidate);
                    }
                }
            }
        }
        self.nodes[v as usize] = best.1;
    }

    fn project_face(&self, p: Point, face: u32) -> Point {
        let data = &self.faces[face as usize];
        data.bvh.closest(&data.mesh, p).1
    }

    fn prepare_features(&mut self, rounds: u32, h: &dyn Fn(Point) -> f64) {
        for _ in 0..rounds {
            let long: Vec<_> = self
                .feature
                .iter()
                .filter(|(ab, _)| {
                    self.edge_map.contains_key(ab) && {
                        let (a, b) = (self.nodes[ab.0 as usize], self.nodes[ab.1 as usize]);
                        dist(a, b) > 4.0 / 3.0 * h(mid(a, b))
                    }
                })
                .map(|(ab, _)| *ab)
                .collect();
            for (a, b) in long {
                if self.feature.contains_key(&key(a, b)) {
                    self.split(a, b, None, None);
                }
            }

            let short: Vec<_> = self
                .feature
                .keys()
                .copied()
                .filter(|ab| {
                    self.edge_map.contains_key(ab) && {
                        let (a, b) = (self.nodes[ab.0 as usize], self.nodes[ab.1 as usize]);
                        dist(a, b) < 4.0 / 5.0 * h(mid(a, b))
                    }
                })
                .collect();
            for (a, b) in short {
                if !self.try_feature_collapse(a, b, Some(h)) {
                    self.try_feature_collapse(b, a, Some(h));
                }
            }
        }
    }

    fn for_face(&self, face: u32) -> Work<'a> {
        let triangles: Vec<[u32; 3]> = self
            .triangles
            .iter()
            .copied()
            .zip(&self.face_ids)
            .filter(|(_, id)| **id == face)
            .filter(|(tri, _)| tri[0] != u32::MAX)
            .map(|(tri, _)| tri)
            .collect();
        let mut map = vec![u32::MAX; self.nodes.len()];
        let mut nodes = Vec::new();
        let mut locks = Vec::new();
        let mut fixed = Vec::new();
        let mut old_feature = Vec::new();
        let mut provenance = Vec::new();
        for old in triangles.iter().flatten().copied() {
            if map[old as usize] != u32::MAX {
                continue;
            }
            map[old as usize] = nodes.len() as u32;
            nodes.push(self.nodes[old as usize]);
            let lock = self.locks[old as usize];
            locks.push(lock);
            fixed.push(self.fixed[old as usize]);
            old_feature.push(self.old_feature[old as usize]);
            provenance.push(matches!(lock, Lock::Corner(_) | Lock::Edge(_)).then_some(old));
        }
        let triangles: Vec<[u32; 3]> = triangles
            .into_iter()
            .map(|tri| tri.map(|v| map[v as usize]))
            .collect();
        let edge_map = edge_triangles(&triangles);
        let feature = self
            .feature
            .iter()
            .filter(|(ab, _)| {
                let a = map[ab.0 as usize];
                let b = map[ab.1 as usize];
                a != u32::MAX && b != u32::MAX && edge_map.contains_key(&key(a, b))
            })
            .map(|(ab, info)| (key(map[ab.0 as usize], map[ab.1 as usize]), info.clone()))
            .collect();
        let mut vertex_triangles = vec![BTreeSet::new(); nodes.len()];
        for (t, tri) in triangles.iter().enumerate() {
            for v in tri {
                vertex_triangles[*v as usize].insert(t as u32);
            }
        }
        Work {
            nodes,
            locks,
            face_ids: vec![face; triangles.len()],
            triangles,
            edge_map,
            vertex_triangles,
            faces: self.faces,
            feature,
            fixed,
            old_feature,
            provenance,
            diag: self.diag,
        }
    }
}

fn angle(a: Point, b: Point, c: Point) -> f64 {
    let (u, v) = (sub(b, a), sub(c, a));
    norm(cross(u, v)).atan2(dot(u, v))
}

pub(super) fn triangle_angle(p: [Point; 3]) -> f64 {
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
    _bvh: &Bvh,
    h: impl Fn(Point) -> f64 + Sync,
    nodes: &[FeatureNode],
    segments: &[FeatureSegment],
    rounds: u32,
) -> Result<SurfaceMesh, FeatureError> {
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
    let face_data: Vec<FaceData> = ordered_map((0..geometry.faces.len()).collect(), |id| {
        let mesh = Mesh {
            vertices: stl.vertices.clone(),
            triangles: geometry.faces[id]
                .triangles
                .iter()
                .map(|&t| stl.triangles[t as usize])
                .collect(),
        };
        let bvh = Bvh::new(&mesh);
        let reference = mesh.triangles.first().map_or([0.0, 0.0, 1.0], |tri| {
            let p = tri.map(|v| mesh.vertices[v as usize]);
            unit(normal(p[0], p[1], p[2]))
        });
        let planar = mesh.triangles.iter().all(|tri| {
            let p = tri.map(|v| mesh.vertices[v as usize]);
            dot(unit(normal(p[0], p[1], p[2])), reference) > 1.0 - 1e-12
        });
        FaceData {
            mesh,
            bvh,
            normal: reference,
            planar,
        }
    });
    let mut vertex_triangles = vec![BTreeSet::new(); stl.vertices.len()];
    for (t, tri) in stl.triangles.iter().enumerate() {
        for v in tri {
            vertex_triangles[*v as usize].insert(t as u32);
        }
    }
    let mut feature = BTreeMap::new();
    for (e, edge) in geometry.edges.iter().enumerate() {
        for w in edge.points.windows(2) {
            feature.insert(key(w[0], w[1]), FeatureInfo { edge: e as u32 });
        }
    }
    let mut work = Work {
        nodes: stl.vertices.clone(),
        locks,
        triangles: stl.triangles.clone(),
        face_ids: geometry.triangle_face.clone(),
        edge_map: edge_triangles(&stl.triangles),
        vertex_triangles,
        faces: &face_data,
        feature,
        fixed: vec![false; stl.vertices.len()],
        old_feature: vec![false; stl.vertices.len()],
        provenance: (0..stl.vertices.len() as u32).map(Some).collect(),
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
        if let Some(w) = ids
            .windows(2)
            .find(|w| !work.feature.contains_key(&key(w[0], w[1])))
        {
            return Err(FeatureError::CloseFeatures {
                position: work.nodes[w[0] as usize],
            });
        }
    }

    let old: Vec<u32> = (0..work.nodes.len() as u32)
        .filter(|&i| work.old_feature[i as usize] && !work.fixed[i as usize])
        .collect();
    for a in old {
        if work.incident(a).is_empty() {
            continue;
        }
        let neighbours: Vec<u32> = work
            .feature
            .iter()
            .filter(|(ab, _)| ab.0 == a || ab.1 == a)
            .map(|(ab, _)| if ab.0 == a { ab.1 } else { ab.0 })
            .collect();
        for b in neighbours {
            if work.try_feature_collapse(a, b, None) {
                break;
            }
        }
    }

    work.prepare_features(rounds, &h);
    let mut faces: Vec<_> = (0..geometry.faces.len() as u32)
        .map(|face| (face, work.for_face(face)))
        .collect();
    faces.sort_by(|a, b| {
        b.1.triangles
            .len()
            .cmp(&a.1.triangles.len())
            .then_with(|| a.0.cmp(&b.0))
    });
    let faces = ordered_map(faces, |(face, work)| (face, remesh_face(work, rounds, &h)));
    Ok(join_faces(match_gaps(faces, &h)))
}

fn remesh_face<'a>(mut work: Work<'a>, rounds: u32, h: &(dyn Fn(Point) -> f64 + Sync)) -> Work<'a> {
    for _ in 0..rounds {
        let long: Vec<_> = work
            .edge_map
            .iter()
            .filter(|(ab, ts)| {
                ts.len() == 2 && !work.feature.contains_key(ab) && {
                    let (a, b) = (work.nodes[ab.0 as usize], work.nodes[ab.1 as usize]);
                    dist(a, b) > 4.0 / 3.0 * h(mid(a, b))
                }
            })
            .map(|(ab, _)| *ab)
            .collect();
        for (a, b) in long {
            let face = work.face_ids[work.edge_map[&(a, b)][0] as usize];
            let p = mid(work.nodes[a as usize], work.nodes[b as usize]);
            let p = if work.faces[face as usize].planar {
                p
            } else {
                work.project_face(p, face)
            };
            work.split(a, b, Some(p), None);
        }

        let short: Vec<_> = work
            .edge_map
            .keys()
            .copied()
            .filter(|ab| {
                let (a, b) = (work.nodes[ab.0 as usize], work.nodes[ab.1 as usize]);
                dist(a, b) < 4.0 / 5.0 * h(mid(a, b))
            })
            .collect();
        for (a, b) in short {
            if !work.try_collapse(a, b, Some(h)) {
                work.try_collapse(b, a, Some(h));
            }
        }

        let candidates: Vec<_> = work.edge_map.keys().copied().collect();
        let mut valences: Vec<i32> = work
            .vertex_triangles
            .iter()
            .map(|triangles| triangles.len() as i32)
            .collect();
        for (a, b) in candidates {
            let Some((ts, c, d)) = work.flip_data(a, b) else {
                continue;
            };
            let target = |v: u32| match work.locks[v as usize] {
                Lock::Corner(_) | Lock::Edge(_) => 4,
                _ => 6,
            };
            let before: i32 = [a, b, c, d]
                .iter()
                .map(|&v| (valences[v as usize] - target(v)).pow(2))
                .sum();
            let after: i32 = [(a, -1), (b, -1), (c, 1), (d, 1)]
                .iter()
                .map(|&(v, change)| (valences[v as usize] + change - target(v)).pow(2))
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
                work.flip(a, b);
                valences[a as usize] -= 1;
                valences[b as usize] -= 1;
                valences[c as usize] += 1;
                valences[d as usize] += 1;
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
            let candidate = work.project_face([0, 1, 2].map(|k| p[k] + tangent[k]), face);
            if dist(candidate, p) > work.diag * 1e-12
                && work.valid_move(v, candidate, &incident[v as usize])
            {
                work.nodes[v as usize] = candidate;
            }
            work.repair_angle(v, false);
        }
    }
    for _ in 0..8 {
        let mut changed = false;
        let candidates: Vec<_> = work
            .edge_map
            .iter()
            .filter(|(_, ts)| {
                ts.iter().any(|&t| {
                    triangle_angle(work.triangles[t as usize].map(|i| work.nodes[i as usize]))
                        < 20.0_f64.to_radians()
                })
            })
            .map(|(ab, _)| *ab)
            .collect();
        for (a, b) in candidates {
            if work.try_collapse(a, b, Some(h)) || work.try_collapse(b, a, Some(h)) {
                changed = true;
            }
        }
        let candidates: Vec<_> = work
            .edge_map
            .iter()
            .filter(|(_, ts)| {
                ts.iter().any(|&t| {
                    triangle_angle(work.triangles[t as usize].map(|i| work.nodes[i as usize]))
                        < 20.0_f64.to_radians()
                })
            })
            .map(|(ab, _)| *ab)
            .collect();
        for (a, b) in candidates {
            let Some((ts, c, d)) = work.flip_data(a, b) else {
                continue;
            };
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
            if new_min > old_min + 1e-8 {
                work.flip(a, b);
                changed = true;
            }
        }
        for v in 0..work.nodes.len() as u32 {
            work.repair_angle(v, true);
        }
        if !changed {
            break;
        }
    }
    delaunay_flips(&mut work);
    work
}

fn delaunay_flips(work: &mut Work) {
    let max_flips = work.triangles.len() * 4 + 16;
    for _ in 0..max_flips {
        let mut changed = false;
        let candidates: Vec<_> = work.edge_map.keys().copied().collect();
        for (a, b) in candidates {
            let Some((ts, c, d)) = work.flip_data(a, b) else {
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
            let old_min =
                triangle_angle(work.triangles[ts[0] as usize].map(|i| work.nodes[i as usize])).min(
                    triangle_angle(work.triangles[ts[1] as usize].map(|i| work.nodes[i as usize])),
                );
            let new_min = triangle_angle([d, c, aa].map(|i| work.nodes[i as usize]))
                .min(triangle_angle([c, d, bb].map(|i| work.nodes[i as usize])));
            if angle(pc, pa, pb) + angle(pd, pa, pb) > PI + 1e-10
                && new_min + 1e-10 >= old_min.min(20.0_f64.to_radians())
            {
                work.flip(a, b);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

/// Puts a node opposite each face node across a gap narrower than the size. Both walls of the
/// gap then get matching triangles, and their Delaunay tetrahedra do not cross the gap.
fn match_gaps<'a>(
    mut faces: Vec<(u32, Work<'a>)>,
    h: &(dyn Fn(Point) -> f64 + Sync),
) -> Vec<(u32, Work<'a>)> {
    let mut mesh = Mesh {
        vertices: Vec::new(),
        triangles: Vec::new(),
    };
    let mut owner = Vec::new();
    for (f, (_, work)) in faces.iter().enumerate() {
        let offset = mesh.vertices.len() as u32;
        mesh.vertices.extend(&work.nodes);
        for tri in work.triangles.iter().filter(|tri| tri[0] != u32::MAX) {
            mesh.triangles.push(tri.map(|v| v + offset));
            owner.push(f);
        }
    }
    if mesh.triangles.is_empty() {
        return faces;
    }
    let bvh = Bvh::new(&mesh);
    let mut rays = Vec::new();
    for (f, (_, work)) in faces.iter().enumerate() {
        for v in 0..work.nodes.len() {
            if !matches!(work.locks[v], Lock::Face(_)) || work.vertex_triangles[v].is_empty() {
                continue;
            }
            let n = work.vertex_triangles[v].iter().fold([0.0; 3], |sum, &t| {
                let p = work.triangles[t as usize].map(|i| work.nodes[i as usize]);
                let n = normal(p[0], p[1], p[2]);
                [0, 1, 2].map(|k| sum[k] + n[k])
            });
            let (p, n) = (work.nodes[v], unit(n));
            if let Some((t, hit)) = bvh.ray(&mesh, p, n)
                && t < h(p)
            {
                let c = mesh.triangles[hit as usize].map(|i| mesh.vertices[i as usize]);
                if dot(unit(normal(c[0], c[1], c[2])), n) < -0.9 {
                    rays.push((
                        f,
                        v,
                        owner[hit as usize],
                        [0, 1, 2].map(|k| p[k] + t * n[k]),
                    ));
                }
            }
        }
    }
    let mut matched: Vec<Vec<bool>> = faces
        .iter()
        .map(|(_, work)| vec![false; work.nodes.len()])
        .collect();
    let mut changed = vec![false; faces.len()];
    for (f, v, g, q) in rays {
        if matched[f][v] {
            continue;
        }
        let (face, work) = &mut faces[g];
        let (t, q) = (0..work.triangles.len())
            .filter(|&t| work.triangles[t][0] != u32::MAX)
            .map(|t| {
                let c = work.triangles[t].map(|i| work.nodes[i as usize]);
                (t, closest_on_triangle(q, c[0], c[1], c[2]))
            })
            .min_by(|a, b| dist(a.1, q).total_cmp(&dist(b.1, q)))
            .expect("a face has triangles");
        let tri = work.triangles[t];
        let size = h(q);
        let near = tri
            .into_iter()
            .min_by(|&a, &b| {
                dist(work.nodes[a as usize], q).total_cmp(&dist(work.nodes[b as usize], q))
            })
            .expect("a triangle has 3 nodes");
        let m = if dist(work.nodes[near as usize], q) < 0.4 * size {
            let incident = work.incident(near);
            if !matches!(work.locks[near as usize], Lock::Face(_))
                || matched[g][near as usize]
                || !work.valid_move(near, q, &incident)
            {
                continue;
            }
            work.nodes[near as usize] = q;
            near
        } else {
            let (a, b) = (0..3)
                .map(|k| (tri[k], tri[(k + 1) % 3]))
                .min_by(|x, y| {
                    let d = |(a, b): (u32, u32)| {
                        let (pa, pb) = (work.nodes[a as usize], work.nodes[b as usize]);
                        dist(q, closest_on_triangle(q, pa, pb, pb))
                    };
                    d(*x).total_cmp(&d(*y))
                })
                .expect("a triangle has 3 edges");
            let (pa, pb) = (work.nodes[a as usize], work.nodes[b as usize]);
            if dist(q, closest_on_triangle(q, pa, pb, pb)) >= 0.2 * size {
                work.insert(t as u32, q, *face)
            } else if work.feature.contains_key(&key(a, b)) {
                continue;
            } else {
                work.split(a, b, Some(q), Some(Lock::Face(*face)))
            }
        };
        matched[g].resize(work.nodes.len(), false);
        matched[g][m as usize] = true;
        matched[f][v] = true;
        changed[g] = true;
    }
    for ((_, work), changed) in faces.iter_mut().zip(changed) {
        if changed {
            delaunay_flips(work);
        }
    }
    faces
}

fn join_faces(mut faces: Vec<(u32, Work<'_>)>) -> SurfaceMesh {
    faces.sort_by_key(|(face, _)| *face);
    let mut nodes = Vec::new();
    let mut locks = Vec::new();
    let mut triangles = Vec::new();
    let mut face_ids = Vec::new();
    let mut shared = BTreeMap::new();
    for (face, work) in faces {
        let mut map = vec![u32::MAX; work.nodes.len()];
        for tri in work.triangles {
            if tri[0] == u32::MAX {
                continue;
            }
            let mut output = [u32::MAX; 3];
            for (to, from) in output.iter_mut().zip(tri) {
                let from = from as usize;
                let id = if map[from] != u32::MAX {
                    map[from]
                } else if let Some(prepared) = work.provenance[from] {
                    let point = work.nodes[from];
                    let lock = work.locks[from];
                    debug_assert!(matches!(lock, Lock::Corner(_) | Lock::Edge(_)));
                    *shared.entry(prepared).or_insert_with(|| {
                        let id = nodes.len() as u32;
                        nodes.push(point);
                        locks.push(lock);
                        id
                    })
                } else {
                    let id = nodes.len() as u32;
                    nodes.push(work.nodes[from]);
                    locks.push(work.locks[from]);
                    id
                };
                map[from] = id;
                #[cfg(debug_assertions)]
                if let Some(prepared) = work.provenance[from] {
                    debug_assert_eq!(map[from], shared[&prepared]);
                    let id = shared[&prepared];
                    debug_assert_eq!(nodes[id as usize], work.nodes[from]);
                    debug_assert_eq!(locks[id as usize], work.locks[from]);
                }
                *to = id;
            }
            triangles.push(output);
            face_ids.push(face);
        }
    }
    SurfaceMesh {
        nodes,
        locks,
        triangles,
        face_ids,
    }
}
