//! Cuts support and load points and zone boundaries into a copy of the STL. The mesh then
//! follows them as feature vertices and edges. The copy joins the faces at each tangent edge
//! that is not in `Constraints::edges`, so the mesh can go across it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::geometry::bvh::{Bvh, closest_on_triangle};
use crate::geometry::simplify::{merge, root};
use crate::geometry::{Geometry, dot, sub};
use crate::io::stl::Mesh;
use crate::mesh::layer::segment_distance2;
use crate::mesh::{Constraints, Lock, Point, Zone};

/// The largest distance between two adjacent boundary vertices of a zone, as a fraction of its
/// radius.
pub(crate) const BOUNDARY_SPACING: f64 = 1.0 / 6.0;

/// Imprinted geometry and the map of its ids back to the source geometry.
pub struct Imprint {
    pub geometry: Geometry,
    /// Points of the zone boundaries with the zone radius.
    pub curve: Vec<(Point, f64)>,
    /// One source face of each face.
    pub(crate) face_root: Vec<u32>,
    pub(crate) edge_root: Vec<Lock>,
    vertex_root: Vec<Lock>,
    /// Faces that join more than one source face.
    joined: Vec<bool>,
    /// Source face of each STL triangle.
    triangle_root: Vec<u32>,
    edge_of: HashMap<Key, u32>,
}

impl Imprint {
    /// Changes imprinted locks and face ids to the ids of the source geometry. On a joined face,
    /// a node or a boundary triangle gets the source face of the STL triangle nearest to it (to
    /// its centroid for a triangle).
    pub fn restore(
        &self,
        nodes: &[Point],
        triangles: impl FnOnce() -> Vec<[u32; 3]>,
        locks: &mut [Lock],
        face_ids: &mut [u32],
    ) {
        let mesh = &self.geometry.mesh;
        let bvh = self.joined.contains(&true).then(|| Bvh::new(mesh));
        let face = |f: u32, p: Point| match &bvh {
            Some(bvh) if self.joined[f as usize] => {
                self.triangle_root[bvh.closest(mesh, p).2 as usize]
            }
            _ => self.face_root[f as usize],
        };
        for (lock, &p) in locks.iter_mut().zip(nodes) {
            *lock = match *lock {
                Lock::Corner(v) => self.vertex_root[v as usize],
                // A joined edge can go through more than one source edge.
                Lock::Edge(e) if bvh.is_some() => {
                    let edge = &self.geometry.edges[e as usize];
                    let distance = |s: &&[u32]| {
                        let [a, b] = [s[0], s[1]].map(|v| mesh.vertices[v as usize]);
                        segment_distance2(p, p, a, b)
                    };
                    let nearest = edge
                        .points
                        .windows(2)
                        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
                        .expect("an edge has 2 points or more");
                    self.edge_of
                        .get(&key(nearest[0], nearest[1]))
                        .map_or_else(|| Lock::Face(face(edge.faces[0], p)), |&id| Lock::Edge(id))
                }
                Lock::Edge(e) => self.edge_root[e as usize],
                Lock::Face(f) => Lock::Face(face(f, p)),
                other => other,
            };
        }
        if bvh.is_some() {
            for (id, triangle) in face_ids.iter_mut().zip(triangles()) {
                let [a, b, c] = triangle.map(|v| nodes[v as usize]);
                *id = face(*id, [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0));
            }
        } else {
            for id in face_ids {
                *id = self.face_root[*id as usize];
            }
        }
    }
}

type Key = (u32, u32);

fn key(a: u32, b: u32) -> Key {
    (a.min(b), a.max(b))
}

fn distance(a: Point, b: Point) -> f64 {
    dot(sub(a, b), sub(a, b)).sqrt()
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    [0, 1, 2].map(|k| a[k] + t * (b[k] - a[k]))
}

struct Cut {
    vertices: Vec<Point>,
    triangles: Vec<[u32; 3]>,
    face: Vec<u32>,
    zones: Vec<Vec<u32>>,
    region: Vec<bool>,
    adjacent: HashMap<Key, Vec<u32>>,
    edge_of: HashMap<Key, u32>,
    smoothed: BTreeSet<Key>,
    curve: Vec<(Point, f64)>,
}

impl Cut {
    fn new(geometry: &Geometry) -> Self {
        let mut cut = Cut {
            vertices: geometry.mesh.vertices.clone(),
            triangles: geometry.mesh.triangles.clone(),
            face: geometry.triangle_face.clone(),
            zones: vec![Vec::new(); geometry.mesh.triangles.len()],
            region: vec![false; geometry.mesh.triangles.len()],
            adjacent: HashMap::new(),
            edge_of: HashMap::new(),
            smoothed: geometry.smoothed_edges.clone(),
            curve: Vec::new(),
        };
        for t in 0..cut.triangles.len() as u32 {
            for edge in cut.edges(t) {
                cut.adjacent.entry(edge).or_default().push(t);
            }
        }
        for (id, edge) in geometry.edges.iter().enumerate() {
            for pair in edge.points.windows(2) {
                cut.edge_of.insert(key(pair[0], pair[1]), id as u32);
            }
        }
        cut
    }

    /// The imprint of the cut copy. `group` gives the face that each source face joins. The
    /// triangles of a face with the same zones make one face.
    fn finish(self, geometry: &Geometry, group: &[u32], corners: &BTreeSet<u32>) -> Imprint {
        let mut labels: BTreeMap<(u32, &[u32]), u32> = self
            .face
            .iter()
            .zip(&self.zones)
            .map(|(&face, zones)| ((group[face as usize], &zones[..]), 0))
            .collect();
        let mut next = geometry.faces.len() as u32;
        let mut previous = None;
        for (&(face, _), label) in &mut labels {
            *label = if previous == Some(face) {
                next += 1;
                next - 1
            } else {
                face
            };
            previous = Some(face);
        }
        let triangle_face: Vec<u32> = self
            .face
            .iter()
            .zip(&self.zones)
            .map(|(&face, zones)| labels[&(group[face as usize], &zones[..])])
            .collect();
        let mut vertex_triangle = vec![0; self.vertices.len()];
        for (t, triangle) in self.triangles.iter().enumerate() {
            for &v in triangle {
                vertex_triangle[v as usize] = t;
            }
        }
        let imprinted = Geometry::from_faces_with_smoothed_edges(
            Mesh {
                vertices: self.vertices,
                triangles: self.triangles,
            },
            triangle_face,
            self.smoothed,
            corners,
        );
        let face_root: Vec<u32> = imprinted
            .faces
            .iter()
            .map(|face| self.face[face.triangles[0] as usize])
            .collect();
        let joined = imprinted
            .faces
            .iter()
            .zip(&face_root)
            .map(|(face, &root)| {
                face.triangles
                    .iter()
                    .any(|&t| self.face[t as usize] != root)
            })
            .collect();
        let face_of = |t: usize| Lock::Face(self.face[t]);
        let source: HashMap<u32, u32> = geometry
            .vertices
            .iter()
            .enumerate()
            .map(|(id, vertex)| (vertex.point, id as u32))
            .collect();
        let vertex_root = imprinted
            .vertices
            .iter()
            .map(|vertex| {
                let point = vertex.point;
                source.get(&point).map_or_else(
                    || {
                        self.edge_of
                            .iter()
                            .find(|((a, b), _)| *a == point || *b == point)
                            .map_or_else(
                                || face_of(vertex_triangle[point as usize]),
                                |(_, &e)| Lock::Edge(e),
                            )
                    },
                    |&id| Lock::Corner(id),
                )
            })
            .collect();
        let edge_root = imprinted
            .edges
            .iter()
            .map(|edge| {
                self.edge_of
                    .get(&key(edge.points[0], edge.points[1]))
                    .map_or_else(
                        || Lock::Face(face_root[edge.faces[0] as usize]),
                        |&e| Lock::Edge(e),
                    )
            })
            .collect();
        Imprint {
            geometry: imprinted,
            curve: self.curve,
            face_root,
            edge_root,
            vertex_root,
            joined,
            triangle_root: self.face,
            edge_of: self.edge_of,
        }
    }
    fn edges(&self, t: u32) -> [Key; 3] {
        let tri = self.triangles[t as usize];
        [0, 1, 2].map(|k| key(tri[k], tri[(k + 1) % 3]))
    }

    fn centre(&self, t: u32) -> Point {
        let [a, b, c] = self.triangles[t as usize].map(|v| self.vertices[v as usize]);
        [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0)
    }

    fn longest(&self, t: u32) -> (f64, Key) {
        self.edges(t)
            .map(|(a, b)| {
                let (pa, pb) = (self.vertices[a as usize], self.vertices[b as usize]);
                (distance(pa, pb), (a, b))
            })
            .into_iter()
            .max_by(|x, y| x.0.total_cmp(&y.0))
            .expect("a triangle has 3 edges")
    }

    fn replace(&mut self, t: u32, triangles: &[[u32; 3]]) {
        for edge in self.edges(t) {
            if let Some(list) = self.adjacent.get_mut(&edge) {
                list.retain(|&other| other != t);
            }
        }
        for (i, &triangle) in triangles.iter().enumerate() {
            let id = if i == 0 {
                self.triangles[t as usize] = triangle;
                t
            } else {
                self.triangles.push(triangle);
                self.face.push(self.face[t as usize]);
                self.zones.push(self.zones[t as usize].clone());
                self.region.push(self.region[t as usize]);
                self.triangles.len() as u32 - 1
            };
            for edge in self.edges(id) {
                self.adjacent.entry(edge).or_default().push(id);
            }
        }
    }

    fn split_edge(&mut self, a: u32, b: u32, point: Point) -> u32 {
        let m = self.vertices.len() as u32;
        self.vertices.push(point);
        let edge = key(a, b);
        if let Some(id) = self.edge_of.remove(&edge) {
            self.edge_of.extend([(key(a, m), id), (key(m, b), id)]);
        }
        if self.smoothed.remove(&edge) {
            self.smoothed.extend([key(a, m), key(m, b)]);
        }
        for t in self.adjacent.remove(&edge).unwrap_or_default() {
            let tri = self.triangles[t as usize];
            let k = (0..3)
                .find(|&k| key(tri[k], tri[(k + 1) % 3]) == edge)
                .expect("the triangle has the edge");
            let (x, y, c) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
            self.replace(t, &[[x, m, c], [m, y, c]]);
        }
        m
    }

    /// Triangle with the surface point nearest to `point` among the triangles that `ok` accepts.
    fn nearest(&self, point: Point, ok: impl Fn(u32) -> bool) -> Option<(u32, Point)> {
        (0..self.triangles.len() as u32)
            .filter(|&t| ok(t))
            .map(|t| {
                let [a, b, c] = self.triangles[t as usize].map(|v| self.vertices[v as usize]);
                (t, closest_on_triangle(point, a, b, c))
            })
            .min_by(|x, y| distance(x.1, point).total_cmp(&distance(y.1, point)))
    }

    /// STL vertex at the point `q` of triangle `t`.
    fn insert_at(&mut self, t: u32, q: Point) -> u32 {
        let tri = self.triangles[t as usize];
        let tolerance = 1e-6 * self.longest(t).0;
        if let Some(&v) = tri
            .iter()
            .find(|&&v| distance(self.vertices[v as usize], q) <= tolerance)
        {
            return v;
        }
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            let (pa, pb) = (self.vertices[a as usize], self.vertices[b as usize]);
            let along = sub(pb, pa);
            let foot = lerp(pa, pb, dot(sub(q, pa), along) / dot(along, along));
            if distance(foot, q) <= tolerance {
                return self.split_edge(a, b, foot);
            }
        }
        let m = self.vertices.len() as u32;
        self.vertices.push(q);
        let [a, b, c] = tri;
        self.replace(t, &[[a, b, m], [b, c, m], [c, a, m]]);
        m
    }

    /// STL vertex at the surface point nearest to `point`.
    fn insert_point(&mut self, point: Point) -> u32 {
        let (t, q) = self
            .nearest(point, |_| true)
            .expect("the surface has triangles");
        self.insert_at(t, q)
    }

    fn flood(&self, seeds: &[u32], ok: impl Fn(u32) -> bool) -> Vec<bool> {
        let mut seen = vec![false; self.triangles.len()];
        let mut stack: Vec<u32> = seeds.iter().copied().filter(|&t| ok(t)).collect();
        for &t in &stack {
            seen[t as usize] = true;
        }
        while let Some(t) = stack.pop() {
            for edge in self.edges(t) {
                for &next in &self.adjacent[&edge] {
                    if !seen[next as usize] && ok(next) {
                        seen[next as usize] = true;
                        stack.push(next);
                    }
                }
            }
        }
        seen
    }

    /// Cuts the zone boundary into the triangles near it, with boundary vertices no farther
    /// apart than `BOUNDARY_SPACING * radius` and the local size, then marks the triangles inside.
    fn zone(&mut self, id: u32, zone: &Zone, h: &dyn Fn(Point) -> f64) {
        let radius = zone.radius;
        let tolerance = 1e-6 * radius;
        let segments: Vec<(Point, Point)> = zone
            .polylines
            .iter()
            .filter(|polyline| !polyline.is_empty())
            .flat_map(|polyline| polyline.windows(polyline.len().min(2)))
            .map(|segment| (segment[0], segment[segment.len() - 1]))
            .collect();
        let closest = |p: Point| {
            segments
                .iter()
                .map(|&(a, b)| {
                    let along = sub(b, a);
                    let length = dot(along, along);
                    let t = if length > 0.0 {
                        dot(sub(p, a), along) / length
                    } else {
                        0.0
                    };
                    lerp(a, b, t.clamp(0.0, 1.0))
                })
                .min_by(|x, y| distance(*x, p).total_cmp(&distance(*y, p)))
                .unwrap_or([f64::INFINITY; 3])
        };
        let measure = |p: Point| distance(p, closest(p));
        if let [polyline] = &zone.polylines[..]
            && let [point] = polyline[..]
        {
            self.insert_point(point);
        }
        let mut d: Vec<f64> = Vec::new();
        let extend = |cut: &Cut, d: &mut Vec<f64>| {
            let start = d.len();
            d.extend(cut.vertices[start..].iter().map(|&p| measure(p)));
        };
        extend(self, &mut d);
        let seeds = |cut: &Cut, d: &[f64]| -> Vec<u32> {
            (0..cut.triangles.len() as u32)
                .filter(|&t| {
                    cut.triangles[t as usize]
                        .iter()
                        .any(|&v| d[v as usize] <= tolerance)
                })
                .collect()
        };
        let Some(&first) = seeds(self, &d).first() else {
            return;
        };
        let clip = zone.clip.then_some(self.face[first as usize]);
        let on_face = |cut: &Cut, t: u32| clip.is_none_or(|face| cut.face[t as usize] == face);
        let level = |d: &[f64], v: u32| {
            let value = d[v as usize] - radius;
            if value.abs() <= tolerance { 0.0 } else { value }
        };
        let bisect = |pa: Point, pb: Point| {
            let inside = measure(pa) < radius;
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..60 {
                let middle = 0.5 * (lo + hi);
                if (measure(lerp(pa, pb, middle)) < radius) == inside {
                    lo = middle;
                } else {
                    hi = middle;
                }
            }
            lerp(pa, pb, 0.5 * (lo + hi))
        };
        let crossing = |cut: &Cut, d: &[f64], (a, b): Key| {
            (level(d, a) * level(d, b) < 0.0)
                .then(|| bisect(cut.vertices[a as usize], cut.vertices[b as usize]))
        };
        self.region = self.flood(&seeds(self, &d), |t| {
            let [a, b, c] = self.triangles[t as usize].map(|v| self.vertices[v as usize]);
            on_face(self, t)
                && segments.iter().any(|&(p, q)| {
                    [p, q]
                        .iter()
                        .any(|&x| distance(x, closest_on_triangle(x, a, b, c)) <= radius)
                        || [(a, b), (b, c), (c, a)]
                            .iter()
                            .any(|&(x, y)| segment_distance2(p, q, x, y) <= radius * radius)
                })
        });

        let mut dips = BTreeMap::new();
        for t in (0..self.triangles.len() as u32).filter(|&t| self.region[t as usize]) {
            for (a, b) in self.edges(t) {
                let (pa, pb) = (self.vertices[a as usize], self.vertices[b as usize]);
                let (da, db) = (d[a as usize], d[b as usize]);
                if level(&d, a) <= 0.0
                    || level(&d, b) <= 0.0
                    || da + db - distance(pa, pb) >= 2.0 * radius
                {
                    continue;
                }
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..60 {
                    let (x, y) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
                    if measure(lerp(pa, pb, x)) < measure(lerp(pa, pb, y)) {
                        hi = y;
                    } else {
                        lo = x;
                    }
                }
                let point = lerp(pa, pb, 0.5 * (lo + hi));
                if measure(point) < radius - tolerance {
                    dips.insert((a, b), point);
                }
            }
        }
        for ((a, b), point) in dips {
            self.split_edge(a, b, point);
        }
        extend(self, &mut d);

        loop {
            let mut targets = Vec::new();
            for t in (0..self.triangles.len() as u32).filter(|&t| self.region[t as usize]) {
                let points: Vec<Point> = self.triangles[t as usize]
                    .iter()
                    .filter(|&&v| level(&d, v) == 0.0)
                    .map(|&v| self.vertices[v as usize])
                    .chain(
                        self.edges(t)
                            .into_iter()
                            .filter_map(|e| crossing(self, &d, e)),
                    )
                    .collect();
                if let [a, b] = points[..] {
                    let middle = lerp(a, b, 0.5);
                    if distance(a, b) > (BOUNDARY_SPACING * radius).min(h(middle)) {
                        targets.push((middle, distance(a, b) / 4.0));
                    }
                }
            }
            let count = self.vertices.len();
            for (middle, snap) in targets {
                let q = closest(middle);
                let away = sub(middle, q);
                let length = dot(away, away).sqrt();
                if length <= tolerance {
                    continue;
                }
                let guess = [0, 1, 2].map(|k| q[k] + radius * away[k] / length);
                let Some((_, guess)) = self.nearest(guess, |t| self.region[t as usize]) else {
                    continue;
                };
                let end = lerp(middle, guess, 2.0);
                let on_curve = if (measure(middle) < radius) == (measure(end) < radius) {
                    guess
                } else {
                    bisect(middle, end)
                };
                let Some((t, q)) = self.nearest(on_curve, |t| self.region[t as usize]) else {
                    continue;
                };
                if self.triangles[t as usize]
                    .iter()
                    .any(|&v| level(&d, v) == 0.0 && distance(self.vertices[v as usize], q) < snap)
                {
                    continue;
                }
                if let Some((edge, x)) = self
                    .edges(t)
                    .into_iter()
                    .filter_map(|edge| crossing(self, &d, edge).map(|x| (edge, x)))
                    .find(|&(_, x)| distance(x, q) < snap)
                {
                    self.split_edge(edge.0, edge.1, x);
                    extend(self, &mut d);
                    continue;
                }
                let v = self.insert_at(t, q);
                extend(self, &mut d);
                d[v as usize] = radius;
            }
            if self.vertices.len() == count {
                break;
            }
        }

        let mut crossings = BTreeMap::new();
        for t in (0..self.triangles.len() as u32).filter(|&t| self.region[t as usize]) {
            for edge in self.edges(t) {
                if let Some(point) = crossing(self, &d, edge) {
                    crossings.insert(edge, point);
                }
            }
        }
        for ((a, b), point) in crossings {
            self.split_edge(a, b, point);
        }
        extend(self, &mut d);
        let on_curve: BTreeSet<u32> = (0..self.triangles.len())
            .filter(|&t| self.region[t])
            .flat_map(|t| self.triangles[t])
            .filter(|&v| level(&d, v) == 0.0)
            .collect();
        self.curve.extend(
            on_curve
                .into_iter()
                .map(|v| (self.vertices[v as usize], radius)),
        );
        let inside = self.flood(&seeds(self, &d), |t| {
            let levels = self.triangles[t as usize].map(|v| level(&d, v));
            self.region[t as usize]
                && on_face(self, t)
                && levels.iter().all(|&value| value <= 0.0)
                && (levels.iter().any(|&value| value < 0.0) || measure(self.centre(t)) < radius)
        });
        for (t, inside) in inside.into_iter().enumerate() {
            if inside {
                self.zones[t].push(id);
            }
        }
    }
}

/// The root face of each face, where the faces join across the tangent edges out of `kept`.
fn tangent_groups(geometry: &Geometry, kept: &[u32]) -> Vec<u32> {
    let mut group: Vec<u32> = (0..geometry.faces.len() as u32).collect();
    for ((id, edge), tangent) in geometry
        .edges
        .iter()
        .enumerate()
        .zip(geometry.tangent_edges())
    {
        if tangent && !kept.contains(&(id as u32)) {
            merge(&mut group, edge.faces[0], edge.faces[1]);
        }
    }
    for face in 0..group.len() as u32 {
        group[face as usize] = root(&mut group, face);
    }
    group
}

/// Imprints the constraints, or `None` if there are none and no faces join. `h` gives the local
/// mesh size.
pub fn imprint(
    geometry: &Geometry,
    constraints: &Constraints,
    h: impl Fn(Point) -> f64,
) -> Option<Imprint> {
    let group = tangent_groups(geometry, &constraints.edges);
    if constraints.points.is_empty()
        && constraints.zones.is_empty()
        && group.iter().enumerate().all(|(face, &g)| face as u32 == g)
    {
        return None;
    }
    let mut cut = Cut::new(geometry);
    let corners: BTreeSet<u32> = constraints
        .points
        .iter()
        .map(|&point| cut.insert_point(point))
        .collect();
    for (id, zone) in constraints.zones.iter().enumerate() {
        if zone.radius > 0.0 {
            cut.zone(id as u32, zone, &h);
        }
    }

    Some(cut.finish(geometry, &group, &corners))
}

/// A cut through a thin area: the plane through `origin` with the unit normal `normal`, on the
/// points at `along` in [0, `length`] and at `inward` in [0, `depth`] from `origin`.
pub struct PlaneCut {
    pub origin: Point,
    pub normal: Point,
    pub along: Point,
    pub length: f64,
    pub inward: Point,
    pub depth: f64,
}

/// Cuts the planes into a copy of the STL. Each piece of a face between the cuts becomes a face.
/// The STL of `geometry` with a vertex at each of the surface `points`, the face of each triangle,
/// and the vertex of each point. The STL vertices of `geometry` keep their ids.
pub(in crate::mesh) fn with_vertices(
    geometry: &Geometry,
    points: &[Point],
) -> (Mesh, Vec<u32>, Vec<u32>) {
    let mut cut = Cut::new(geometry);
    // Ceiling: each point scans all triangles. Upgrade: a BVH that follows the splits.
    let ids = points
        .iter()
        .map(|&point| cut.insert_point(point))
        .collect();
    let mesh = Mesh {
        vertices: cut.vertices,
        triangles: cut.triangles,
    };
    (mesh, cut.face, ids)
}

pub fn cut_planes(geometry: &Geometry, planes: &[PlaneCut]) -> Imprint {
    let mut cut = Cut::new(geometry);
    let size = crate::mesh::default_size(&geometry.mesh.vertices);
    let tolerance = 1e-9 * size;
    let mut segments = BTreeSet::new();
    for plane in planes {
        let level = |p: Point| {
            let d = dot(sub(p, plane.origin), plane.normal);
            if d.abs() <= tolerance { 0.0 } else { d }
        };
        let inside = |p: Point| {
            let offset = sub(p, plane.origin);
            (-tolerance..=plane.length + tolerance).contains(&dot(offset, plane.along))
                && (-tolerance..=plane.depth + tolerance).contains(&dot(offset, plane.inward))
        };
        let ends = |cut: &Cut, (a, b): Key| [a, b].map(|v| cut.vertices[v as usize]);
        let mut crossings: Vec<(Key, Point)> = cut
            .adjacent
            .keys()
            .filter_map(|&edge| {
                let [pa, pb] = ends(&cut, edge);
                let (da, db) = (level(pa), level(pb));
                let x = lerp(pa, pb, da / (da - db));
                (da * db < 0.0 && inside(x)).then_some((edge, x))
            })
            .collect();
        crossings.sort_unstable_by_key(|&(edge, _)| edge);
        for ((a, b), x) in crossings {
            cut.split_edge(a, b, x);
        }
        segments.extend(cut.adjacent.keys().copied().filter(|&edge| {
            let [pa, pb] = ends(&cut, edge);
            level(pa) == 0.0 && level(pb) == 0.0 && inside(lerp(pa, pb, 0.5))
        }));
    }
    let mut piece = vec![u32::MAX; cut.triangles.len()];
    let mut count = vec![0; geometry.faces.len()];
    for seed in 0..cut.triangles.len() {
        if piece[seed] != u32::MAX {
            continue;
        }
        let face = cut.face[seed] as usize;
        piece[seed] = count[face];
        let mut stack = vec![seed as u32];
        while let Some(t) = stack.pop() {
            for edge in cut.edges(t) {
                if segments.contains(&edge) {
                    continue;
                }
                for &next in &cut.adjacent[&edge] {
                    if piece[next as usize] == u32::MAX && cut.face[next as usize] as usize == face
                    {
                        piece[next as usize] = count[face];
                        stack.push(next);
                    }
                }
            }
        }
        count[face] += 1;
    }
    for (zones, &piece) in cut.zones.iter_mut().zip(&piece) {
        zones.push(piece);
    }
    cut.finish(geometry, &tangent_groups(geometry, &[]), &BTreeSet::new())
}
