use std::collections::HashMap;
use std::fmt;

use crate::geometry::{Geometry, Vertex, dot, sub};
use crate::mesh::{Lock, Point, plural};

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

#[derive(Clone, Debug, PartialEq)]
pub enum FeatureError {
    OpenEdge(u32),
    NonManifoldEdge(u32),
    UnrecoveredInner {
        missing_edges: usize,
        missing_faces: usize,
    },
    LayerRecovery {
        cause: String,
        position: Point,
    },
    NoElements {
        boundary_recovered: bool,
        missing_edges: usize,
        missing_faces: usize,
    },
    NarrowGap {
        gap: f64,
        min: f64,
        position: Point,
    },
    CloseFeatures {
        position: Point,
    },
    BoundaryChanged,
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
                "Frozen inner boundary recovery left {} and {} missing. The frozen boundary cannot be split. Check its connectivity and self-intersections",
                plural(*missing_edges, "edge"),
                plural(*missing_faces, "face"),
            ),
            FeatureError::LayerRecovery { cause, position } => write!(
                f,
                "The core boundary near ({:.6}, {:.6}, {:.6}) cannot be recovered: {cause}. Change the mesh size, the wall count or the simplification",
                position[0], position[1], position[2]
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
                "Boundary recovery left {} and {} missing, so interior classification produced no elements. Repair self-intersections or retry with a smaller simplification size",
                plural(*missing_edges, "surface edge"),
                plural(*missing_faces, "surface face"),
            ),
            FeatureError::NarrowGap { gap, min, position } => write!(
                f,
                "The part has a gap of {gap:.4} near ({:.3}, {:.3}, {:.3}). This gap is narrower than the smallest element size ({min:.4}). Close the gap or make it wider in the CAD model, then import the part again",
                position[0], position[1], position[2]
            ),
            FeatureError::CloseFeatures { position } => write!(
                f,
                "The feature edges near ({:.3}, {:.3}, {:.3}) are too close together for the size of the part. Repair the STL file or make the part smaller",
                position[0], position[1], position[2]
            ),
            FeatureError::BoundaryChanged => f.write_str(
                "The quality improvement of the mesh changed the part boundary",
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

/// Corner nodes first (in the order of the vertices that are not removed), then edge nodes placed at equal steps of
/// m(s) = ∫ds/h + τ(s)/θ_max along each edge.
pub fn delaunay_feature_nodes(
    geometry: &Geometry,
    h: impl Fn(Point) -> f64,
    theta_max: f64,
    zone_curve: &[(Point, f64)],
) -> (Vec<FeatureNode>, Vec<FeatureSegment>) {
    feature_nodes_impl(geometry, h, |_, turn, _| turn / theta_max, 2, zone_curve)
}

/// Same as `delaunay_feature_nodes` with a chord sag of at most `sag` when it gives fewer nodes than
/// the turn limit. A turn τ over a length ℓ has radius ℓ/τ and adds ℓ/sqrt(8·sag·ℓ/τ) to m(s), so an
/// arc of radius R and turn φ gets φ·sqrt(R/(8·sag)) segments, below one when its full sag is below `sag`.
/// A turn with a radius below `wall` keeps the turn limit, so the wall around a round tighter than its
/// thickness turns in steps of at most `theta_max`. The edges where `turn_edge` is true keep the turn limit.
pub fn sag_feature_nodes(
    geometry: &Geometry,
    h: impl Fn(Point) -> f64,
    theta_max: f64,
    sag: f64,
    wall: f64,
    turn_edge: impl Fn(u32) -> bool,
    zone_curve: &[(Point, f64)],
) -> (Vec<FeatureNode>, Vec<FeatureSegment>) {
    feature_nodes_impl(
        geometry,
        h,
        |edge, turn, length| {
            let turns = turn / theta_max;
            if turn_edge(edge) || length < turn * wall {
                turns
            } else {
                (turn * length / (8.0 * sag)).sqrt().min(turns)
            }
        },
        2,
        zone_curve,
    )
}

fn feature_nodes_impl(
    geometry: &Geometry,
    h: impl Fn(Point) -> f64,
    bend: impl Fn(u32, f64, f64) -> f64,
    min_open_segments: usize,
    zone_curve: &[(Point, f64)],
) -> (Vec<FeatureNode>, Vec<FeatureSegment>) {
    let pos = |i: u32| geometry.mesh.vertices[i as usize];
    let mut corner: HashMap<u32, u32> = HashMap::new();
    let mut nodes: Vec<FeatureNode> = Vec::new();
    for (i, v) in geometry.vertices.iter().enumerate() {
        if v.point != Vertex::REMOVED {
            corner.insert(v.point, nodes.len() as u32);
            nodes.push(FeatureNode {
                position: pos(v.point),
                lock: Lock::Corner(i as u32),
            });
        }
    }
    let mut segments = Vec::new();
    for (e, edge) in geometry.edges.iter().enumerate() {
        let e = e as u32;
        if edge.points.is_empty() {
            continue;
        }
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
                (0..m)
                    .max_by(|&a, &b| t[a].total_cmp(&t[b]))
                    .expect("an edge has points")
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
        // Bisect the segments near a zone curve where they are longer than the size, so that m(s)
        // follows the size graded from the curve and not only the size at the segment middle.
        let (mut fine, mut fine_tau, mut original) = (vec![pts[0]], vec![tau[0]], vec![true]);
        for i in 1..pts.len() {
            let mut pieces = vec![(pts[i - 1], pts[i])];
            while let Some((a, b)) = pieces.pop() {
                let (middle, length) = (lerp(a, b, 0.5), dist(a, b));
                if length > h(middle) && zone_curve.iter().any(|&(q, _)| dist(q, middle) < length) {
                    pieces.extend([(middle, b), (a, middle)]);
                } else {
                    let end = pieces.is_empty();
                    fine.push(b);
                    fine_tau.push(if end { tau[i] } else { 0.0 });
                    original.push(end);
                }
            }
        }
        let (pts, tau) = (fine, fine_tau);
        let k = pts.len();
        let (mut before, mut after) = (vec![0.0; k], vec![0.0; k]);
        for i in 0..k {
            if i > 0 {
                before[i] =
                    after[i - 1] + dist(pts[i - 1], pts[i]) / h(lerp(pts[i - 1], pts[i], 0.5));
            }
            let length = if tau[i] > 0.0 {
                let previous = if i > 0 { i - 1 } else { k - 2 };
                (dist(pts[previous], pts[i]) + dist(pts[i], pts[i + 1])) / 2.0
            } else {
                0.0
            };
            after[i] = before[i] + bend(e, tau[i], length);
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
            if loc != (k - 1, 0.0)
                && loc != *locs.last().expect("the locations start at the first point")
            {
                locs.push(loc);
                nodes.push(FeatureNode {
                    position: at(loc),
                    lock: Lock::Edge(e),
                });
                ids_on_edge.push(nodes.len() as u32 - 1);
            }
        }
        locs.push((k - 1, 0.0));
        ids_on_edge.push(if closed {
            start
        } else {
            corner[ids.last().expect("an edge has points")]
        });

        for w in 0..locs.len() - 1 {
            let ((ka, ta), (kb, tb)) = (locs[w], locs[w + 1]);
            let mut polyline = vec![at((ka, ta))];
            polyline.extend((ka + 1..=kb).filter(|&i| original[i]).map(|i| pts[i]));
            if tb > 0.0 || !original[kb] {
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
