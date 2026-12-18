use std::f64::consts::PI;

use super::{cross, dot, sub, unit};
use crate::io::stl::Mesh;

type Point = [f64; 3];

const LEAF_SIZE: usize = 4;
/// Barill et al. 2018 accuracy parameter.
const BETA: f64 = 2.0;
const BARY_EPS: f64 = 1e-12;
/// Largest |cos| between a face normal and the vertex normal for which `local_thickness` also casts
/// the ray along the face normal.
const GRAZE: f64 = 0.2;
/// Smallest |cos| between a thickness ray and the normal of a triangle that it hits. A ray that
/// glances along a face does not measure a wall.
const RAY_GRAZE: f64 = 1e-3;

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: Point, s: f64) -> Point {
    a.map(|c| c * s)
}

fn norm2(a: Point) -> f64 {
    dot(a, a)
}

struct Node {
    lo: Point,
    hi: Point,
    /// Far-field winding number data: area-weighted centroid, sum of area vectors `n`,
    /// first moment `sum n (x - center)^T` and enclosing radius.
    center: Point,
    area: Point,
    moment: [Point; 3],
    radius: f64,
    start: u32,
    end: u32,
    /// Index of the first child, the second is `left + 1`. 0 for a leaf.
    left: u32,
}

pub struct Bvh {
    nodes: Vec<Node>,
    tris: Vec<u32>,
    diag: f64,
}

fn corners(mesh: &Mesh, t: u32) -> [Point; 3] {
    mesh.triangles[t as usize].map(|v| mesh.vertices[v as usize])
}

/// Bounds, area vector, area and centroid of a triangle.
type Facet = (Point, Point, Point, f64, Point);

fn facet(mesh: &Mesh, t: u32) -> Facet {
    let [a, b, c] = corners(mesh, t);
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in [a, b, c] {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let n = scale(cross(sub(b, a), sub(c, a)), 0.5);
    (
        lo,
        hi,
        n,
        norm2(n).sqrt(),
        scale(add(add(a, b), c), 1.0 / 3.0),
    )
}

fn make_node(mesh: &Mesh, facets: &[Facet], tris: &[u32], start: usize, end: usize) -> Node {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let (mut area, mut weighted, mut total, mut mean) = ([0.0; 3], [0.0; 3], 0.0, [0.0; 3]);
    for &t in &tris[start..end] {
        let (facet_lo, facet_hi, n, s, g) = facets[t as usize];
        for k in 0..3 {
            lo[k] = lo[k].min(facet_lo[k]);
            hi[k] = hi[k].max(facet_hi[k]);
        }
        area = add(area, n);
        weighted = add(weighted, scale(g, s));
        total += s;
        mean = add(mean, g);
    }
    let center = if total > 0.0 {
        scale(weighted, 1.0 / total)
    } else {
        scale(mean, 1.0 / (end - start).max(1) as f64)
    };
    let mut moment = [[0.0; 3]; 3];
    for &t in &tris[start..end] {
        let (_, _, n, _, g) = facets[t as usize];
        let g = sub(g, center);
        for i in 0..3 {
            moment[i] = add(moment[i], scale(g, n[i]));
        }
    }
    let radius = tris[start..end]
        .iter()
        .flat_map(|&t| corners(mesh, t))
        .map(|p| norm2(sub(p, center)))
        .fold(0.0, f64::max)
        .sqrt();
    Node {
        lo,
        hi,
        center,
        area,
        moment,
        radius,
        start: start as u32,
        end: end as u32,
        left: 0,
    }
}

/// Ericson, Real-Time Collision Detection, 5.1.5.
pub(crate) fn closest_on_triangle(p: Point, a: Point, b: Point, c: Point) -> Point {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, scale(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, scale(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return add(b, scale(sub(c, b), w));
    }
    let denom = 1.0 / (va + vb + vc);
    add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))
}

/// Möller-Trumbore. Returns the line parameter `t` (in units of `d`), edges inclusive.
pub(crate) fn intersect(o: Point, d: Point, [a, b, c]: [Point; 3]) -> Option<f64> {
    let (e1, e2) = (sub(b, a), sub(c, a));
    let pv = cross(d, e2);
    let det = dot(e1, pv);
    if det == 0.0 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, a);
    let u = dot(s, pv) * inv;
    if !(-BARY_EPS..=1.0 + BARY_EPS).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < -BARY_EPS || u + v > 1.0 + BARY_EPS {
        return None;
    }
    Some(dot(e2, q) * inv)
}

/// Van Oosterom-Strackee signed solid angle, positive when `q` is behind the triangle.
pub(crate) fn solid_angle(q: Point, [a, b, c]: [Point; 3]) -> f64 {
    let (a, b, c) = (sub(a, q), sub(b, q), sub(c, q));
    let (la, lb, lc) = (norm2(a).sqrt(), norm2(b).sqrt(), norm2(c).sqrt());
    let det = dot(a, cross(b, c));
    let den = la * lb * lc + dot(a, b) * lc + dot(a, c) * lb + dot(b, c) * la;
    2.0 * det.atan2(den)
}

fn box_dist2(n: &Node, p: Point) -> f64 {
    (0..3)
        .map(|k| (n.lo[k] - p[k]).max(p[k] - n.hi[k]).max(0.0).powi(2))
        .sum()
}

/// Entry parameter of the line `o + t d` into the box within `[t0, t1]`, or `None`.
fn box_entry(n: &Node, o: Point, d: Point, mut t0: f64, mut t1: f64) -> Option<f64> {
    for k in 0..3 {
        if d[k] == 0.0 {
            if o[k] < n.lo[k] || o[k] > n.hi[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((n.lo[k] - o[k]) / d[k], (n.hi[k] - o[k]) / d[k]);
        let pad = 1e-12 * (b - a).abs().max(1.0);
        t0 = t0.max(a.min(b) - pad);
        t1 = t1.min(a.max(b) + pad);
    }
    (t0 <= t1).then_some(t0)
}

impl Bvh {
    pub fn new(mesh: &Mesh) -> Self {
        let mut tris: Vec<u32> = (0..mesh.triangles.len() as u32).collect();
        let facets: Vec<Facet> = tris.iter().map(|&t| facet(mesh, t)).collect();
        let centroid = |t: u32| facets[t as usize].4;
        let mut nodes = vec![make_node(mesh, &facets, &tris, 0, tris.len())];
        let mut stack = vec![0];
        while let Some(i) = stack.pop() {
            let (s, e) = (nodes[i].start as usize, nodes[i].end as usize);
            if e - s <= LEAF_SIZE {
                continue;
            }
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for &t in &tris[s..e] {
                let g = centroid(t);
                for k in 0..3 {
                    lo[k] = lo[k].min(g[k]);
                    hi[k] = hi[k].max(g[k]);
                }
            }
            let axis = (0..3)
                .max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b])))
                .expect("the range of 3 axes is not empty");
            let mid = (s + e) / 2;
            tris[s..e].select_nth_unstable_by(mid - s, |&a, &b| {
                centroid(a)[axis].total_cmp(&centroid(b)[axis])
            });
            nodes[i].left = nodes.len() as u32;
            stack.extend([nodes.len(), nodes.len() + 1]);
            nodes.push(make_node(mesh, &facets, &tris, s, mid));
            nodes.push(make_node(mesh, &facets, &tris, mid, e));
        }
        let diag = norm2(sub(nodes[0].hi, nodes[0].lo)).sqrt();
        Bvh {
            nodes,
            tris,
            diag: if diag.is_finite() { diag } else { 0.0 },
        }
    }

    /// Depth-first traversal. `f` gets each visited node and, for a leaf, its triangles.
    /// It returns `true` to visit the children of an inner node.
    fn traverse(&self, mut f: impl FnMut(&Node, &[u32]) -> bool) {
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i as usize];
            let leaf = n.left == 0;
            let tris = if leaf {
                &self.tris[n.start as usize..n.end as usize]
            } else {
                &[]
            };
            if f(n, tris) && !leaf {
                stack.extend([n.left, n.left + 1]);
            }
        }
    }

    /// Nearest surface point: (distance, closest point, triangle index).
    pub fn closest(&self, mesh: &Mesh, p: Point) -> (f64, Point, u32) {
        self.closest_below(mesh, p, f64::INFINITY)
    }

    /// Same as `closest` for the triangles nearer than `sqrt(bound2)`. The triangle is
    /// `u32::MAX` when there is no such triangle.
    pub(crate) fn closest_below(&self, mesh: &Mesh, p: Point, bound2: f64) -> (f64, Point, u32) {
        let mut best = (bound2, p, u32::MAX);
        // The median split keeps the depth below 32, so the stack holds at most 33 nodes.
        let mut stack = [(0_u32, 0.0); 64];
        let mut len = 1;
        while len > 0 {
            len -= 1;
            let (i, d2) = stack[len];
            let n = &self.nodes[i as usize];
            if d2 > best.0 {
                continue;
            }
            if n.left == 0 {
                for &t in &self.tris[n.start as usize..n.end as usize] {
                    let [a, b, c] = corners(mesh, t);
                    let q = closest_on_triangle(p, a, b, c);
                    let d2 = norm2(sub(q, p));
                    if d2 < best.0 {
                        best = (d2, q, t);
                    }
                }
                continue;
            }
            let near = [n.left, n.left + 1].map(|i| (i, box_dist2(&self.nodes[i as usize], p)));
            let order = if near[0].1 < near[1].1 {
                [near[1], near[0]]
            } else {
                near
            };
            for child in order {
                if child.1 <= best.0 {
                    stack[len] = child;
                    len += 1;
                }
            }
        }
        (best.0.sqrt(), best.1, best.2)
    }

    fn candidates_nearby(&self, mesh: &Mesh, triangle: u32, padding: f64) -> Vec<u32> {
        let points = corners(mesh, triangle);
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for point in points {
            for axis in 0..3 {
                lo[axis] = lo[axis].min(point[axis]);
                hi[axis] = hi[axis].max(point[axis]);
            }
        }
        let pad = padding + 1e-12 * self.diag.max(1.0);
        let mut result = Vec::new();
        self.traverse(|node, triangles| {
            if (0..3).any(|axis| node.hi[axis] < lo[axis] - pad || node.lo[axis] > hi[axis] + pad) {
                return false;
            }
            result.extend_from_slice(triangles);
            true
        });
        result
    }

    pub(crate) fn nearby_candidates(&self, mesh: &Mesh, triangle: u32, padding: f64) -> Vec<u32> {
        self.candidates_nearby(mesh, triangle, padding)
    }

    /// All intersections of the segment `a -> b`: (t in [0, 1], triangle), sorted by t,
    /// with the duplicates at shared edges and vertices merged.
    pub fn segment_hits(&self, mesh: &Mesh, a: Point, b: Point) -> Vec<(f64, u32)> {
        let d = sub(b, a);
        let mut hits = Vec::new();
        self.traverse(|n, tris| {
            if box_entry(n, a, d, 0.0, 1.0).is_none() {
                return false;
            }
            for &t in tris {
                if let Some(s) = intersect(a, d, corners(mesh, t))
                    && (0.0..=1.0).contains(&s)
                {
                    hits.push((s, t));
                }
            }
            true
        });
        hits.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        hits.dedup_by(|x, y| (x.0 - y.0).abs() < 1e-12);
        hits
    }

    /// First hit of the ray `o + t d` with `t > eps`: (t, triangle).
    pub fn ray(&self, mesh: &Mesh, o: Point, d: Point) -> Option<(f64, u32)> {
        self.ray_where(mesh, o, d, f64::INFINITY, |_| true)
    }

    /// Same as `ray` for the hits nearer than `far`.
    pub(crate) fn ray_below(
        &self,
        mesh: &Mesh,
        o: Point,
        d: Point,
        far: f64,
    ) -> Option<(f64, u32)> {
        self.ray_where(mesh, o, d, far, |_| true)
    }

    /// Same as `ray` for the triangles that `accept` returns `true` for.
    fn ray_where(
        &self,
        mesh: &Mesh,
        o: Point,
        d: Point,
        far: f64,
        accept: impl Fn(u32) -> bool,
    ) -> Option<(f64, u32)> {
        let eps = 1e-9 * self.diag / norm2(d).sqrt();
        let mut best: Option<(f64, u32)> = None;
        self.traverse(|n, tris| {
            let far = best.map_or(far, |b| b.0);
            if box_entry(n, o, d, eps, far).is_none() {
                return false;
            }
            for &t in tris {
                if let Some(s) = intersect(o, d, corners(mesh, t))
                    && s > eps
                    && s < best.map_or(far, |b| b.0)
                    && accept(t)
                {
                    best = Some((s, t));
                }
            }
            true
        });
        best
    }

    /// Generalized winding number (Jacobson 2013) with the hierarchical evaluation of
    /// Barill et al. 2018 (first-order expansion for nodes farther than `BETA` times their radius).
    pub fn winding_number(&self, mesh: &Mesh, p: Point) -> f64 {
        let root = &self.nodes[0];
        if (0..3).any(|k| p[k] < root.lo[k] || p[k] > root.hi[k]) {
            return 0.0;
        }
        let mut w = 0.0;
        self.traverse(|n, tris| {
            let r = sub(n.center, p);
            let d2 = norm2(r);
            if d2 > (BETA * n.radius).powi(2) {
                let m = &n.moment;
                let trace = m[0][0] + m[1][1] + m[2][2];
                let rmr = (0..3).map(|i| r[i] * dot(m[i], r)).sum::<f64>();
                w += (dot(r, n.area) + trace - 3.0 * rmr / d2) / d2.powf(1.5);
                return false;
            }
            w += tris
                .iter()
                .map(|&t| solid_angle(p, corners(mesh, t)))
                .sum::<f64>();
            true
        });
        w / (4.0 * PI)
    }

    /// Signed distance, positive inside (winding number > 0.5).
    pub fn signed_distance(&self, mesh: &Mesh, p: Point) -> f64 {
        let d = self.closest(mesh, p).0;
        if self.winding_number(mesh, p) > 0.5 {
            d
        } else {
            -d
        }
    }
}

/// Local thickness per mesh vertex: distance to the first hit of the ray along the inward
/// area-weighted vertex normal, `f64::INFINITY` if no hit. Where an adjacent face normal is almost
/// normal to the vertex normal (a concave corner), the rays along the inward face normals also
/// count and the smallest hit distance is the thickness. The rays skip the faces at the vertex and
/// the faces that they hit at a grazing angle.
pub fn local_thickness(mesh: &Mesh, bvh: &Bvh) -> Vec<f64> {
    let faces: Vec<Point> = (0..mesh.triangles.len() as u32)
        .map(|t| {
            let [a, b, c] = corners(mesh, t);
            cross(sub(b, a), sub(c, a))
        })
        .collect();
    let incident = super::simplify::vertex_triangles(mesh);
    crate::util::par::map_reduce(
        mesh.vertices.len(),
        4096,
        |range| {
            mesh.vertices[range.clone()]
                .iter()
                .zip(&incident[range])
                .map(|(&p, at)| {
                    let n = at.iter().fold([0.0; 3], |n, &t| add(n, faces[t as usize]));
                    if norm2(n) == 0.0 {
                        return f64::INFINITY;
                    }
                    let n = unit(n);
                    let hit = |d: Point| {
                        let d = scale(d, -1.0);
                        bvh.ray_where(mesh, p, d, f64::INFINITY, |t| {
                            let f = faces[t as usize];
                            !at.contains(&t) && dot(f, d).abs() >= RAY_GRAZE * norm2(f).sqrt()
                        })
                        .map_or(f64::INFINITY, |h| h.0)
                    };
                    let sides: Vec<Point> = at
                        .iter()
                        .map(|&t| faces[t as usize])
                        .filter(|&f| norm2(f) > 0.0)
                        .map(unit)
                        .collect();
                    if sides.iter().any(|&f| dot(f, n).abs() < GRAZE) {
                        sides.into_iter().map(hit).fold(hit(n), f64::min)
                    } else {
                        hit(n)
                    }
                })
                .collect::<Vec<_>>()
        },
        |mut a, mut b| {
            a.append(&mut b);
            a
        },
    )
    .unwrap_or_default()
}
