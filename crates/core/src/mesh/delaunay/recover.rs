//! Boundary recovery and interior extraction for the Delaunay mesher.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use robust::{Coord, orient2d};

use crate::geometry::bvh::{Bvh, closest_on_triangle};
use crate::geometry::{Geometry, cross, dot, edge_triangles, sub};
use crate::mesh::delaunay::Delaunay;
use crate::mesh::surface::SurfaceMesh;
use crate::mesh::{IdMap, IdSet, Lock, Point, group, plural, volume};

/// The size of the enclosing tetrahedron, relative to the bounding box, without inner nodes.
pub const ENCLOSURE: f64 = 4.0;

const FACES: [[usize; 3]; 4] = [[1, 3, 2], [0, 2, 3], [0, 3, 1], [0, 1, 2]];

/// Recovered boundary, inside tetrahedra, and the Delaunay structure used to make them.
pub struct Recovered {
    pub delaunay: Delaunay,
    /// Node locks. The four enclosing nodes are free.
    pub locks: Vec<Lock>,
    /// Positively oriented inside tetrahedra with stable Delaunay node ids.
    pub tets: Vec<[u32; 4]>,
    /// Outward triangles of the split surface.
    pub boundary: Vec<[u32; 3]>,
    /// STL face ids aligned with `boundary`.
    pub face_ids: Vec<u32>,
    pub warnings: Vec<String>,
    pub missing_edges: usize,
    pub missing_faces: usize,
    pub edge_steiner: usize,
    pub face_steiner: usize,
}

/// Attempts one circumcenter split, rolling back if its children are not conforming.
/// A non-conforming split requires persistent constrained recovery as the upgrade path.
pub fn split_recovered_face(
    recovered: &mut Recovered,
    t: usize,
    geometry: &Geometry,
    surface: &BTreeSet<[u32; 3]>,
    max_points: usize,
) -> Option<usize> {
    if max_points == 0 || inner_triangle(&recovered.locks, recovered.boundary[t]) {
        return None;
    }
    let tri = recovered.boundary[t];
    let points = tri.map(|node| recovered.delaunay.nodes[node as usize]);
    let face = recovered.face_ids[t];
    let center = circumcenter(points)?;
    if !strictly_inside(points, center) {
        return None;
    }
    let point = geometry
        .faces
        .get(face as usize)?
        .triangles
        .iter()
        .map(|&t| {
            let [a, b, c] =
                geometry.mesh.triangles[t as usize].map(|i| geometry.mesh.vertices[i as usize]);
            let q = closest_on_triangle(center, a, b, c);
            (distance2(center, q), q)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))?
        .1;
    if !strictly_inside(points, point) {
        return None;
    }
    let expected = recovered.delaunay.nodes.len() as u32;
    let children = [
        [tri[0], tri[1], expected],
        [tri[1], tri[2], expected],
        [tri[2], tri[0], expected],
    ];
    if children.into_iter().any(|child| {
        let points = child.map(|node| {
            if node == expected {
                point
            } else {
                recovered.delaunay.nodes[node as usize]
            }
        });
        !valid_triangle(points)
    }) {
        return None;
    }
    let parent = face_key(tri);
    let first_new = recovered.delaunay.tets.len();
    let id = recovered
        .delaunay
        .try_insert_with_constraints(point, |face| *face == parent || !surface.contains(face));
    if id != Some(expected) {
        return None;
    }
    let delaunay = &recovered.delaunay;
    let mut incidence = BTreeMap::from([(parent, 0_usize)]);
    for child in children {
        incidence.insert(face_key(child), 0);
    }
    for tet in &delaunay.tets[first_new..] {
        for face in FACES {
            if let Some(count) = incidence.get_mut(&face_key(face.map(|i| tet.nodes[i]))) {
                *count += 1;
            }
        }
    }
    let parent_in_cavity = delaunay.last_cavity().iter().any(|&id| {
        let nodes = delaunay.tets[id as usize].nodes;
        FACES
            .iter()
            .any(|face| face_key(face.map(|i| nodes[i])) == parent)
    });
    let complete = parent_in_cavity
        && incidence[&parent] == 0
        && children
            .iter()
            .all(|child| incidence[&face_key(*child)] == 2);
    if !complete {
        recovered.delaunay.undo_last_insert(first_new);
        return None;
    }
    recovered.locks.push(Lock::Face(face));
    recovered.boundary[t] = children[0];
    recovered.boundary.extend_from_slice(&children[1..]);
    recovered.face_ids.extend_from_slice(&[face, face]);
    Some(1)
}

struct Work<'a> {
    delaunay: Delaunay,
    locks: Vec<Lock>,
    triangles: Vec<[u32; 3]>,
    face_ids: Vec<u32>,
    tet_edges: IdMap<(u32, u32), usize>,
    tet_faces: IdMap<[u32; 3], usize>,
    geometry: &'a Geometry,
    warnings: Vec<String>,
}

fn midpoint(a: Point, b: Point) -> Point {
    [0, 1, 2].map(|k| (a[k] + b[k]) / 2.0)
}

fn distance2(a: Point, b: Point) -> f64 {
    dot(sub(a, b), sub(a, b))
}

pub(crate) fn face_key(mut face: [u32; 3]) -> [u32; 3] {
    face.sort_unstable();
    face
}

pub(super) fn inner_triangle(locks: &[Lock], triangle: [u32; 3]) -> bool {
    triangle
        .into_iter()
        .all(|node| locks.get(node as usize) == Some(&Lock::Inner))
}

fn inner_edge(locks: &[Lock], a: u32, b: u32) -> bool {
    [a, b]
        .into_iter()
        .all(|node| locks.get(node as usize) == Some(&Lock::Inner))
}

fn decrement_count<K: Eq + std::hash::Hash>(counts: &mut IdMap<K, usize>, key: K) {
    let count = counts.get_mut(&key).expect("missing tetrahedron incidence");
    *count -= 1;
    if *count == 0 {
        counts.remove(&key);
    }
}

fn projected(p: Point, drop: usize) -> Coord<f64> {
    let axes: Vec<usize> = (0..3).filter(|&k| k != drop).collect();
    Coord {
        x: p[axes[0]],
        y: p[axes[1]],
    }
}

fn valid_triangle(points: [Point; 3]) -> bool {
    if !points.iter().flatten().all(|x| x.is_finite()) {
        return false;
    }
    let normal = cross(sub(points[1], points[0]), sub(points[2], points[0]));
    let drop = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .expect("the range of 3 axes is not empty");
    let p = points.map(|p| projected(p, drop));
    orient2d(p[0], p[1], p[2]) != 0.0
}

/// Smallest barycentric coordinate of a split point. A point on an edge makes a flat child triangle.
const MIN_BARYCENTRIC: f64 = 1e-6;

fn strictly_inside(points: [Point; 3], center: Point) -> bool {
    let normal = cross(sub(points[1], points[0]), sub(points[2], points[0]));
    let drop = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .expect("the range of 3 axes is not empty");
    let p = points.map(|p| projected(p, drop));
    let q = projected(center, drop);
    let orientation = orient2d(p[0], p[1], p[2]);
    orientation != 0.0
        && (0..3).all(|k| orient2d(p[k], p[(k + 1) % 3], q) / orientation > MIN_BARYCENTRIC)
}

fn circumcenter(points: [Point; 3]) -> Option<Point> {
    let ab = sub(points[1], points[0]);
    let ac = sub(points[2], points[0]);
    let normal = cross(ab, ac);
    let scale = 2.0 * dot(normal, normal);
    if !scale.is_finite() || scale == 0.0 {
        return None;
    }
    let x = cross(ac, normal).map(|v| v * dot(ab, ab));
    let y = cross(normal, ab).map(|v| v * dot(ac, ac));
    let center = [0, 1, 2].map(|k| points[0][k] + (x[k] + y[k]) / scale);
    center.iter().all(|x| x.is_finite()).then_some(center)
}

pub(super) fn project_face(geometry: &Geometry, p: Point, face: u32) -> Option<Point> {
    geometry
        .faces
        .get(face as usize)?
        .triangles
        .iter()
        .map(|&t| {
            let [a, b, c] =
                geometry.mesh.triangles[t as usize].map(|i| geometry.mesh.vertices[i as usize]);
            let q = closest_on_triangle(p, a, b, c);
            (distance2(p, q), q)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|x| x.1)
}

pub(in crate::mesh) fn project_feature(geometry: &Geometry, p: Point, edge: u32) -> Option<Point> {
    let points = &geometry.edges.get(edge as usize)?.points;
    points
        .windows(2)
        .map(|segment| {
            let a = geometry.mesh.vertices[segment[0] as usize];
            let b = geometry.mesh.vertices[segment[1] as usize];
            let d = sub(b, a);
            let length2 = dot(d, d);
            let t = if length2 == 0.0 {
                0.0
            } else {
                (dot(sub(p, a), d) / length2).clamp(0.0, 1.0)
            };
            let q = [0, 1, 2].map(|k| a[k] + t * d[k]);
            (distance2(p, q), q)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|x| x.1)
}

fn corner_on_edge(geometry: &Geometry, corner: u32, edge: u32) -> bool {
    let Some(vertex) = geometry.vertices.get(corner as usize) else {
        return false;
    };
    let Some(points) = geometry.edges.get(edge as usize).map(|edge| &edge.points) else {
        return false;
    };
    points.first() == Some(&vertex.point) || points.last() == Some(&vertex.point)
}

pub(in crate::mesh) fn feature_edge(
    geometry: &Geometry,
    locks: &[Lock],
    a: u32,
    b: u32,
) -> Option<u32> {
    use Lock::{Corner, Edge};
    let la = *locks.get(a as usize)?;
    let lb = *locks.get(b as usize)?;
    match (la, lb) {
        (Edge(ea), Edge(eb)) if ea == eb => Some(ea),
        (Corner(c), Edge(e)) | (Edge(e), Corner(c)) if corner_on_edge(geometry, c, e) => Some(e),
        (Corner(ca), Corner(cb)) => {
            let a = geometry.vertices.get(ca as usize)?.point;
            let b = geometry.vertices.get(cb as usize)?.point;
            geometry
                .edges
                .iter()
                .position(|edge| {
                    let ends = [edge.points.first(), edge.points.last()];
                    ends.contains(&Some(&a)) && ends.contains(&Some(&b))
                })
                .map(|edge| edge as u32)
        }
        _ => None,
    }
}

impl Work<'_> {
    fn add_tet_keys(&mut self, nodes: [u32; 4]) {
        for a in 0..4 {
            for b in a + 1..4 {
                let (x, y) = (nodes[a], nodes[b]);
                *self.tet_edges.entry((x.min(y), x.max(y))).or_default() += 1;
            }
        }
        for face in FACES {
            *self
                .tet_faces
                .entry(face_key(face.map(|i| nodes[i])))
                .or_default() += 1;
        }
    }

    fn remove_tet_keys(&mut self, nodes: [u32; 4]) {
        for a in 0..4 {
            for b in a + 1..4 {
                let (x, y) = (nodes[a], nodes[b]);
                decrement_count(&mut self.tet_edges, (x.min(y), x.max(y)));
            }
        }
        for face in FACES {
            decrement_count(&mut self.tet_faces, face_key(face.map(|i| nodes[i])));
        }
    }

    fn initialize_keys(&mut self) {
        let live: Vec<_> = self
            .delaunay
            .live_tets()
            .map(|(_, tet)| tet.nodes)
            .collect();
        self.tet_edges
            .reserve(live.len() + self.delaunay.nodes.len());
        self.tet_faces.reserve(2 * live.len() + live.len() / 8);
        for nodes in live {
            self.add_tet_keys(nodes);
        }
    }

    fn insert_surface_point(&mut self, p: Point, lock: Lock) -> Option<u32> {
        let expected = self.delaunay.nodes.len() as u32;
        let first_new_tet = self.delaunay.tets.len() as u32;
        let id = self.delaunay.insert(p);
        if id != expected {
            self.warnings.push(format!(
                "Ignored duplicate Steiner point at node {id}; the surface was not split."
            ));
            return None;
        }
        let cavity = self.delaunay.last_cavity().to_vec();
        for old in cavity {
            self.remove_tet_keys(self.delaunay.tets[old as usize].nodes);
        }
        for new in first_new_tet..self.delaunay.tets.len() as u32 {
            self.add_tet_keys(self.delaunay.tets[new as usize].nodes);
        }
        self.locks.push(lock);
        Some(id)
    }

    fn split_edge(&mut self, a: u32, b: u32) -> Option<u32> {
        let incident: Vec<u32> = self
            .triangles
            .iter()
            .enumerate()
            .filter(|(_, tri)| tri.contains(&a) && tri.contains(&b))
            .map(|(t, _)| t as u32)
            .collect();
        if incident.is_empty() {
            self.warnings.push(format!(
                "Ignored surface edge ({a}, {b}) without an incident triangle."
            ));
            return None;
        }
        if inner_edge(&self.locks, a, b)
            || incident
                .iter()
                .any(|&t| inner_triangle(&self.locks, self.triangles[t as usize]))
        {
            self.warnings.push(format!(
                "Ignored frozen inner surface edge ({a}, {b}); it cannot be split."
            ));
            return None;
        }
        let feature = feature_edge(self.geometry, &self.locks, a, b);
        let face = self.face_ids[incident[0] as usize];
        let pa = self.delaunay.nodes[a as usize];
        let pb = self.delaunay.nodes[b as usize];
        let midpoint = midpoint(pa, pb);
        let point = if let Some(edge) = feature {
            project_feature(self.geometry, midpoint, edge)
        } else {
            project_face(self.geometry, midpoint, face)
        };
        let Some(point) = point else {
            self.warnings.push(format!(
                "Ignored surface edge ({a}, {b}) because its geometric projection is unavailable."
            ));
            return None;
        };
        if point == pa || point == pb {
            self.warnings.push(format!(
                "Ignored surface edge ({a}, {b}) because its Steiner point is an endpoint."
            ));
            return None;
        }
        for &t in &incident {
            let tri = self.triangles[t as usize];
            let Some(&c) = tri.iter().find(|&&v| v != a && v != b) else {
                self.warnings.push(format!(
                    "Ignored degenerate surface edge ({a}, {b}) in triangle {t}."
                ));
                return None;
            };
            let pc = self.delaunay.nodes[c as usize];
            let valid = if (0..3).any(|k| tri[k] == a && tri[(k + 1) % 3] == b) {
                valid_triangle([pa, point, pc]) && valid_triangle([point, pb, pc])
            } else {
                valid_triangle([pb, point, pc]) && valid_triangle([point, pa, pc])
            };
            if !valid {
                self.warnings.push(format!(
                    "Ignored surface edge ({a}, {b}) because its split makes a degenerate triangle."
                ));
                return None;
            }
        }
        let lock = feature.map_or(Lock::Face(face), Lock::Edge);
        let m = self.insert_surface_point(point, lock)?;
        for &t in incident.iter().rev() {
            let tri = self.triangles[t as usize];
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
            self.triangles[t as usize] = pair[0];
            self.triangles.push(pair[1]);
            self.face_ids.push(self.face_ids[t as usize]);
        }
        Some(m)
    }

    /// Flips a missing edge between two coplanar triangles of one face to the
    /// other diagonal when the tetrahedra have that diagonal. Cocircular points
    /// on a flat face make a valid triangulation that midpoint splits never match.
    fn flip_edge(&mut self, a: u32, b: u32) -> bool {
        let incident: Vec<usize> = (0..self.triangles.len())
            .filter(|&t| self.triangles[t].contains(&a) && self.triangles[t].contains(&b))
            .collect();
        let &[s, t] = incident.as_slice() else {
            return false;
        };
        if self.face_ids[s] != self.face_ids[t]
            || self.face_ids[s] == u32::MAX
            || feature_edge(self.geometry, &self.locks, a, b).is_some()
        {
            return false;
        }
        let (s, t) =
            if (0..3).any(|k| self.triangles[s][k] == a && self.triangles[s][(k + 1) % 3] == b) {
                (s, t)
            } else {
                (t, s)
            };
        let third = |tri: [u32; 3]| {
            *tri.iter()
                .find(|&&v| v != a && v != b)
                .expect("a triangle has 3 distinct nodes")
        };
        let (c, d) = (third(self.triangles[s]), third(self.triangles[t]));
        if !self.tet_edges.contains_key(&(c.min(d), c.max(d)))
            || self
                .triangles
                .iter()
                .any(|tri| tri.contains(&c) && tri.contains(&d))
        {
            return false;
        }
        let [pa, pb, pc, pd] = [a, b, c, d].map(|v| self.delaunay.nodes[v as usize]);
        let n = cross(sub(pb, pa), sub(pc, pa));
        let m = cross(sub(pa, pb), sub(pd, pb));
        let coplanar = dot(n, m) > (1.0 - 1e-9) * dot(n, n).sqrt() * dot(m, m).sqrt();
        let convex = dot(cross(sub(pa, pc), sub(pd, pc)), n) > 0.0
            && dot(cross(sub(pb, pd), sub(pc, pd)), n) > 0.0;
        // A circumcenter split of a needle triangle lands far from it, so a needle
        // triangle must already be a tetrahedron face.
        let needle = [[pc, pa, pd], [pd, pb, pc]].iter().any(|&points| {
            (0..3).any(|k| {
                let (u, v) = (
                    sub(points[(k + 1) % 3], points[k]),
                    sub(points[(k + 2) % 3], points[k]),
                );
                dot(u, v) > NEEDLE_ANGLE.to_radians().cos() * (dot(u, u) * dot(v, v)).sqrt()
            })
        });
        if !coplanar
            || !convex
            || needle
                && ![[c, a, d], [d, b, c]]
                    .iter()
                    .all(|&tri| self.tet_faces.contains_key(&face_key(tri)))
        {
            return false;
        }
        self.triangles[s] = [c, a, d];
        self.triangles[t] = [d, b, c];
        true
    }

    fn split_face_center(&mut self, t: usize) -> Option<u32> {
        let tri = self.triangles[t];
        if inner_triangle(&self.locks, tri) {
            self.warnings.push(format!(
                "Ignored frozen inner surface triangle {tri:?}; it cannot be split."
            ));
            return None;
        }
        let face = self.face_ids[t];
        let points = tri.map(|v| self.delaunay.nodes[v as usize]);
        let center = circumcenter(points)?;
        let point = project_face(self.geometry, center, face)?;
        let replacements = [
            [tri[0], tri[1], 0],
            [tri[1], tri[2], 0],
            [tri[2], tri[0], 0],
        ];
        if replacements.into_iter().any(|new_tri| {
            let points = new_tri.map(|v| {
                if v == 0 {
                    point
                } else {
                    self.delaunay.nodes[v as usize]
                }
            });
            !valid_triangle(points)
        }) {
            self.warnings.push(format!(
                "Rejected a degenerate circumcenter split of surface triangle {tri:?}."
            ));
            return None;
        }
        let m = self.insert_surface_point(point, Lock::Face(face))?;
        let new = [
            [tri[0], tri[1], m],
            [tri[1], tri[2], m],
            [tri[2], tri[0], m],
        ];
        self.triangles[t] = new[0];
        self.triangles.extend_from_slice(&new[1..]);
        self.face_ids.extend_from_slice(&[face, face]);
        Some(m)
    }

    fn split_face(&mut self, t: usize) -> Option<u32> {
        let tri = self.triangles[t];
        if let Some((a, b)) = (0..3).map(|k| (tri[k], tri[(k + 1) % 3])).find(|&(a, b)| {
            !self.tet_edges.contains_key(&(a.min(b), a.max(b))) && !inner_edge(&self.locks, a, b)
        }) {
            return self.split_edge(a, b);
        }
        let points = tri.map(|v| self.delaunay.nodes[v as usize]);
        if let Some(center) = circumcenter(points)
            && strictly_inside(points, center)
        {
            // Split a feature segment instead when the circumcenter is inside its diametral ball (Shewchuk 2002).
            let encroached = self.triangles.iter().find_map(|tri| {
                (0..3).map(|k| (tri[k], tri[(k + 1) % 3])).find(|&(a, b)| {
                    let [pa, pb] = [a, b].map(|v| self.delaunay.nodes[v as usize]);
                    distance2(center, midpoint(pa, pb)) < distance2(pa, pb) / 4.0
                        && feature_edge(self.geometry, &self.locks, a, b).is_some()
                })
            });
            if let Some((a, b)) = encroached {
                return self.split_edge(a, b);
            }
            if let Some(node) = self.split_face_center(t) {
                return Some(node);
            }
        }
        let mut longest = (tri[0], tri[1]);
        let mut length = distance2(points[0], points[1]);
        for (a, b, pa, pb) in [
            (tri[1], tri[2], points[1], points[2]),
            (tri[2], tri[0], points[2], points[0]),
        ] {
            let candidate = distance2(pa, pb);
            if candidate > length {
                longest = (a, b);
                length = candidate;
            }
        }
        self.split_edge(longest.0, longest.1)
    }
}

/// Recovery rounds with splits only, before flips are also tried.
const SPLIT_ROUNDS: usize = 3;
const NEEDLE_ANGLE: f64 = 3.0;

/// Stops a split cycle next to a frozen boundary. Such a cycle does not end, and the layer repairs the remaining constraints.
/// A cycle at one fault can double the missing count in each round, so a count above twice the minimum also stops it.
struct Stall {
    frozen: bool,
    fewest: usize,
    rounds: usize,
}

impl Stall {
    fn new(work: &Work) -> Self {
        Self {
            frozen: work.locks.contains(&Lock::Inner),
            fewest: usize::MAX,
            rounds: 0,
        }
    }

    fn stalled(&mut self, missing: usize) -> bool {
        if missing < self.fewest {
            (self.fewest, self.rounds) = (missing, 0);
        } else {
            self.rounds += 1;
        }
        self.frozen && (self.rounds > 8 || missing > 2 * self.fewest + 100)
    }
}

fn recover_edges(work: &mut Work, max_steiner: usize) -> usize {
    let mut count = 0;
    let mut stall = Stall::new(work);
    for round in 0.. {
        if count >= max_steiner {
            break;
        }
        let missing: Vec<_> = edge_triangles(&work.triangles)
            .into_keys()
            .filter(|edge| !work.tet_edges.contains_key(edge))
            .collect();
        if missing.is_empty() || stall.stalled(missing.len()) {
            break;
        }
        let before = count;
        for (a, b) in missing {
            if count >= max_steiner {
                break;
            }
            if !work.tet_edges.contains_key(&(a.min(b), a.max(b)))
                && (round >= SPLIT_ROUNDS && work.flip_edge(a, b)
                    || !inner_edge(&work.locks, a, b) && work.split_edge(a, b).is_some())
            {
                count += 1;
            }
        }
        if count == before {
            break;
        }
    }
    count
}

fn recover_faces(work: &mut Work, max_steiner: usize) -> usize {
    let mut count = 0;
    let mut stall = Stall::new(work);
    for round in 0.. {
        if count >= max_steiner {
            break;
        }
        let missing: Vec<_> = work
            .triangles
            .iter()
            .enumerate()
            .filter(|(_, tri)| {
                !work.tet_faces.contains_key(&face_key(**tri))
                    && !inner_triangle(&work.locks, **tri)
            })
            .map(|(t, &tri)| (t, tri))
            .collect();
        if missing.is_empty() || stall.stalled(missing.len()) {
            break;
        }
        let before = count;
        for (t, tri) in missing {
            if count >= max_steiner {
                break;
            }
            if work.triangles[t] == tri
                && !work.tet_faces.contains_key(&face_key(tri))
                && (round >= SPLIT_ROUNDS
                    && (0..3).any(|k| {
                        let (a, b) = (tri[k], tri[(k + 1) % 3]);
                        !work.tet_edges.contains_key(&(a.min(b), a.max(b))) && work.flip_edge(a, b)
                    })
                    || work.split_face(t).is_some())
            {
                count += 1;
            }
        }
        if count == before {
            break;
        }
    }
    count
}

fn add_winding_warning(recovered: &mut Recovered, geometry: &Geometry, bvh: &Bvh) {
    let samples = recovered.tets.len().min(8);
    let mut outside = 0;
    for sample in 0..samples {
        let index = if samples == 1 {
            0
        } else {
            sample * (recovered.tets.len() - 1) / (samples - 1)
        };
        let points = recovered.tets[index].map(|node| recovered.delaunay.nodes[node as usize]);
        let center = [0, 1, 2].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / 4.0);
        if bvh.winding_number(&geometry.mesh, center) < 0.5 {
            let longest = (0..4)
                .flat_map(|i| (i + 1..4).map(move |j| (i, j)))
                .map(|(i, j)| distance2(points[i], points[j]))
                .fold(0.0_f64, f64::max)
                .sqrt();
            if bvh.closest(&geometry.mesh, center).0 > 0.25 * longest {
                outside += 1;
            }
        }
    }
    if outside > 0 {
        recovered.warnings.push(format!(
            "Winding-number check found {outside} outside centroids among {samples} inside tetrahedra."
        ));
    }
}

/// Recovers the split surface in a Delaunay mesh and extracts its inside tetrahedra.
pub fn recover(
    surface: SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    max_steiner: usize,
) -> Recovered {
    recover_with_insertion_hook(surface, geometry, bvh, max_steiner, |_| {})
}

/// Recovers with a wider finite enclosure for a failed default recovery.
pub fn recover_with_enclosure(
    surface: SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    max_steiner: usize,
    enclosure: f64,
) -> Recovered {
    recover_with_insertion_hook_enclosure(surface, geometry, bvh, max_steiner, |_| {}, enclosure)
}

/// Calls `inserted` with the live tetrahedron count after initial Delaunay insertion.
pub fn recover_with_insertion_hook(
    surface: SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    max_steiner: usize,
    inserted: impl FnOnce(usize),
) -> Recovered {
    recover_with_insertion_hook_enclosure(surface, geometry, bvh, max_steiner, inserted, ENCLOSURE)
}

fn initial_delaunay(nodes: &[Point], geometry: &Geometry, enclosure: f64) -> (Delaunay, Vec<u32>) {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in nodes.iter().chain(&geometry.mesh.vertices) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let mut delaunay = Delaunay::new_with_enclosure(lo, hi, enclosure);
    let ids = delaunay.insert_all(nodes);
    (delaunay, ids)
}

/// The edges between `nodes` of the Delaunay tetrahedralization that the recovery starts from,
/// as sorted node pairs.
pub fn delaunay_edges(nodes: &[Point], geometry: &Geometry, enclosure: f64) -> BTreeSet<[u32; 2]> {
    let (delaunay, ids) = initial_delaunay(nodes, geometry, enclosure);
    let mut node = vec![u32::MAX; delaunay.nodes.len()];
    for (old, &new) in ids.iter().enumerate() {
        node[new as usize] = old as u32;
    }
    let mut edges = BTreeSet::new();
    for (_, tet) in delaunay.live_tets() {
        let tet = tet.nodes.map(|id| node[id as usize]);
        for i in 0..4 {
            for j in i + 1..4 {
                if tet[i] != u32::MAX && tet[j] != u32::MAX {
                    edges.insert([tet[i].min(tet[j]), tet[i].max(tet[j])]);
                }
            }
        }
    }
    edges
}

fn recover_with_insertion_hook_enclosure(
    surface: SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    max_steiner: usize,
    inserted: impl FnOnce(usize),
    enclosure: f64,
) -> Recovered {
    let SurfaceMesh {
        nodes,
        locks: surface_locks,
        mut triangles,
        face_ids,
    } = surface;
    let (delaunay, ids) = initial_delaunay(&nodes, geometry, enclosure);
    let mut locks = vec![Lock::Free; delaunay.nodes.len()];
    for (old, &new) in ids.iter().enumerate() {
        locks[new as usize] = surface_locks[old];
    }
    for tri in &mut triangles {
        *tri = tri.map(|node| ids[node as usize]);
    }
    let mut work = Work {
        delaunay,
        locks,
        triangles,
        face_ids,
        tet_edges: IdMap::default(),
        tet_faces: IdMap::default(),
        geometry,
        warnings: Vec::new(),
    };
    work.initialize_keys();
    inserted(work.delaunay.live_tets().count());

    let edge_steiner = recover_edges(&mut work, max_steiner);
    let face_steiner = recover_faces(&mut work, max_steiner - edge_steiner);
    let missing_edges = edge_triangles(&work.triangles)
        .into_keys()
        .filter(|edge| !work.tet_edges.contains_key(edge))
        .count();
    let missing_faces = work
        .triangles
        .iter()
        .filter(|tri| !work.tet_faces.contains_key(&face_key(**tri)))
        .count();
    if missing_edges > 0 || missing_faces > 0 {
        let reason = if edge_steiner + face_steiner >= max_steiner {
            format!("the Steiner point limit ({})", group(max_steiner))
        } else {
            "no further valid split".to_owned()
        };
        work.warnings.push(format!(
            "Boundary recovery stopped at {reason}: {} and {} remain missing.",
            plural(missing_edges, "surface edge"),
            plural(missing_faces, "surface face"),
        ));
    }

    let boundary_keys: IdSet<_> = work.triangles.iter().copied().map(face_key).collect();
    let mut outside = vec![false; work.delaunay.tets.len()];
    let mut queue = VecDeque::new();
    for (id, tet) in work.delaunay.live_tets() {
        if tet
            .nodes
            .iter()
            .any(|&node| Delaunay::is_enclosing_node(node))
        {
            outside[id as usize] = true;
            queue.push_back(id);
        }
    }
    while let Some(id) = queue.pop_front() {
        let tet = work.delaunay.tets[id as usize];
        for opposite in 0..4 {
            let Some(next) = tet.neighbors[opposite] else {
                continue;
            };
            if outside[next as usize]
                || !work.delaunay.tets[next as usize]
                    .neighbors
                    .contains(&Some(id))
            {
                continue;
            }
            let key = face_key(FACES[opposite].map(|i| tet.nodes[i]));
            if !boundary_keys.contains(&key) {
                outside[next as usize] = true;
                queue.push_back(next);
            }
        }
    }
    let tets: Vec<_> = work
        .delaunay
        .live_tets()
        .filter(|(id, tet)| {
            !outside[*id as usize]
                && !tet
                    .nodes
                    .iter()
                    .any(|&node| Delaunay::is_enclosing_node(node))
        })
        .map(|(_, tet)| {
            debug_assert!(volume(tet.nodes.map(|node| work.delaunay.nodes[node as usize])) > 0.0);
            tet.nodes
        })
        .collect();

    let mut recovered = Recovered {
        delaunay: work.delaunay,
        locks: work.locks,
        tets,
        boundary: work.triangles,
        face_ids: work.face_ids,
        warnings: work.warnings,
        missing_edges,
        missing_faces,
        edge_steiner,
        face_steiner,
    };
    let mut incidence = IdMap::<[u32; 3], usize>::default();
    for tet in &recovered.tets {
        for face in FACES {
            *incidence.entry(face_key(face.map(|i| tet[i]))).or_default() += 1;
        }
    }
    let bad = recovered
        .boundary
        .iter()
        .filter(|tri| !matches!(incidence.get(&face_key(**tri)), Some(1 | 2)))
        .count();
    if bad > 0 {
        recovered.warnings.push(format!(
            "{} final boundary triangles have no inside tetrahedron or more than two.",
            group(bad)
        ));
    }
    add_winding_warning(&mut recovered, geometry, bvh);
    recovered
}
