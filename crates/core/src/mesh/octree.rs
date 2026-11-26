use super::Point;
use std::collections::{HashMap, HashSet, VecDeque};

/// (level, min corner in units of half the finest width).
pub(crate) type Key = (u32, [i64; 3]);

/// Graded octree of Labelle and Shewchuk (2007), section 5. A split always creates all 8 children,
/// so the leaves tile the root cube. Ceiling: the paper creates only some children, which gives
/// fewer tets in the transition regions; upgrade with a child mask per octant.
pub struct Octree {
    pub origin: Point,
    pub width: f64,
    pub max_depth: u32,
    pub(crate) nodes: HashSet<Key>,
}

pub(crate) fn corner(q: [i64; 3], s: i64, i: usize) -> [i64; 3] {
    std::array::from_fn(|a| q[a] + s * ((i >> a) & 1) as i64)
}

impl Octree {
    /// `refine(min_corner, width)`: user criterion (size field, feature nodes, conflict requests).
    /// `f(p)`: implicit function, used for the continuation condition at the probe points.
    /// Applies `refine` until stable, then the continuation and weak balance conditions until
    /// stable, bounded by `max_depth`.
    pub fn build(
        origin: Point,
        width: f64,
        max_depth: u32,
        refine: impl Fn(Point, f64) -> bool,
        f: impl Fn(Point) -> f64,
    ) -> Self {
        Self::build_inner(origin, width, max_depth, false, |_, p, w| refine(p, w), f)
    }

    /// Omits continuation requests. Size refinement stops at `size_max_depth`; feature and
    /// conflict refinement can continue to `max_depth`.
    pub fn build_graded(
        origin: Point,
        width: f64,
        max_depth: u32,
        size_max_depth: u32,
        size_refine: impl Fn(Point, f64) -> bool,
        feature_refine: impl Fn(Point, f64) -> bool,
        f: impl Fn(Point) -> f64,
    ) -> Self {
        Self::build_inner(
            origin,
            width,
            max_depth,
            true,
            |l, p, w| (l < size_max_depth && size_refine(p, w)) || feature_refine(p, w),
            f,
        )
    }

    fn build_inner(
        origin: Point,
        width: f64,
        max_depth: u32,
        graded_surface: bool,
        refine: impl Fn(u32, Point, f64) -> bool,
        f: impl Fn(Point) -> f64,
    ) -> Self {
        let mut t = Octree {
            origin,
            width,
            max_depth,
            nodes: HashSet::from([(0, [0; 3])]),
        };
        let mut stack = vec![(0, [0; 3])];
        while let Some((l, q)) = stack.pop() {
            if l < max_depth && refine(l, t.point(q), t.width_at(l)) {
                stack.extend(t.split((l, q)));
            }
        }
        let mut cache = HashMap::new();
        let mut sign = |k: [i64; 3]| {
            *cache
                .entry(k)
                .or_insert_with(|| f(t_point(origin, t_unit(width, max_depth), k)))
        };
        let mut work: VecDeque<Key> = t.leaf_keys().collect();
        let mut queued: HashSet<Key> = work.iter().copied().collect();
        while let Some(k) = work.pop_front() {
            queued.remove(&k);
            if k.0 >= max_depth || !t.nodes.contains(&k) || !t.is_leaf(k) {
                continue;
            }
            let mut todo = vec![];
            t.requests(k, &mut sign, graded_surface, &mut todo);
            todo.sort_unstable();
            todo.dedup();
            for k in todo {
                if k.0 < max_depth && t.nodes.contains(&k) && t.is_leaf(k) {
                    t.split_and_enqueue(k, &mut work, &mut queued);
                }
            }
        }
        t
    }

    pub fn leaves(&self) -> impl Iterator<Item = (Point, f64)> + '_ {
        self.leaf_keys()
            .map(|(l, q)| (self.point(q), self.width_at(l)))
    }

    pub fn leaf_containing(&self, p: Point) -> Option<(Point, f64)> {
        let r = self.size(0);
        let mut x = [0; 3];
        for a in 0..3 {
            let u = (p[a] - self.origin[a]) / self.unit();
            if !(0.0..=r as f64).contains(&u) {
                return None;
            }
            x[a] = (u as i64).min(r - 1);
        }
        let (mut l, mut q) = (0, [0; 3]);
        while !self.is_leaf((l, q)) {
            l += 1;
            let s = self.size(l);
            q = x.map(|v| v / s * s);
        }
        Some((self.point(q), self.width_at(l)))
    }

    pub(crate) fn size(&self, level: u32) -> i64 {
        1 << (self.max_depth + 1 - level)
    }

    pub(crate) fn unit(&self) -> f64 {
        t_unit(self.width, self.max_depth)
    }

    pub(crate) fn width_at(&self, level: u32) -> f64 {
        self.size(level) as f64 * self.unit()
    }

    pub(crate) fn point(&self, k: [i64; 3]) -> Point {
        t_point(self.origin, self.unit(), k)
    }

    pub(crate) fn is_leaf(&self, (l, q): Key) -> bool {
        l == self.max_depth || !self.nodes.contains(&(l + 1, q))
    }

    pub(crate) fn leaf_keys(&self) -> impl Iterator<Item = Key> + '_ {
        let mut keys: Vec<_> = self
            .nodes
            .iter()
            .copied()
            .filter(|&k| self.is_leaf(k))
            .collect();
        keys.sort_unstable();
        keys.into_iter()
    }

    fn split(&mut self, (l, q): Key) -> Vec<Key> {
        let s = self.size(l + 1);
        let children: Vec<Key> = (0..8).map(|i| (l + 1, corner(q, s, i))).collect();
        self.nodes.extend(&children);
        children
    }

    /// Splits a leaf and invalidates only leaves whose continuation or weak-balance probes can
    /// observe the new nodes.
    fn split_and_enqueue(
        &mut self,
        (l, q): Key,
        work: &mut VecDeque<Key>,
        queued: &mut HashSet<Key>,
    ) {
        let mut enqueue = |k| {
            if queued.insert(k) {
                work.push_back(k);
            }
        };
        let children = self.split((l, q));
        for &k in &children {
            enqueue(k);
        }

        let (s, r) = (self.size(l), self.size(0));
        for a in 0..3 {
            for d in [-s, s] {
                let mut n = q;
                n[a] += d;
                if (0..r).contains(&n[a]) && self.nodes.contains(&(l, n)) {
                    enqueue((l, n));
                }
            }
        }

        if l == 0 {
            return;
        }
        let h = self.size(l);
        let coarse = self.size(l - 1);
        for &(_, p) in &children {
            for i in 0..64 {
                let off: [i64; 3] = std::array::from_fn(|a| (i >> (2 * a)) as i64 % 4 - 1);
                let candidate: [i64; 3] = std::array::from_fn(|a| p[a] - off[a] * h);
                if candidate.iter().all(|v| (0..r).contains(v)) {
                    let q = candidate.map(|v| v / coarse * coarse);
                    if self.nodes.contains(&(l - 1, q)) {
                        enqueue((l - 1, q));
                    }
                }
            }
        }
    }

    /// Deepest existing octant that contains octant `k`.
    fn deepest(&self, (mut l, mut q): Key) -> Key {
        while !self.nodes.contains(&(l, q)) {
            l -= 1;
            let s = self.size(l);
            q = q.map(|v| v / s * s);
        }
        (l, q)
    }

    /// Adds to `out` the leaves to split so that leaf `(l, q)` obeys the continuation and weak
    /// balance conditions. Graded surface mode skips continuation. Weak balance gives mixed-sign
    /// faces the required 2:1 size limit. The extra octant rule is skipped. Ceiling: it needs the
    /// cut points of stage 6; upgrade by feeding the violated lattice points back as `refine` requests.
    fn requests(
        &self,
        (l, q): Key,
        sign: &mut impl FnMut([i64; 3]) -> f64,
        graded_surface: bool,
        out: &mut Vec<Key>,
    ) {
        let (s, r) = (self.size(l), self.size(0));
        if !graded_surface {
            let fc = sign(q.map(|v| v + s / 2));
            let fv: [f64; 8] = std::array::from_fn(|i| sign(corner(q, s, i)));
            let mut need = vec![];
            for a in 0..3 {
                for t in 0..2 {
                    let face = (0..8).filter(|i| (i >> a) & 1 == t).map(|i| fv[i]);
                    let (lo, hi) =
                        face.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
                    if lo <= 0.0 && hi >= 0.0 && !need.contains(&(a, t)) {
                        need.push((a, t));
                    }
                }
            }
            for (i, v) in fv.iter().enumerate() {
                if v * fc <= 0.0 {
                    for face in (0..3).map(|a| (a, (i >> a) & 1)) {
                        if !need.contains(&face) {
                            need.push(face);
                        }
                    }
                }
            }
            for (a, t) in need {
                let mut n = q;
                n[a] += if t == 1 { s } else { -s };
                if !(0..r).contains(&n[a]) {
                    continue;
                }
                if !self.nodes.contains(&(l, n)) {
                    out.push(self.deepest((l, n)));
                } else if !self.is_leaf((l, n)) {
                    out.push((l, q));
                }
            }
        }
        if l + 2 > self.max_depth {
            return;
        }
        let h = s / 2;
        for i in 0..64 {
            let off: [i64; 3] = std::array::from_fn(|a| (i >> (2 * a)) as i64 % 4 - 1);
            let inner = off.iter().all(|&o| o == 0 || o == 1);
            let tip = off.iter().all(|&o| o == -1 || o == 2);
            let p: [i64; 3] = std::array::from_fn(|a| q[a] + off[a] * h);
            if !inner
                && !tip
                && p.iter().all(|v| (0..r).contains(v))
                && self.nodes.contains(&(l + 2, p))
            {
                out.push((l, q));
                return;
            }
        }
    }
}

fn t_unit(width: f64, max_depth: u32) -> f64 {
    width / (1i64 << (max_depth + 1)) as f64
}

fn t_point(origin: Point, unit: f64, k: [i64; 3]) -> Point {
    std::array::from_fn(|a| origin[a] + k[a] as f64 * unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_settled(t: &Octree, f: impl Fn(Point) -> f64, graded_surface: bool) {
        let mut cache = HashMap::new();
        let mut sign = |k: [i64; 3]| {
            *cache
                .entry(k)
                .or_insert_with(|| f(t_point(t.origin, t.unit(), k)))
        };
        let mut todo = vec![];
        for k in t.leaf_keys() {
            t.requests(k, &mut sign, graded_surface, &mut todo);
        }
        todo.sort_unstable();
        todo.dedup();
        todo.retain(|&k| k.0 < t.max_depth && t.nodes.contains(&k) && t.is_leaf(k));
        assert!(todo.is_empty(), "unsettled refinement requests: {todo:?}");
    }

    fn assert_mixed_faces_balanced(t: &Octree, f: impl Fn(Point) -> f64) {
        let mut cache = HashMap::new();
        let mut sign = |k: [i64; 3]| {
            *cache
                .entry(k)
                .or_insert_with(|| f(t_point(t.origin, t.unit(), k)))
        };
        let (fine, r) = (t.size(t.max_depth), t.size(0));
        for (l, q) in t.leaf_keys() {
            let s = t.size(l);
            let fc = sign(q.map(|v| v + s / 2));
            let fv: [f64; 8] = std::array::from_fn(|i| sign(corner(q, s, i)));
            let mut need = vec![];
            for a in 0..3 {
                for side in 0..2 {
                    let face = (0..8).filter(|i| (i >> a) & 1 == side).map(|i| fv[i]);
                    let (lo, hi) =
                        face.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
                    if lo <= 0.0 && hi >= 0.0 {
                        need.push((a, side));
                    }
                }
            }
            for (i, v) in fv.iter().enumerate() {
                if v * fc <= 0.0 {
                    for face in (0..3).map(|a| (a, (i >> a) & 1)) {
                        if !need.contains(&face) {
                            need.push(face);
                        }
                    }
                }
            }
            for (a, side) in need {
                let mut n = q;
                n[a] += if side == 1 { s } else { -s };
                if !(0..r).contains(&n[a]) {
                    continue;
                }
                let axes: Vec<_> = (0..3).filter(|&b| b != a).collect();
                for u in (0..s).step_by(fine as usize) {
                    for v in (0..s).step_by(fine as usize) {
                        let mut p = n;
                        p[a] += if side == 1 { 0 } else { s - 1 };
                        p[axes[0]] = q[axes[0]] + u + fine / 2;
                        p[axes[1]] = q[axes[1]] + v + fine / 2;
                        let (_, w) = t.leaf_containing(t.point(p)).unwrap();
                        let neighbor_l = (t.width / w).log2().round() as u32;
                        assert!(
                            l.abs_diff(neighbor_l) <= 1,
                            "mixed face at {q:?} has levels {l} and {neighbor_l}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn signed_sphere_reaches_fixed_point() {
        let f = |p: Point| {
            let d = [p[0] - 0.47, p[1] - 0.53, p[2] - 0.49];
            0.31 - d.iter().map(|v| v * v).sum::<f64>().sqrt()
        };
        let t = Octree::build(
            [0.0; 3],
            1.0,
            5,
            |p, w| f(p.map(|v| v + w / 2.0)).abs() < w,
            f,
        );
        assert!(t.leaf_keys().any(|(l, _)| l == t.max_depth));
        assert_settled(&t, f, false);
    }

    #[test]
    fn locally_refined_signed_surface_reaches_fixed_point() {
        let f = |p: Point| p[0] + 0.5 * p[1] + 0.25 * p[2] - 0.37;
        let t = Octree::build(
            [0.0; 3],
            1.0,
            4,
            |p, w| w > 0.125 && p.iter().all(|&v| v < 0.25),
            f,
        );
        assert!(t.leaf_keys().any(|(l, _)| l >= 3));
        assert_settled(&t, f, false);
    }

    #[test]
    fn graded_refinement_has_independent_depth_limits() {
        let t = Octree::build_graded(
            [0.0; 3],
            1.0,
            5,
            2,
            |_, w| w > 0.25,
            |p, w| w > 1.0 / 32.0 && p == [0.0; 3],
            |_| 1.0,
        );
        assert!(t.leaf_keys().any(|(l, _)| l == 5));
        assert_eq!(t.leaf_containing([0.875; 3]), Some(([0.75; 3], 0.25)));
    }

    #[test]
    fn graded_surface_balances_mixed_faces_without_continuation() {
        let f = |p: Point| p[0] + 0.5 * p[1] + 0.25 * p[2] - 0.17;
        let unrefined = Octree::build_graded([0.0; 3], 1.0, 4, 0, |_, _| false, |_, _| false, f);
        assert_eq!(unrefined.leaves().count(), 1);

        let t = Octree::build_graded(
            [0.0; 3],
            1.0,
            4,
            0,
            |_, _| false,
            |p, w| w > 1.0 / 16.0 && p.iter().all(|&v| v < 0.25),
            f,
        );
        assert_settled(&t, f, true);
        assert_mixed_faces_balanced(&t, f);
    }

    #[test]
    fn leaf_containing() {
        let t = Octree::build(
            [1.0, 0.0, 0.0],
            2.0,
            3,
            |p, w| w > 0.5 && p == [1.0, 0.0, 0.0],
            |_| 1.0,
        );
        assert_eq!(
            t.leaf_containing([1.1, 0.1, 0.1]),
            Some(([1.0, 0.0, 0.0], 0.5))
        );
        assert_eq!(
            t.leaf_containing([3.0, 2.0, 2.0]),
            Some(([2.0, 1.0, 1.0], 1.0))
        );
        assert_eq!(t.leaf_containing([0.9, 0.0, 0.0]), None);
        assert_eq!(t.leaves().count(), 15);
    }
}
