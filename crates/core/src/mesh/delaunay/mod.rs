pub mod mesher;
pub mod recover;
pub mod refine;

use std::cmp::Reverse;
use std::collections::hash_map::Entry;

use robust::{Coord3D, insphere, orient3d};

use super::{IdMap, IdSet, Point};

const FACES: [[usize; 3]; 4] = [[1, 3, 2], [0, 2, 3], [0, 3, 1], [0, 1, 2]];

#[derive(Clone, Copy, Debug)]
pub struct Tetrahedron {
    pub nodes: [u32; 4],
    pub neighbors: [Option<u32>; 4],
    pub removed: bool,
}

#[derive(Clone)]
pub struct Delaunay {
    pub nodes: Vec<Point>,
    pub tets: Vec<Tetrahedron>,
    cavity_marks: Vec<u32>,
    cavity_generation: u32,
    bbox_lo: Point,
    bbox_hi: Point,
    scale: f64,
    point_ids: IdMap<[u64; 3], u32>,
    last: u32,
    last_cavity: Vec<u32>,
    lateral: IdMap<u64, (u32, usize, bool)>,
}

#[derive(Clone, Copy)]
struct BoundaryFace {
    nodes: [u32; 3],
    old_tet: u32,
    outside: Option<u32>,
}

fn coord(p: Point) -> Coord3D<f64> {
    Coord3D {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

fn face(nodes: &[u32; 4], opposite: usize) -> [u32; 3] {
    FACES[opposite].map(|i| nodes[i])
}

fn point_key(p: Point) -> [u64; 3] {
    p.map(|x| {
        if x == 0.0 {
            0.0f64.to_bits()
        } else {
            x.to_bits()
        }
    })
}

fn mix64(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn spread(x: u64) -> u64 {
    let mut x = x;
    x = (x | (x << 32)) & 0x001f00000000ffff;
    x = (x | (x << 16)) & 0x001f0000ff0000ff;
    x = (x | (x << 8)) & 0x100f00f00f00f00f;
    x = (x | (x << 4)) & 0x10c30c30c30c30c3;
    (x | (x << 2)) & 0x1249249249249249
}

impl Delaunay {
    pub fn new(bbox_lo: Point, bbox_hi: Point) -> Self {
        Self::new_with_enclosure(bbox_lo, bbox_hi, 4.0)
    }

    pub(crate) fn new_with_enclosure(bbox_lo: Point, bbox_hi: Point, enclosure: f64) -> Self {
        assert!(
            bbox_lo.iter().chain(&bbox_hi).all(|x| x.is_finite()),
            "Delaunay bounding-box coordinates must be finite"
        );
        assert!(
            (0..3).all(|k| bbox_lo[k] <= bbox_hi[k]),
            "Delaunay bounding-box lower bounds must not exceed upper bounds"
        );
        let scale = (0..3).map(|k| bbox_hi[k] - bbox_lo[k]).fold(0.0, f64::max);
        assert!(
            scale.is_finite() && scale > 0.0,
            "Delaunay bounding box must have a finite, nonzero scale"
        );
        let center = [0, 1, 2].map(|k| bbox_lo[k] + (bbox_hi[k] - bbox_lo[k]) / 2.0);
        // Finite enclosing nodes can affect very flat hull tets; symbolic infinite nodes remove this limit.
        let width = enclosure * scale;
        let nodes = vec![
            center.map(|x| x - width),
            [
                center[0] + 3.0 * width,
                center[1] - width,
                center[2] - width,
            ],
            [
                center[0] - width,
                center[1] + 3.0 * width,
                center[2] - width,
            ],
            [
                center[0] - width,
                center[1] - width,
                center[2] + 3.0 * width,
            ],
        ];
        assert!(
            nodes.iter().flatten().all(|x| x.is_finite()),
            "Delaunay bounding box is too large to construct an enclosing tetrahedron"
        );
        assert!(
            Self::orient(nodes[0], nodes[1], nodes[2], nodes[3]) < 0.0,
            "Delaunay enclosing tetrahedron is degenerate"
        );
        Self {
            nodes,
            tets: vec![Tetrahedron {
                nodes: [0, 1, 2, 3],
                neighbors: [None; 4],
                removed: false,
            }],
            cavity_marks: vec![0],
            cavity_generation: 0,
            bbox_lo,
            bbox_hi,
            scale,
            point_ids: IdMap::default(),
            last: 0,
            last_cavity: Vec::new(),
            lateral: IdMap::default(),
        }
    }

    pub fn insert(&mut self, p: Point) -> u32 {
        self.insert_with_constraints(p, |_| true)
    }

    pub fn insert_all(&mut self, points: &[Point]) -> Vec<u32> {
        for &p in points {
            self.validate_point(p);
        }
        self.nodes.reserve(points.len());
        self.point_ids.reserve(points.len());
        let mut order: Vec<_> = points
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let level = self.brio_level(p);
                let start = mix64(u64::from(level) + 0x9e37_79b9_7f4a_7c15);
                (Reverse(level), self.morton(p).wrapping_add(start), i)
            })
            .collect();
        order.sort_unstable();
        let mut ids = vec![0; points.len()];
        for (_, _, i) in order {
            ids[i] = self.insert(points[i]);
        }
        ids
    }

    pub fn insert_with_constraints<F>(&mut self, p: Point, can_cross: F) -> u32
    where
        F: FnMut(&[u32; 3]) -> bool,
    {
        self.try_insert_with_constraints(p, can_cross)
            .expect("Delaunay cavity cannot be retriangulated at the inserted point")
    }

    pub(crate) fn try_insert_with_constraints<F>(
        &mut self,
        p: Point,
        mut can_cross: F,
    ) -> Option<u32>
    where
        F: FnMut(&[u32; 3]) -> bool,
    {
        self.validate_point(p);
        if let Some(&id) = self.point_ids.get(&point_key(p)) {
            return Some(id);
        }
        let mut cavity = std::mem::take(&mut self.last_cavity);
        cavity.clear();

        let start = self.locate(p);
        assert!(
            self.conflicts(start, p),
            "Delaunay located tetrahedron does not conflict with the point"
        );
        // An even mark is a cavity tetrahedron, the next odd mark is a tetrahedron that
        // does not conflict with `p`.
        let generation = self.next_generation();
        cavity.push(start);
        self.cavity_marks[start as usize] = generation;
        let mut index = 0;
        while let Some(&current) = cavity.get(index) {
            index += 1;
            let tet = self.tets[current as usize];
            for i in 0..4 {
                if let Some(next) = tet.neighbors[i] {
                    assert!(
                        !self.tets[next as usize].removed,
                        "Delaunay live tetrahedron has a removed neighbor"
                    );
                    let mark = self.cavity_marks[next as usize];
                    if mark == generation || mark == generation + 1 {
                        continue;
                    }
                    if !self.conflicts(next, p) {
                        self.cavity_marks[next as usize] = generation + 1;
                        continue;
                    }
                    let mut key = face(&tet.nodes, i);
                    key.sort_unstable();
                    if can_cross(&key) {
                        self.cavity_marks[next as usize] = generation;
                        cavity.push(next);
                    }
                }
            }
        }

        self.replace_cavity(p, cavity)
    }

    /// Returns the cavity of `p` from the walk that starts at `start`, and the
    /// tetrahedra next to it, without a change to the mesh. Returns `None` if `p` is
    /// a node or if the cavity and its neighbors have more than `limit` tetrahedra.
    pub(crate) fn find_cavity<F>(
        &self,
        start: u32,
        p: Point,
        limit: usize,
        mut can_cross: F,
    ) -> Option<(Vec<u32>, Vec<u32>)>
    where
        F: FnMut(&[u32; 3]) -> bool,
    {
        if self.point_ids.contains_key(&point_key(p)) {
            return None;
        }
        let start = self.locate_from(start, p);
        let mut seen = IdSet::default();
        seen.insert(start);
        let (mut cavity, mut shell) = (vec![start], Vec::new());
        let mut index = 0;
        while let Some(&current) = cavity.get(index) {
            if cavity.len() + shell.len() > limit {
                return None;
            }
            index += 1;
            let tet = self.tets[current as usize];
            for i in 0..4 {
                let Some(next) = tet.neighbors[i] else {
                    continue;
                };
                if seen.contains(&next) {
                    continue;
                }
                if !self.conflicts(next, p) {
                    seen.insert(next);
                    shell.push(next);
                    continue;
                }
                let mut key = face(&tet.nodes, i);
                key.sort_unstable();
                if can_cross(&key) {
                    seen.insert(next);
                    cavity.push(next);
                } else {
                    shell.push(next);
                }
            }
        }
        Some((cavity, shell))
    }

    /// Inserts `p` into the cavity from `find_cavity`. The cavity and the
    /// tetrahedra next to it must not have changed since then.
    pub(crate) fn insert_cavity(&mut self, p: Point, cavity: Vec<u32>) -> Option<u32> {
        if self.point_ids.contains_key(&point_key(p)) {
            return None;
        }
        let generation = self.next_generation();
        for &current in &cavity {
            self.cavity_marks[current as usize] = generation;
        }
        self.replace_cavity(p, cavity)
    }

    fn next_generation(&mut self) -> u32 {
        self.cavity_generation = self.cavity_generation.wrapping_add(2);
        if self.cavity_generation < 2 {
            self.cavity_marks.fill(0);
            self.cavity_generation = 2;
        }
        self.cavity_generation
    }

    fn replace_cavity(&mut self, p: Point, cavity: Vec<u32>) -> Option<u32> {
        let generation = self.cavity_generation;
        let mut boundary = Vec::with_capacity(4 * cavity.len());
        for &current in &cavity {
            let tet = self.tets[current as usize];
            for i in 0..4 {
                if tet.neighbors[i]
                    .is_none_or(|next| self.cavity_marks[next as usize] != generation)
                {
                    boundary.push(BoundaryFace {
                        nodes: face(&tet.nodes, i),
                        old_tet: current,
                        outside: tet.neighbors[i],
                    });
                }
            }
        }

        let new_node = u32::try_from(self.nodes.len()).expect("Delaunay has too many nodes");
        let first_new_tet =
            u32::try_from(self.tets.len()).expect("Delaunay has too many tetrahedra");
        if !boundary.iter().all(|base| {
            Self::orient(
                self.nodes[base.nodes[0] as usize],
                self.nodes[base.nodes[1] as usize],
                self.nodes[base.nodes[2] as usize],
                p,
            ) < 0.0
        }) {
            return None;
        }
        let replacements = boundary;
        self.tets.reserve(replacements.len());
        self.cavity_marks.reserve(replacements.len());

        self.nodes.push(p);
        self.point_ids.insert(point_key(p), new_node);
        for &current in &cavity {
            self.tets[current as usize].removed = true;
        }
        for (i, base) in replacements.iter().enumerate() {
            let new_tet = first_new_tet + i as u32;
            if let Some(outside) = base.outside {
                let slot = (0..4)
                    .find(|&slot| self.tets[outside as usize].neighbors[slot] == Some(base.old_tet))
                    .expect("Delaunay neighbor relation is not reciprocal");
                self.tets[outside as usize].neighbors[slot] = Some(new_tet);
            }
            self.tets.push(Tetrahedron {
                nodes: [base.nodes[0], base.nodes[1], base.nodes[2], new_node],
                neighbors: [None, None, None, base.outside],
                removed: false,
            });
            self.cavity_marks.push(0);
        }

        let mut lateral = std::mem::take(&mut self.lateral);
        lateral.clear();
        for (i, base) in replacements.iter().enumerate() {
            let current = first_new_tet + i as u32;
            for opposite in 0..3 {
                // The lateral face holds `new_node` and the base edge without `opposite`.
                let [u, v] = [1, 2].map(|k| base.nodes[(opposite + k) % 3]);
                let key = u64::from(u.min(v)) << 32 | u64::from(u.max(v));
                match lateral.entry(key) {
                    Entry::Vacant(entry) => {
                        entry.insert((current, opposite, false));
                    }
                    Entry::Occupied(mut entry) => {
                        let &(other, other_opposite, linked) = entry.get();
                        assert!(!linked, "Delaunay cavity boundary is not manifold");
                        self.tets[other as usize].neighbors[other_opposite] = Some(current);
                        self.tets[current as usize].neighbors[opposite] = Some(other);
                        entry.get_mut().2 = true;
                    }
                }
            }
        }
        self.lateral = lateral;
        self.last = first_new_tet;
        self.last_cavity = cavity;
        Some(new_node)
    }

    pub(crate) fn last_cavity(&self) -> &[u32] {
        &self.last_cavity
    }

    /// Starts the next point location walk at the live tetrahedron `id`.
    pub(crate) fn walk_from(&mut self, id: u32) {
        assert!(
            !self.tets[id as usize].removed,
            "Delaunay walk must start at a live tetrahedron"
        );
        self.last = id;
    }

    /// Removes the point of the last successful insertion. `first_new_tet` is the
    /// tetrahedron count before that insertion. New tetrahedra follow the order of
    /// the cavity boundary faces.
    pub(crate) fn undo_last_insert(&mut self, first_new_tet: usize) {
        let generation = self.cavity_generation;
        let mut new_tet = first_new_tet as u32;
        for &current in &self.last_cavity {
            let tet = self.tets[current as usize];
            for next in tet.neighbors {
                if next.is_some_and(|next| self.cavity_marks[next as usize] == generation) {
                    continue;
                }
                if let Some(outside) = next {
                    let slot = (0..4)
                        .find(|&slot| self.tets[outside as usize].neighbors[slot] == Some(new_tet))
                        .expect("Delaunay neighbor relation is not reciprocal");
                    self.tets[outside as usize].neighbors[slot] = Some(current);
                }
                new_tet += 1;
            }
            self.tets[current as usize].removed = false;
        }
        assert_eq!(
            new_tet as usize,
            self.tets.len(),
            "Delaunay undo does not match the last insertion"
        );
        self.tets.truncate(first_new_tet);
        self.cavity_marks.truncate(first_new_tet);
        let p = self.nodes.pop().expect("Delaunay has no inserted point");
        self.point_ids.remove(&point_key(p));
        self.last = self.last_cavity[0];
    }

    pub const fn is_enclosing_node(node: u32) -> bool {
        node < 4
    }

    pub fn live_tets(&self) -> impl Iterator<Item = (u32, &Tetrahedron)> {
        self.tets
            .iter()
            .enumerate()
            .filter(|(_, tet)| !tet.removed)
            .map(|(i, tet)| (i as u32, tet))
    }

    pub fn output_tets(&self) -> impl Iterator<Item = &Tetrahedron> {
        self.live_tets().filter_map(|(_, tet)| {
            (!tet.nodes.iter().any(|&node| Self::is_enclosing_node(node))).then_some(tet)
        })
    }

    fn validate_point(&self, p: Point) {
        assert!(
            p.iter().all(|x| x.is_finite()),
            "Delaunay point coordinates must be finite"
        );
        assert!(
            (0..3).all(|k| self.bbox_lo[k] <= p[k] && p[k] <= self.bbox_hi[k]),
            "Delaunay point must lie inside the bounding box"
        );
    }

    fn brio_level(&self, p: Point) -> u32 {
        let key = point_key(p);
        mix64(key[0] ^ key[1].rotate_left(21) ^ key[2].rotate_left(42)).trailing_zeros()
    }

    fn morton(&self, p: Point) -> u64 {
        let mut code = 0;
        for (k, &x) in p.iter().enumerate() {
            let unit = ((x - self.bbox_lo[k]) / self.scale).clamp(0.0, 1.0);
            let coordinate = (unit * 0x1f_ffff as f64) as u64;
            code |= spread(coordinate) << k;
        }
        code
    }

    pub(super) fn orient(a: Point, b: Point, c: Point, d: Point) -> f64 {
        orient3d(coord(a), coord(b), coord(c), coord(d))
    }

    fn orientation(&self, nodes: [u32; 4]) -> f64 {
        Self::orient(
            self.nodes[nodes[0] as usize],
            self.nodes[nodes[1] as usize],
            self.nodes[nodes[2] as usize],
            self.nodes[nodes[3] as usize],
        )
    }

    fn locate(&self, p: Point) -> u32 {
        self.locate_from(self.last, p)
    }

    fn locate_from(&self, start: u32, p: Point) -> u32 {
        let mut current = start;
        let mut steps = 0;
        loop {
            assert!(
                steps < self.tets.len(),
                "Delaunay visibility walk did not terminate"
            );
            steps += 1;
            let tet = self.tets[current as usize];
            assert!(
                !tet.removed,
                "Delaunay visibility walk reached a removed tetrahedron"
            );
            debug_assert!(self.orientation(tet.nodes) < 0.0);
            let mut outside = None;
            for i in 0..4 {
                let [a, b, c] = face(&tet.nodes, i);
                if Self::orient(
                    self.nodes[a as usize],
                    self.nodes[b as usize],
                    self.nodes[c as usize],
                    p,
                ) > 0.0
                {
                    outside = Some(i);
                    break;
                }
            }
            if let Some(i) = outside {
                current =
                    tet.neighbors[i].expect("Delaunay point is outside the enclosing tetrahedron");
            } else {
                return current;
            }
        }
    }

    fn conflicts(&self, id: u32, p: Point) -> bool {
        let tet = self.tets[id as usize];
        debug_assert!(self.orientation(tet.nodes) < 0.0);
        let n = [tet.nodes[1], tet.nodes[0], tet.nodes[2], tet.nodes[3]];
        insphere(
            coord(self.nodes[n[0] as usize]),
            coord(self.nodes[n[1] as usize]),
            coord(self.nodes[n[2] as usize]),
            coord(self.nodes[n[3] as usize]),
            coord(p),
        ) > 0.0
    }
}
