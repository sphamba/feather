//! Cuts support and load points and zone boundaries into a copy of the STL. The mesh then
//! follows them as feature vertices and edges.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::layer::segment_distance2;
use super::{Constraints, Lock, Point, Zone};
use crate::geometry::bvh::closest_on_triangle;
use crate::geometry::{Geometry, dot, sub};
use crate::stl::Mesh;

/// Imprinted geometry and the map of its ids back to the source geometry.
pub struct Imprint {
    pub geometry: Geometry,
    /// Points of the zone boundaries with the zone radius.
    pub curve: Vec<(Point, f64)>,
    pub(crate) face_root: Vec<u32>,
    pub(crate) edge_root: Vec<Lock>,
    vertex_root: Vec<Lock>,
}

impl Imprint {
    /// Changes imprinted locks and face ids to the ids of the source geometry.
    pub fn restore(&self, locks: &mut [Lock], face_ids: &mut [u32]) {
        for lock in locks {
            *lock = match *lock {
                Lock::Corner(v) => self.vertex_root[v as usize],
                Lock::Edge(e) => self.edge_root[e as usize],
                Lock::Face(f) => Lock::Face(self.face_root[f as usize]),
                other => other,
            };
        }
        for face in face_ids {
            *face = self.face_root[*face as usize];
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
            .unwrap()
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
                .unwrap();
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
        let (t, q) = self.nearest(point, |_| true).unwrap();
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
    /// apart than `radius / 6` and the local size, then marks the triangles inside.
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
                    if distance(a, b) > (radius / 6.0).min(h(middle)) {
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

/// Imprints the constraints, or `None` if there are none. `h` gives the local mesh size.
pub fn imprint(
    geometry: &Geometry,
    constraints: &Constraints,
    h: impl Fn(Point) -> f64,
) -> Option<Imprint> {
    if constraints.points.is_empty() && constraints.zones.is_empty() {
        return None;
    }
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

    let mut labels: BTreeMap<(u32, &[u32]), u32> = cut
        .face
        .iter()
        .zip(&cut.zones)
        .map(|(&face, zones)| ((face, &zones[..]), 0))
        .collect();
    let mut face_root: Vec<u32> = (0..geometry.faces.len() as u32).collect();
    let mut previous = None;
    for (&(face, _), label) in &mut labels {
        *label = if previous == Some(face) {
            face_root.push(face);
            face_root.len() as u32 - 1
        } else {
            face
        };
        previous = Some(face);
    }
    let triangle_face: Vec<u32> = cut
        .face
        .iter()
        .zip(&cut.zones)
        .map(|(&face, zones)| labels[&(face, &zones[..])])
        .collect();
    let mut vertex_triangle = vec![0; cut.vertices.len()];
    for (t, triangle) in cut.triangles.iter().enumerate() {
        for &v in triangle {
            vertex_triangle[v as usize] = t;
        }
    }
    let imprinted = Geometry::from_faces_with_smoothed_edges(
        Mesh {
            vertices: cut.vertices,
            triangles: cut.triangles,
        },
        triangle_face,
        cut.smoothed,
        &corners,
    );
    let face_of = |t: usize| Lock::Face(face_root[imprinted.triangle_face[t] as usize]);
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
                    cut.edge_of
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
            cut.edge_of
                .get(&key(edge.points[0], edge.points[1]))
                .map_or_else(
                    || Lock::Face(face_root[edge.faces[0] as usize]),
                    |&e| Lock::Edge(e),
                )
        })
        .collect();
    Some(Imprint {
        geometry: imprinted,
        curve: cut.curve,
        face_root,
        edge_root,
        vertex_root,
    })
}
