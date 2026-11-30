use std::collections::HashMap;
use std::fmt;

use super::{Lock, Point};
use crate::geometry::{Geometry, dot, sub};

pub struct FeatureNode {
    pub position: Point,
    pub lock: Lock,
}

/// Consecutive feature nodes on one edge. `polyline` is the piece of the edge polyline between them, end points included.
pub struct FeatureSegment {
    pub edge: u32,
    pub nodes: [u32; 2],
    pub polyline: Vec<Point>,
}

#[derive(Debug, PartialEq)]
pub enum FeatureError {
    OpenEdge(u32),
    NonManifoldEdge(u32),
    UnrecoveredInner {
        missing_edges: usize,
        missing_faces: usize,
    },
    NoElements {
        boundary_recovered: bool,
        missing_edges: usize,
        missing_faces: usize,
    },
}

impl fmt::Display for FeatureError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            FeatureError::OpenEdge(e) => write!(
                f,
                "edge {e} has only one face, the part is not closed. Repair the STL file"
            ),
            FeatureError::NonManifoldEdge(e) => write!(
                f,
                "edge {e} has three or more faces, the part is not manifold. Repair the STL file"
            ),
            FeatureError::UnrecoveredInner {
                missing_edges,
                missing_faces,
            } => write!(
                f,
                "Frozen inner boundary recovery left {missing_edges} edges and {missing_faces} faces missing. The frozen boundary cannot be split. Check its connectivity and self-intersections",
            ),
            FeatureError::NoElements {
                boundary_recovered: true,
                ..
            } => f.write_str(
                "Boundary recovery completed, but interior classification produced no elements. Check the STL orientation and self-intersections, then retry with a smaller simplification size",
            ),
            FeatureError::NoElements {
                boundary_recovered: false,
                missing_edges,
                missing_faces,
            } => write!(
                f,
                "Boundary recovery left {missing_edges} surface edges and {missing_faces} surface faces missing, so interior classification produced no elements. The alternate mesher also returned no elements. Repair self-intersections or retry with a smaller simplification size",
            ),
        }
    }
}

impl std::error::Error for FeatureError {}

pub fn check(geometry: &Geometry) -> Result<(), FeatureError> {
    for (i, e) in geometry.edges.iter().enumerate() {
        match e.faces.len() {
            1 => return Err(FeatureError::OpenEdge(i as u32)),
            n if n >= 3 => return Err(FeatureError::NonManifoldEdge(i as u32)),
            _ => {}
        }
    }
    Ok(())
}

fn dist(a: Point, b: Point) -> f64 {
    dot(sub(a, b), sub(a, b)).sqrt()
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

fn turn(a: Point, b: Point, c: Point) -> f64 {
    let (u, v) = (sub(b, a), sub(c, b));
    let d = (dot(u, u) * dot(v, v)).sqrt();
    if d > 0.0 {
        (dot(u, v) / d).clamp(-1.0, 1.0).acos()
    } else {
        0.0
    }
}

/// Corner nodes first (index = corner id), then edge nodes placed at equal steps of
/// m(s) = ∫ds/h + τ(s)/θ_max along each edge.
pub fn feature_nodes(
    geometry: &Geometry,
    h: impl Fn(Point) -> f64,
    theta_max: f64,
) -> (Vec<FeatureNode>, Vec<FeatureSegment>) {
    feature_nodes_impl(geometry, h, theta_max, 1)
}

pub fn delaunay_feature_nodes(
    geometry: &Geometry,
    h: impl Fn(Point) -> f64,
    theta_max: f64,
) -> (Vec<FeatureNode>, Vec<FeatureSegment>) {
    feature_nodes_impl(geometry, h, theta_max, 2)
}

fn feature_nodes_impl(
    geometry: &Geometry,
    h: impl Fn(Point) -> f64,
    theta_max: f64,
    min_open_segments: usize,
) -> (Vec<FeatureNode>, Vec<FeatureSegment>) {
    let pos = |i: u32| geometry.mesh.vertices[i as usize];
    let corner: HashMap<u32, u32> = geometry
        .vertices
        .iter()
        .enumerate()
        .map(|(i, v)| (v.point, i as u32))
        .collect();
    let mut nodes: Vec<FeatureNode> = geometry
        .vertices
        .iter()
        .enumerate()
        .map(|(i, v)| FeatureNode {
            position: pos(v.point),
            lock: Lock::Corner(i as u32),
        })
        .collect();
    let mut segments = Vec::new();
    for (e, edge) in geometry.edges.iter().enumerate() {
        let e = e as u32;
        let mut ids = edge.points.clone();
        let closed = ids.len() > 2 && ids[0] == ids[ids.len() - 1];
        let (pts, tau): (Vec<Point>, Vec<f64>) = if closed {
            ids.pop();
            let m = ids.len();
            let p: Vec<Point> = ids.iter().map(|&i| pos(i)).collect();
            let t: Vec<f64> = (0..m)
                .map(|i| turn(p[(i + m - 1) % m], p[i], p[(i + 1) % m]))
                .collect();
            let s = if corner.contains_key(&ids[0]) {
                0
            } else {
                (0..m).max_by(|&a, &b| t[a].total_cmp(&t[b])).unwrap()
            };
            ids.rotate_left(s);
            ids.push(ids[0]);
            (0..=m)
                .map(|i| (p[(i + s) % m], if i < m { t[(i + s) % m] } else { 0.0 }))
                .unzip()
        } else {
            let p: Vec<Point> = ids.iter().map(|&i| pos(i)).collect();
            let t = (0..p.len())
                .map(|i| {
                    if i == 0 || i + 1 == p.len() {
                        0.0
                    } else {
                        turn(p[i - 1], p[i], p[i + 1])
                    }
                })
                .collect();
            (p, t)
        };
        let k = pts.len();
        let (mut before, mut after) = (vec![0.0; k], vec![0.0; k]);
        for i in 0..k {
            if i > 0 {
                before[i] =
                    after[i - 1] + dist(pts[i - 1], pts[i]) / h(lerp(pts[i - 1], pts[i], 0.5));
            }
            after[i] = before[i] + tau[i] / theta_max;
        }
        let total = after[k - 1];
        let n = (if closed { 3 } else { min_open_segments }).max((total - 1e-9).ceil() as usize);
        let at = |(i, t): (usize, f64)| {
            if t > 0.0 {
                lerp(pts[i], pts[i + 1], t)
            } else {
                pts[i]
            }
        };

        let start = corner.get(&ids[0]).copied().unwrap_or_else(|| {
            nodes.push(FeatureNode {
                position: pts[0],
                lock: Lock::Edge(e),
            });
            nodes.len() as u32 - 1
        });
        let mut locs = vec![(0, 0.0)];
        let mut ids_on_edge = vec![start];
        let mut i = 0;
        for j in 1..n {
            let target = total * j as f64 / n as f64;
            while i + 1 < k && before[i + 1] <= target {
                i += 1;
            }
            let loc = if target <= after[i] || i + 1 == k {
                (i, 0.0)
            } else {
                (i, (target - after[i]) / (before[i + 1] - after[i]))
            };
            if loc != (k - 1, 0.0) && loc != *locs.last().unwrap() {
                locs.push(loc);
                nodes.push(FeatureNode {
                    position: at(loc),
                    lock: Lock::Edge(e),
                });
                ids_on_edge.push(nodes.len() as u32 - 1);
            }
        }
        locs.push((k - 1, 0.0));
        ids_on_edge.push(if closed { start } else { corner[&ids[k - 1]] });

        for w in 0..locs.len() - 1 {
            let ((ka, ta), (kb, tb)) = (locs[w], locs[w + 1]);
            let mut polyline = vec![at((ka, ta))];
            polyline.extend((ka + 1..=kb).map(|i| pts[i]));
            if tb > 0.0 {
                polyline.push(at((kb, tb)));
            }
            segments.push(FeatureSegment {
                edge: e,
                nodes: [ids_on_edge[w], ids_on_edge[w + 1]],
                polyline,
            });
        }
    }
    (nodes, segments)
}

/// For each node, distance to the nearest other node (INFINITY if only one).
pub fn separation(nodes: &[FeatureNode]) -> Vec<f64> {
    let n = nodes.len();
    if n < 2 {
        return vec![f64::INFINITY; n];
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in nodes {
        for k in 0..3 {
            lo[k] = lo[k].min(p.position[k]);
            hi[k] = hi[k].max(p.position[k]);
        }
    }
    let ext = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
    let c = if ext > 0.0 {
        ext / (n as f64).cbrt()
    } else {
        1.0
    };
    let key = |p: Point| [0, 1, 2].map(|k| ((p[k] - lo[k]) / c).floor() as i64);
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (i, p) in nodes.iter().enumerate() {
        grid.entry(key(p.position)).or_default().push(i);
    }
    let r_max = (ext / c).ceil() as i64 + 1;
    nodes
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let ka = key(a.position);
            let mut best = f64::INFINITY;
            for r in 0..=r_max {
                for d in 0..(2 * r + 1).pow(3) {
                    let o = [
                        d % (2 * r + 1),
                        d / (2 * r + 1) % (2 * r + 1),
                        d / (2 * r + 1).pow(2),
                    ]
                    .map(|x| x - r);
                    if o.iter().all(|x| x.abs() < r) {
                        continue;
                    }
                    for &j in grid
                        .get(&[0, 1, 2].map(|k| ka[k] + o[k]))
                        .into_iter()
                        .flatten()
                    {
                        if j != i {
                            best = best.min(dist(a.position, nodes[j].position));
                        }
                    }
                }
                if best <= r as f64 * c {
                    break;
                }
            }
            best
        })
        .collect()
}
