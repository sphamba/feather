use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use super::features::{FeatureNode, FeatureSegment};
use super::lattice::Lattice;
use super::{Lock, Point};
use crate::geometry::{dot, sub};

pub struct Warp {
    /// (lattice index, new position, lock), for `stuff`.
    pub locked: Vec<(u32, Point, Lock)>,
    pub conflicts: Vec<Point>,
    /// For each segment that has a path: (lattice index, position) from the first to the last node.
    pub paths: Vec<Vec<(u32, Point)>>,
}

fn dist(a: Point, b: Point) -> f64 {
    dot(sub(a, b), sub(a, b)).sqrt()
}

/// Nearest point on a polyline: (distance, point).
pub(crate) fn closest_on_polyline(p: Point, poly: &[Point]) -> (f64, Point) {
    let mut best = (dist(p, poly[0]), poly[0]);
    for w in poly.windows(2) {
        let d = sub(w[1], w[0]);
        let l2 = dot(d, d);
        let t = if l2 > 0.0 {
            (dot(sub(p, w[0]), d) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = [0, 1, 2].map(|k| w[0][k] + t * d[k]);
        let e = dist(p, q);
        if e < best.0 {
            best = (e, q);
        }
    }
    best
}

fn nearest(lattice: &Lattice, grid: &HashMap<[i64; 3], Vec<u32>>, cell: f64, p: Point) -> u32 {
    let key = p.map(|x| (x / cell).floor() as i64);
    let mut best = (f64::INFINITY, u32::MAX);
    for r in 0i64.. {
        let n = 2 * r + 1;
        for d in 0..n.pow(3) {
            let o = [d % n, d / n % n, d / (n * n)].map(|x| x - r);
            if o.iter().all(|x| x.abs() < r) {
                continue;
            }
            for &i in grid
                .get(&[0, 1, 2].map(|k| key[k] + o[k]))
                .into_iter()
                .flatten()
            {
                let e = dist(p, lattice.points[i as usize]);
                if (e, i) < best {
                    best = (e, i);
                }
            }
        }
        if best.0 <= r as f64 * cell {
            break;
        }
    }
    best.1
}

/// Stage 5 (docs/mesh_octree.md section 8). Collects all conflicts of the pass.
pub fn warp(
    lattice: &Lattice,
    nodes: &[FeatureNode],
    segments: &[FeatureSegment],
    beta: f64,
    lambda: f64,
) -> Warp {
    let mut out = Warp {
        locked: vec![],
        conflicts: vec![],
        paths: vec![],
    };
    if lattice.points.is_empty() {
        return out;
    }
    let cell = lattice.width.iter().copied().fold(f64::INFINITY, f64::min);
    let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    for (i, p) in lattice.points.iter().enumerate() {
        grid.entry(p.map(|x| (x / cell).floor() as i64))
            .or_default()
            .push(i as u32);
    }
    let w = |i: u32| lattice.width[i as usize];
    let mut used = vec![false; lattice.points.len()];
    let mut owner: HashMap<u32, usize> = HashMap::new();
    let mut target = vec![None; nodes.len()];
    for (n, node) in nodes.iter().enumerate() {
        let q = nearest(lattice, &grid, cell, node.position);
        if let Some(&m) = owner.get(&q) {
            out.conflicts.push(node.position);
            out.conflicts.push(nodes[m].position);
            target[m] = None;
        } else if dist(node.position, lattice.points[q as usize]) > beta * w(q) {
            out.conflicts.push(node.position);
            owner.insert(q, n);
        } else {
            owner.insert(q, n);
            target[n] = Some(q);
        }
    }
    for (n, t) in target.iter().enumerate() {
        if let &Some(q) = t {
            used[q as usize] = true;
            out.locked.push((q, nodes[n].position, nodes[n].lock));
        }
    }
    for &q in owner.keys() {
        used[q as usize] = true;
    }

    let neighbors = lattice.neighbors();
    let mut cost = vec![f64::INFINITY; lattice.points.len()];
    let mut prev = vec![u32::MAX; lattice.points.len()];
    let mut touched = vec![];
    for s in segments {
        let [a, b] = s.nodes.map(|n| target[n as usize]);
        let (Some(a), Some(b)) = (a, b) else { continue };
        let length: f64 = s.polyline.windows(2).map(|p| dist(p[0], p[1])).sum();
        let radius = 2.0 * length + 2.0 * w(a).max(w(b));
        for &i in &touched {
            cost[i as usize] = f64::INFINITY;
            prev[i as usize] = u32::MAX;
        }
        touched.clear();
        cost[a as usize] = 0.0;
        touched.push(a);
        let mut heap = BinaryHeap::from([Reverse((0f64.to_bits(), a))]);
        while let Some(Reverse((bits, i))) = heap.pop() {
            if i == b {
                break;
            }
            if bits != cost[i as usize].to_bits() {
                continue;
            }
            for &j in &neighbors[i as usize] {
                let pj = lattice.points[j as usize];
                if used[j as usize] && j != b || closest_on_polyline(pj, &s.polyline).0 > radius {
                    continue;
                }
                let pi = lattice.points[i as usize];
                let mid = [0, 1, 2].map(|k| (pi[k] + pj[k]) / 2.0);
                let c = cost[i as usize]
                    + dist(pi, pj)
                    + lambda * closest_on_polyline(mid, &s.polyline).0;
                if c < cost[j as usize] {
                    if cost[j as usize] == f64::INFINITY {
                        touched.push(j);
                    }
                    cost[j as usize] = c;
                    prev[j as usize] = i;
                    heap.push(Reverse((c.to_bits(), j)));
                }
            }
        }
        if prev[b as usize] == u32::MAX {
            let mut left = length / 2.0;
            let mut midpoint = s.polyline[s.polyline.len() / 2];
            for w in s.polyline.windows(2) {
                let l = dist(w[0], w[1]);
                if left <= l {
                    let t = if l > 0.0 { left / l } else { 0.0 };
                    midpoint = [0, 1, 2].map(|k| w[0][k] + t * (w[1][k] - w[0][k]));
                    break;
                }
                left -= l;
            }
            out.conflicts.push(midpoint);
            continue;
        }
        let mut path = vec![(b, nodes[s.nodes[1] as usize].position)];
        let mut i = prev[b as usize];
        while i != a {
            used[i as usize] = true;
            let p = lattice.points[i as usize];
            let (d, q) = closest_on_polyline(p, &s.polyline);
            if d > beta * w(i) {
                out.conflicts.push(p);
            } else {
                out.locked.push((i, q, Lock::Edge(s.edge)));
            }
            path.push((i, q));
            i = prev[i as usize];
        }
        path.push((a, nodes[s.nodes[0] as usize].position));
        path.reverse();
        out.paths.push(path);
    }
    out
}
