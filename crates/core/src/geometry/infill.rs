//! Infill solid: the part minus the wall. The wall is the union of convex wall elements: one prism
//! under each triangle, one wedge at each concave edge and one cone at each vertex on a concave
//! edge. Each element is a set of half-spaces. The infill boundary is the part of the element faces
//! that has wall on one side only and the part interior on the other side. The planes are the
//! input, and each point is the intersection of 3 planes. The side of a point to a plane comes
//! from a 4x4 determinant with a floating-point filter and exact expansion arithmetic, so all the
//! decisions agree with each other.

use std::collections::{BTreeMap, HashMap};

use robust::{Coord, Coord3D, orient2d, orient3d};

use super::bvh::Bvh;
use super::{Geometry, cross, dot, edge_triangles, sub, unit};
use crate::io::stl::Mesh;
use crate::mesh::IdMap;

type P3 = [f64; 3];
type Plane = [f64; 4];

const EPS: f64 = f64::EPSILON;
/// Infill features shorter than this fraction of the wall thickness merge.
pub const MERGE: f64 = 0.05;
/// Distance (fraction of the wall thickness) from a boundary polygon to the point that tells if
/// the polygon is in the part.
const PROBE: f64 = 0.01;
/// Smallest distance (fraction of the wall thickness) from the outer surface to a part of the infill
/// surface. Parts of the wall surface near the outer surface are nearer.
const FAR: f64 = 0.8;
/// Overlap (fraction of the wall thickness) of a vertex piece of the wall with the edge pieces, so that a
/// vertex on a nearly straight edge has a piece of nonzero width.
const CAP: f64 = 1e-3;
/// Length tolerance (fraction of the model size) for the points that are the same.
const TOL: f64 = 1e-6;
/// A triangle lower than this fraction of the wall thickness takes the plane of a neighbor.
const SLIVER: f64 = 1e-4;
/// Smallest ratio of height to longest edge of a triangle that the vertex removal makes.
const THIN: f64 = 1e-4;
/// Planes closer than this fraction of the wall thickness are the same.
const PLANE: f64 = 1e-6;
/// Largest angle (rad) between the normals of 2 adjacent triangles on one plane.
const COPLANAR: f64 = 1e-6;
/// The same, if the plane of the group is `FLAT`.
const NEAR_COPLANAR: f64 = 1e-4;
/// A face of the part is one plane if all its vertices are this close (fraction of the wall
/// thickness) to its fitted plane.
const FLAT: f64 = 1e-3;

/// Closed infill surface. `triangle_face`: face id per triangle.
pub struct Infill {
    pub mesh: Mesh,
    pub triangle_face: Vec<u32>,
    pub geometry: Option<Geometry>,
}

impl Infill {
    pub fn edge_positions(&self) -> Vec<f32> {
        self.geometry
            .as_ref()
            .map(|g| g.render().edge_positions)
            .unwrap_or_default()
    }
}

/// Infill solid of the part for the wall thickness `thickness`. Infill thinner than `line_width`
/// is dropped.
pub fn infill(geometry: &Geometry, thickness: f64, line_width: f64) -> Result<Infill, String> {
    let outer = &geometry.mesh;
    let (mesh, plane_of, source) = offset(outer, &geometry.triangle_face, thickness);
    let (mesh, plane_of) = keep_thick(mesh, plane_of, line_width);
    if mesh.triangles.is_empty() {
        return Ok(Infill {
            mesh,
            triangle_face: Vec::new(),
            geometry: None,
        });
    }
    let mut ids = BTreeMap::new();
    let first_new = geometry.faces.len() as u32;
    let triangle_face: Vec<u32> = plane_of
        .iter()
        .map(|p| match source.get(p) {
            Some(&t) => geometry.triangle_face[t as usize],
            None => {
                let next = first_new + ids.len() as u32;
                *ids.entry(*p).or_insert(next)
            }
        })
        .collect();
    let solid = Geometry::from_faces(mesh.clone(), triangle_face.clone());
    Ok(Infill {
        mesh,
        triangle_face,
        geometry: Some(solid),
    })
}

// Exact arithmetic (Shewchuk 1997): an expansion is a sum of nonoverlapping f64 values in increasing
// magnitude, without zeros.

fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let bv = s - a;
    let av = s - bv;
    (s, (a - av) + (b - bv))
}

fn two_prod(a: f64, b: f64) -> (f64, f64) {
    let p = a * b;
    (p, a.mul_add(b, -p))
}

fn grow(e: &mut Vec<f64>, b: f64) {
    let mut q = b;
    let mut k = 0;
    for i in 0..e.len() {
        let (s, h) = two_sum(q, e[i]);
        q = s;
        if h != 0.0 {
            e[k] = h;
            k += 1;
        }
    }
    e.truncate(k);
    if q != 0.0 {
        e.push(q);
    }
}

fn scale(e: &[f64], b: f64) -> Vec<f64> {
    let mut r = Vec::with_capacity(2 * e.len());
    for &x in e {
        let (p, l) = two_prod(x, b);
        grow(&mut r, l);
        grow(&mut r, p);
    }
    r
}

fn sum(mut e: Vec<f64>, f: &[f64]) -> Vec<f64> {
    for &x in f {
        grow(&mut e, x);
    }
    e
}

fn sign(e: &[f64]) -> i8 {
    e.last().map_or(0, |&x| if x > 0.0 { 1 } else { -1 })
}

fn det2_exact(a: f64, b: f64, c: f64, d: f64) -> Vec<f64> {
    let (p, pl) = two_prod(a, d);
    let (q, ql) = two_prod(-b, c);
    let mut r = Vec::with_capacity(4);
    for x in [pl, ql, p, q] {
        grow(&mut r, x);
    }
    r
}

fn det3_exact(m: [[f64; 3]; 3]) -> Vec<f64> {
    let a = scale(&det2_exact(m[1][1], m[1][2], m[2][1], m[2][2]), m[0][0]);
    let b = scale(&det2_exact(m[1][0], m[1][2], m[2][0], m[2][2]), -m[0][1]);
    let c = scale(&det2_exact(m[1][0], m[1][1], m[2][0], m[2][1]), m[0][2]);
    sum(sum(a, &b), &c)
}

/// Determinant and permanent of the absolute values.
fn det3(m: [[f64; 3]; 3]) -> (f64, f64) {
    let t = [
        (m[1][1] * m[2][2], m[1][2] * m[2][1]),
        (m[1][0] * m[2][2], m[1][2] * m[2][0]),
        (m[1][0] * m[2][1], m[1][1] * m[2][0]),
    ];
    let d = m[0][0] * (t[0].0 - t[0].1) - m[0][1] * (t[1].0 - t[1].1) + m[0][2] * (t[2].0 - t[2].1);
    let p = m[0][0].abs() * (t[0].0.abs() + t[0].1.abs())
        + m[0][1].abs() * (t[1].0.abs() + t[1].1.abs())
        + m[0][2].abs() * (t[2].0.abs() + t[2].1.abs());
    (d, p)
}

const COLS: [[usize; 3]; 4] = [[1, 2, 3], [0, 2, 3], [0, 1, 3], [0, 1, 2]];
const SIGNS: [f64; 4] = [1.0, -1.0, 1.0, -1.0];

/// Intersection point of 3 planes in homogeneous coordinates `h`: the 4D cross product of the plane
/// rows, so that `plane . h = det[plane; rows]` and the point is `h[..3] / h[3]`.
#[derive(Clone, Copy, Debug)]
struct Pt {
    planes: [u32; 3],
    h: [f64; 4],
    err: [f64; 4],
}

impl Pt {
    fn new(planes: &[Plane], ids: [u32; 3]) -> Pt {
        let rows = ids.map(|i| planes[i as usize]);
        let mut h = [0.0; 4];
        let mut err = [0.0; 4];
        for j in 0..4 {
            let (d, p) = det3(rows.map(|r| COLS[j].map(|c| r[c])));
            h[j] = SIGNS[j] * d;
            err[j] = 8.0 * EPS * p;
        }
        Pt {
            planes: ids,
            h,
            err,
        }
    }

    fn exact(&self, planes: &[Plane]) -> [Vec<f64>; 4] {
        let rows = self.planes.map(|i| planes[i as usize]);
        std::array::from_fn(|j| {
            let e = det3_exact(rows.map(|r| COLS[j].map(|c| r[c])));
            if SIGNS[j] < 0.0 {
                e.iter().map(|x| -x).collect()
            } else {
                e
            }
        })
    }

    fn coords(&self) -> P3 {
        [0, 1, 2].map(|k| self.h[k] / self.h[3])
    }

    /// Coordinates with an error below `tol`: from the exact point if the rounded one is not
    /// accurate.
    fn point(&self, planes: &[Plane], tol: f64) -> P3 {
        let x = self.coords();
        let w = self.h[3].abs() - self.err[3];
        if (0..3).all(|k| self.err[k] + x[k].abs() * self.err[3] < tol * w) {
            return x;
        }
        let e = self.exact(planes).map(|e| e.iter().sum::<f64>());
        [0, 1, 2].map(|k| e[k] / e[3])
    }
}

/// Sign of plane `q` at the point.
fn side(planes: &[Plane], p: &Pt, q: u32) -> i8 {
    if p.planes.contains(&q) {
        return 0;
    }
    let r = planes[q as usize];
    let mut s = 0.0;
    let mut bound = 0.0;
    let mut size = 0.0;
    for j in 0..4 {
        s += r[j] * p.h[j];
        bound += r[j].abs() * p.err[j];
        size += (r[j] * p.h[j]).abs();
    }
    let bound = bound * (1.0 + 8.0 * EPS) + 8.0 * EPS * size;
    if p.h[3].abs() > p.err[3] {
        if s.abs() <= bound {
            return 0;
        }
        let w = if p.h[3] > 0.0 { 1 } else { -1 };
        return if s > 0.0 { w } else { -w };
    }
    let e = p.exact(planes);
    let mut v = Vec::new();
    for j in 0..4 {
        v = sum(v, &scale(&e[j], r[j]));
    }
    sign(&v) * sign(&e[3])
}

/// Planes with unit normals. Planes closer than the tolerances share one id.
struct Planes {
    coef: Vec<Plane>,
    index: IdMap<[i64; 4], Vec<u32>>,
    /// Tolerance of the normal components and of the offset.
    tol: [f64; 2],
}

impl Planes {
    /// Planes that differ by less than `tol` (a length) in the box `|x| <= size` are the same.
    fn new(tol: f64, size: f64) -> Planes {
        Planes {
            coef: Vec::new(),
            index: IdMap::default(),
            tol: [tol / size, tol],
        }
    }

    /// Id and sign `s` of the plane `n . x + d`: `n . x + d` has the sign of `s * plane(x)`.
    fn add(&mut self, n: P3, d: f64) -> (u32, i8) {
        let len = dot(n, n).sqrt();
        let c = [n[0] / len, n[1] / len, n[2] / len, d / len];
        let tol = |k: usize| self.tol[usize::from(k == 3)];
        // A cell is 4 tolerances wide, so that a match is in the cell or in an adjacent cell.
        let cell = |c: &Plane| {
            std::array::from_fn::<i64, 4, _>(|k| (c[k] / (4.0 * tol(k))).floor() as i64)
        };
        for s in [1i8, -1] {
            let c = c.map(|x| f64::from(s) * x);
            let home = cell(&c);
            let range = |k: usize| {
                let x = c[k] / (4.0 * tol(k)) - home[k] as f64;
                (if x < 0.25 { -1 } else { 0 })..=(if x > 0.75 { 1 } else { 0 })
            };
            for a in range(0) {
                for b in range(1) {
                    for e in range(2) {
                        for f in range(3) {
                            let key = [home[0] + a, home[1] + b, home[2] + e, home[3] + f];
                            for &id in self.index.get(&key).into_iter().flatten() {
                                let q = self.coef[id as usize];
                                if (0..4).all(|k| (q[k] - c[k]).abs() <= tol(k)) {
                                    return (id, s);
                                }
                            }
                        }
                    }
                }
            }
        }
        let id = self.coef.len() as u32;
        self.index.entry(cell(&c)).or_default().push(id);
        self.coef.push(c);
        (id, 1)
    }
}

/// Half-space `sign * plane(x) <= 0`. A face on a `seed` constraint can be on the infill boundary.
#[derive(Clone, Copy)]
struct Con {
    plane: u32,
    sign: i8,
    seed: bool,
    /// Bounds only the cells of the element itself: the element part that is closer to the outer
    /// surface than half the wall thickness has no infill boundary.
    clip: bool,
}

struct Elem {
    cons: std::ops::Range<usize>,
    lo: P3,
    hi: P3,
}

struct Walls {
    planes: Planes,
    cons: Vec<Con>,
    elems: Vec<Elem>,
    /// Gauge plane -> a triangle of the outer surface under it.
    source: HashMap<u32, u32>,
    lo: P3,
    hi: P3,
}

/// Element from its constraints: the constraints without repeats and the bounding box, or `None`
/// if it is empty.
fn element(p: &[Plane], cons: &[Con], scale: f64) -> Option<(Vec<Con>, P3, P3)> {
    // Planes that merged: one constraint per plane, and no element between 2 equal planes.
    let mut kept: Vec<Con> = Vec::with_capacity(cons.len());
    for &c in cons {
        match kept
            .iter_mut()
            .find(|k| k.plane == c.plane && k.clip == c.clip)
        {
            Some(k) if k.sign != c.sign => {
                if !c.clip {
                    return None;
                }
            }
            Some(k) => k.seed |= c.seed,
            None => kept.push(c),
        }
    }
    let cons = kept;
    let plane = |c: &Con| p[c.plane as usize].map(|x| x * f64::from(c.sign));
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let tol = 1e-9 * scale;
    for i in 0..cons.len() {
        for j in i + 1..cons.len() {
            for k in j + 1..cons.len() {
                if cons[i].clip || cons[j].clip || cons[k].clip {
                    continue;
                }
                let [a, b, c] = [&cons[i], &cons[j], &cons[k]].map(plane);
                let m = [[a[0], a[1], a[2]], [b[0], b[1], b[2]], [c[0], c[1], c[2]]];
                let det = det3(m).0;
                if det.abs() < 1e-12 {
                    continue;
                }
                let r = [-a[3], -b[3], -c[3]];
                let x: P3 = std::array::from_fn(|col| {
                    let mut mm = m;
                    for row in 0..3 {
                        mm[row][col] = r[row];
                    }
                    det3(mm).0 / det
                });
                if cons.iter().filter(|c| !c.clip).all(|c| {
                    let q = plane(c);
                    dot([q[0], q[1], q[2]], x) + q[3] <= tol
                }) {
                    for d in 0..3 {
                        lo[d] = lo[d].min(x[d]);
                        hi[d] = hi[d].max(x[d]);
                    }
                }
            }
        }
    }
    if lo[0] > hi[0] {
        return None;
    }
    Some((cons, lo.map(|x| x - tol), hi.map(|x| x + tol)))
}

fn con(planes: &mut Planes, n: P3, d: f64, seed: bool) -> Con {
    let (plane, sign) = planes.add(n, d);
    Con {
        plane,
        sign,
        seed,
        clip: false,
    }
}

fn clip(planes: &mut Planes, n: P3, d: f64) -> Con {
    Con {
        clip: true,
        ..con(planes, n, d, false)
    }
}

fn neg(c: Con) -> Con {
    Con { sign: -c.sign, ..c }
}

/// Plane groups: adjacent triangles with almost the same normal share one plane. A sliver joins the
/// group of the neighbor that is the most coplanar with it.
fn plane_groups(mesh: &Mesh, face: &[u32], t: f64) -> (Vec<u32>, Vec<(P3, f64)>) {
    let n = mesh.triangles.len();
    let p = |v: u32| mesh.vertices[v as usize];
    let normals: Vec<P3> = mesh
        .triangles
        .iter()
        .map(|&[a, b, c]| cross(sub(p(b), p(a)), sub(p(c), p(a))))
        .collect();
    let mut sliver: Vec<bool> = (0..n)
        .map(|i| {
            let [a, b, c] = mesh.triangles[i];
            let long = [(a, b), (b, c), (c, a)]
                .map(|(u, v)| dot(sub(p(u), p(v)), sub(p(u), p(v))))
                .into_iter()
                .fold(0.0, f64::max)
                .sqrt();
            dot(normals[i], normals[i]).sqrt() < SLIVER * t * long
        })
        .collect();
    let edges = edge_triangles(&mesh.triangles);
    let flat = |(nrm, d): (P3, f64), tris: &[u32]| {
        tris.iter().all(|&i| {
            mesh.triangles[i as usize]
                .iter()
                .all(|&v| (dot(nrm, p(v)) + d).abs() <= FLAT * t)
        })
    };
    // A flat face of the part is one group.
    let mut by_face: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (i, &f) in face.iter().enumerate() {
        by_face.entry(f).or_default().push(i as u32);
    }
    let mut first: Vec<u32> = (0..n as u32).collect();
    for tris in by_face.values() {
        if flat(fit(mesh, &normals, tris), tris) {
            for &i in tris {
                first[i as usize] = tris[0];
                sliver[i as usize] = false;
            }
        }
    }
    let mut neighbors = vec![Vec::new(); n];
    for tris in edges.values() {
        if let [a, b] = tris[..] {
            neighbors[a as usize].push(b);
            neighbors[b as usize].push(a);
        }
    }
    // Triangles of a group that is not flat join only at the `COPLANAR` angle.
    let mut strict = vec![false; n];
    loop {
        let (group, members) = join(mesh, &normals, &sliver, &strict, &first, &neighbors, &edges);
        let planes: Vec<(P3, f64)> = members
            .iter()
            .map(|tris| fit(mesh, &normals, tris))
            .collect();
        let mut again = false;
        for (tris, &plane) in members.iter().zip(&planes) {
            if tris.iter().any(|&i| !strict[i as usize]) && !flat(plane, tris) {
                for &i in tris {
                    strict[i as usize] = true;
                }
                again = true;
            }
        }
        if !again {
            return (group, planes);
        }
    }
}

/// Group id per triangle, triangles per group.
fn join(
    mesh: &Mesh,
    normals: &[P3],
    sliver: &[bool],
    strict: &[bool],
    first: &[u32],
    neighbors: &[Vec<u32>],
    edges: &BTreeMap<(u32, u32), Vec<u32>>,
) -> (Vec<u32>, Vec<Vec<u32>>) {
    let n = mesh.triangles.len();
    let p = |v: u32| mesh.vertices[v as usize];
    let mut parent = first.to_vec();
    fn root(parent: &mut [u32], mut i: u32) -> u32 {
        while parent[i as usize] != i {
            parent[i as usize] = parent[parent[i as usize] as usize];
            i = parent[i as usize];
        }
        i
    }
    let (cos, near_cos) = (COPLANAR.cos(), NEAR_COPLANAR.cos());
    for tris in edges.values() {
        if let [a, b] = tris[..] {
            let (i, j) = (a as usize, b as usize);
            let limit = if strict[i] || strict[j] {
                cos
            } else {
                near_cos
            };
            if !sliver[i] && !sliver[j] && dot(unit(normals[i]), unit(normals[j])) > limit {
                let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
                parent[ra as usize] = rb;
            }
        }
    }
    // Slivers join in rounds, so that a sliver next to a sliver also joins.
    let mut todo: Vec<usize> = (0..n).filter(|&i| sliver[i]).collect();
    let mut joined = vec![false; n];
    while !todo.is_empty() {
        let mut next = Vec::new();
        let mut moved = false;
        for &i in &todo {
            let best = neighbors[i]
                .iter()
                .filter(|&&j| !sliver[j as usize] || joined[j as usize])
                .map(|&j| {
                    let [a, b, c] = mesh.triangles[j as usize];
                    let nj = unit(cross(sub(p(b), p(a)), sub(p(c), p(a))));
                    let dev = mesh.triangles[i]
                        .iter()
                        .map(|&v| dot(sub(p(v), p(a)), nj).abs())
                        .fold(0.0, f64::max);
                    (dev, j)
                })
                .min_by(|x, y| x.0.total_cmp(&y.0));
            match best {
                Some((_, j)) => {
                    let (ra, rb) = (root(&mut parent, i as u32), root(&mut parent, j));
                    parent[ra as usize] = rb;
                    joined[i] = true;
                    moved = true;
                }
                None => next.push(i),
            }
        }
        if !moved {
            break;
        }
        todo = next;
    }
    let mut group = vec![u32::MAX; n];
    let mut members: Vec<Vec<u32>> = Vec::new();
    let mut ids = HashMap::new();
    for (i, slot) in group.iter_mut().enumerate() {
        let r = root(&mut parent, i as u32);
        let g = *ids.entry(r).or_insert_with(|| {
            members.push(Vec::new());
            members.len() as u32 - 1
        });
        *slot = g;
        members[g as usize].push(i as u32);
    }
    (group, members)
}

/// Area-weighted normal and the offset half-way between the extreme vertices.
fn fit(mesh: &Mesh, normals: &[P3], tris: &[u32]) -> (P3, f64) {
    let mut s = [0.0; 3];
    for &i in tris {
        for k in 0..3 {
            s[k] += normals[i as usize][k];
        }
    }
    let nrm = unit(s);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for &i in tris {
        for &v in &mesh.triangles[i as usize] {
            let h = dot(nrm, mesh.vertices[v as usize]);
            lo = lo.min(h);
            hi = hi.max(h);
        }
    }
    (nrm, -(lo + hi) / 2.0)
}

fn walls(mesh: &Mesh, face: &[u32], t: f64) -> Walls {
    let p = |v: u32| mesh.vertices[v as usize];
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for v in &mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    }
    let scale = dot(sub(hi, lo), sub(hi, lo)).sqrt() + t;
    let (group, gplanes) = plane_groups(mesh, face, t);
    let mut w = Walls {
        planes: Planes::new(
            PLANE * t,
            lo.iter().chain(&hi).fold(0.0, |m: f64, x| m.max(x.abs())) + 6.0 * t,
        ),
        cons: Vec::new(),
        elems: Vec::new(),
        source: HashMap::new(),
        lo: lo.map(|x| x - 6.0 * t),
        hi: hi.map(|x| x + 6.0 * t),
    };
    let mut pending: Vec<Vec<Con>> = Vec::new();
    let gauge = |planes: &mut Planes, g: u32| {
        let (n, d) = gplanes[g as usize];
        neg(con(planes, n, d + t, true))
    };
    let side = |planes: &mut Planes, a: u32, b: u32, g: u32| {
        let (u, v) = (a.min(b), a.max(b));
        let n = unit(cross(sub(p(v), p(u)), gplanes[g as usize].0));
        let c = con(planes, n, -dot(n, p(u)), true);
        if (a, b) == (u, v) { c } else { neg(c) }
    };
    let cap = |planes: &mut Planes, v: u32, w: u32, margin: f64| {
        let n = unit(sub(p(w), p(v)));
        con(planes, n, -dot(n, p(v)) - margin, true)
    };
    for (i, &[a, b, c]) in mesh.triangles.iter().enumerate() {
        let g = group[i];
        let (n, d) = gplanes[g as usize];
        let mut cons = vec![
            con(&mut w.planes, n, d, false),
            gauge(&mut w.planes, g),
            clip(&mut w.planes, n, d + 0.5 * t),
        ];
        w.source.entry(cons[1].plane).or_insert(i as u32);
        for (u, v) in [(a, b), (b, c), (c, a)] {
            cons.push(side(&mut w.planes, u, v, g));
        }
        pending.push(cons);
    }
    let mut neighbors: Vec<Vec<u32>> = vec![Vec::new(); mesh.vertices.len()];
    let mut concave_at: Vec<Vec<(u32, Option<Con>)>> = vec![Vec::new(); mesh.vertices.len()];
    let mut groups_at: Vec<Vec<u32>> = vec![Vec::new(); mesh.vertices.len()];
    for (i, tri) in mesh.triangles.iter().enumerate() {
        for &v in tri {
            if !groups_at[v as usize].contains(&group[i]) {
                groups_at[v as usize].push(group[i]);
            }
        }
    }
    for (&(u, v), tris) in &edge_triangles(&mesh.triangles) {
        neighbors[u as usize].push(v);
        neighbors[v as usize].push(u);
        let [t1, t2] = tris[..] else { continue };
        let (g1, g2) = (group[t1 as usize], group[t2 as usize]);
        if g1 == g2 {
            continue;
        }
        let tri1 = mesh.triangles[t1 as usize];
        let k = (0..3)
            .find(|&k| tri1[k].min(tri1[(k + 1) % 3]) == u && tri1[k].max(tri1[(k + 1) % 3]) == v)
            .unwrap();
        let (a, b) = (tri1[k], tri1[(k + 1) % 3]);
        // Convex or concave as the planes of the walls see it, not as the vertices see it.
        let (n1, n2) = (gplanes[g1 as usize].0, gplanes[g2 as usize].0);
        if dot(cross(n1, n2), sub(p(b), p(a))) >= 0.0 {
            continue;
        }
        let mut cons = vec![
            neg(side(&mut w.planes, a, b, g1)),
            neg(side(&mut w.planes, b, a, g2)),
            neg(cap(&mut w.planes, a, b, 0.0)),
            neg(cap(&mut w.planes, b, a, 0.0)),
            gauge(&mut w.planes, g1),
            gauge(&mut w.planes, g2),
        ];
        let chamfer = (dot(n1, n2) < 0.0).then(|| {
            let m = unit([0, 1, 2].map(|k| -(n1[k] + n2[k])));
            con(&mut w.planes, m, -dot(m, p(u)) - t, true)
        });
        cons.extend(chamfer);
        let bisector = [0, 1, 2].map(|k| n1[k] + n2[k]);
        let half_cos = 0.5 * dot(bisector, bisector).sqrt();
        if half_cos > 1e-6 {
            let m = unit(bisector);
            cons.push(clip(&mut w.planes, m, -dot(m, p(u)) + 0.5 * t * half_cos));
        }
        pending.push(cons);
        concave_at[a as usize].push((b, chamfer));
        concave_at[b as usize].push((a, chamfer));
    }
    for v in 0..mesh.vertices.len() {
        if concave_at[v].is_empty() {
            continue;
        }
        let x = p(v as u32);
        let mut cons: Vec<Con> = neighbors[v]
            .iter()
            .map(|&nb| cap(&mut w.planes, v as u32, nb, CAP * t))
            .collect();
        let mut normal_sum = [0.0; 3];
        for &g in &groups_at[v] {
            let (n, d) = gplanes[g as usize];
            cons.push(gauge(&mut w.planes, g));
            cons.push(con(&mut w.planes, n, d - t, true));
            for k in 0..3 {
                normal_sum[k] += n[k];
            }
        }
        let cut: Vec<Con> = concave_at[v].iter().filter_map(|e| e.1).collect();
        if !cut.is_empty() && dot(normal_sum, normal_sum) > 1e-12 {
            let m = unit(normal_sum.map(|c| -c));
            cons.push(con(&mut w.planes, m, -dot(m, x) - t, true));
        }
        cons.extend(cut);
        for k in 0..3 {
            let mut e = [0.0; 3];
            e[k] = 1.0;
            cons.push(con(&mut w.planes, e, -x[k] - 4.0 * t, true));
            cons.push(neg(con(&mut w.planes, e, -x[k] + 4.0 * t, true)));
        }
        pending.push(cons);
    }
    let p = &w.planes.coef;
    let built = crate::util::par::map_reduce(
        pending.len(),
        64,
        |r| {
            pending[r]
                .iter()
                .map(|c| element(p, c, scale))
                .collect::<Vec<_>>()
        },
        |mut a, b| {
            a.extend(b);
            a
        },
    )
    .unwrap_or_default();
    for (cons, lo, hi) in built.into_iter().flatten() {
        let start = w.cons.len();
        w.cons.extend(cons);
        w.elems.push(Elem {
            cons: start..w.cons.len(),
            lo,
            hi,
        });
    }
    w
}

/// Bounding box tree.
struct Tree {
    nodes: Vec<(P3, P3, u32, u32, bool)>,
    items: Vec<u32>,
}

impl Tree {
    fn new(boxes: &[(P3, P3)]) -> Tree {
        let mut tree = Tree {
            nodes: Vec::new(),
            items: (0..boxes.len() as u32).collect(),
        };
        if !boxes.is_empty() {
            tree.build(boxes, 0, boxes.len());
        }
        tree
    }

    fn build(&mut self, boxes: &[(P3, P3)], start: usize, end: usize) -> usize {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for &i in &self.items[start..end] {
            let (l, h) = boxes[i as usize];
            for k in 0..3 {
                lo[k] = lo[k].min(l[k]);
                hi[k] = hi[k].max(h[k]);
            }
        }
        let node = self.nodes.len();
        self.nodes.push((lo, hi, start as u32, end as u32, true));
        if end - start > 4 {
            let axis = (0..3)
                .max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b])))
                .unwrap();
            let mid = (start + end) / 2;
            let center = |i: &u32| boxes[*i as usize].0[axis] + boxes[*i as usize].1[axis];
            self.items[start..end]
                .select_nth_unstable_by(mid - start, |a, b| center(a).total_cmp(&center(b)));
            self.build(boxes, start, mid);
            let right = self.build(boxes, mid, end);
            self.nodes[node].2 = right as u32;
            self.nodes[node].4 = false;
        }
        node
    }

    fn query(&self, lo: P3, hi: P3, out: &mut Vec<u32>, boxes: &[(P3, P3)]) {
        let mut stack = vec![0usize];
        let overlap = |l: P3, h: P3| (0..3).all(|k| l[k] <= hi[k] && h[k] >= lo[k]);
        while let Some(i) = stack.pop() {
            let Some(&(l, h, a, b, leaf)) = self.nodes.get(i) else {
                continue;
            };
            if !overlap(l, h) {
                continue;
            }
            if leaf {
                for &item in &self.items[a as usize..b as usize] {
                    let (l, h) = boxes[item as usize];
                    if overlap(l, h) {
                        out.push(item);
                    }
                }
            } else {
                stack.push(i + 1);
                stack.push(a as usize);
            }
        }
    }
}

/// Convex polygon on `plane`: edge `i` goes from `verts[i]` to `verts[i + 1]` on plane `edges[i]`,
/// counterclockwise around the plane normal.
#[derive(Clone)]
struct Poly {
    plane: u32,
    verts: Vec<Pt>,
    edges: Vec<u32>,
}

impl Poly {
    /// Box face on `plane`, with `axes[a]` the box planes normal to axis `a` (low, high).
    fn frame(planes: &[Plane], plane: u32, axes: [[u32; 2]; 3]) -> Poly {
        let n = planes[plane as usize];
        let k = (0..3)
            .max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))
            .unwrap();
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        let mut edges = vec![axes[j][0], axes[i][1], axes[j][1], axes[i][0]];
        if n[k] < 0.0 {
            edges.reverse();
        }
        let verts = (0..4)
            .map(|m| Pt::new(planes, [plane, edges[(m + 3) % 4], edges[m]]))
            .collect();
        Poly {
            plane,
            verts,
            edges,
        }
    }

    /// -1 if all vertices have `sign * plane(x) <= 0`, 1 if all have `>= 0` (and one `> 0`), 0
    /// otherwise.
    fn place(&self, planes: &[Plane], q: u32, s: i8) -> i8 {
        let (mut neg, mut pos) = (false, false);
        for v in &self.verts {
            match s * side(planes, v, q) {
                1 => pos = true,
                -1 => neg = true,
                _ => {}
            }
            if neg && pos {
                return 0;
            }
        }
        if pos { 1 } else { -1 }
    }

    /// Parts with `sign * plane(x) <= 0` and `>= 0` of a polygon that crosses the plane (`place`
    /// is 0).
    fn split(&self, planes: &[Plane], q: u32, s: i8) -> (Poly, Poly) {
        let n = self.verts.len();
        let part = || Poly {
            plane: self.plane,
            verts: Vec::with_capacity(n + 1),
            edges: Vec::with_capacity(n + 1),
        };
        let mut parts = [part(), part()];
        let sign = |m: usize| s * side(planes, &self.verts[m], q);
        let first = sign(0);
        let mut sa = first;
        for m in 0..n {
            let sb = if m + 1 == n { first } else { sign(m + 1) };
            let e = self.edges[m];
            let cut =
                (sa < 0 && sb > 0 || sa > 0 && sb < 0).then(|| Pt::new(planes, [self.plane, e, q]));
            for (part, dir) in parts.iter_mut().zip([1i8, -1]) {
                let (a, b) = (sa * dir, sb * dir);
                if a <= 0 {
                    part.verts.push(self.verts[m]);
                    part.edges.push(if a == 0 && b > 0 { q } else { e });
                }
                if let Some(x) = cut {
                    part.verts.push(x);
                    part.edges.push(if a < 0 { q } else { e });
                }
            }
            sa = sb;
        }
        let [inside, outside] = parts;
        (inside, outside)
    }

    fn bounds(&self) -> (P3, P3) {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for v in &self.verts {
            let x = v.coords();
            for k in 0..3 {
                lo[k] = lo[k].min(x[k]);
                hi[k] = hi[k].max(x[k]);
            }
        }
        (lo, hi)
    }

    fn reversed(mut self) -> Poly {
        self.verts.reverse();
        self.edges.reverse();
        self.edges.rotate_left(1);
        self
    }
}

/// Boundary polygons of the infill, oriented outward.
fn boundary(walls: &mut Walls) -> Vec<Poly> {
    let boxes: Vec<(P3, P3)> = walls.elems.iter().map(|e| (e.lo, e.hi)).collect();
    let tree = Tree::new(&boxes);
    let mut seeds: Vec<(u32, u32, i8)> = Vec::new();
    let mut on_plane: IdMap<u32, Vec<u32>> = IdMap::default();
    for (i, e) in walls.elems.iter().enumerate() {
        for c in walls.cons[e.cons.clone()].iter().filter(|c| !c.clip) {
            on_plane.entry(c.plane).or_default().push(i as u32);
            if c.seed {
                seeds.push((c.plane, i as u32, c.sign));
            }
        }
    }
    // The frame planes are made before the parallel part, which only reads the planes.
    let axes: [[u32; 2]; 3] = std::array::from_fn(|a| {
        let mut e = [0.0; 3];
        e[a] = 1.0;
        [walls.lo[a], walls.hi[a]].map(|x| walls.planes.add(e, -x).0)
    });
    let walls = &*walls;
    let planes = &walls.planes.coef;
    let run = |range: std::ops::Range<usize>| -> Vec<Poly> {
        let mut out = Vec::new();
        let (mut near, mut cands) = (Vec::new(), Vec::new());
        // One box query for the cells of an element.
        for group in seeds[range].chunk_by(|a, b| a.1 == b.1) {
            let elem = group[0].1;
            let cells: Vec<Option<Poly>> = group
                .iter()
                .map(|&(plane, ..)| {
                    seed_cell(walls, planes, Poly::frame(planes, plane, axes), elem)
                })
                .collect();
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for (l, h) in cells.iter().flatten().map(Poly::bounds) {
                for d in 0..3 {
                    lo[d] = lo[d].min(l[d]);
                    hi[d] = hi[d].max(h[d]);
                }
            }
            cands.clear();
            tree.query(lo, hi, &mut cands, &boxes);
            for (&(plane, _, s), cell) in group.iter().zip(cells) {
                let Some(cell) = cell else { continue };
                seed_cells(
                    walls,
                    planes,
                    cell,
                    elem,
                    s,
                    &on_plane[&plane],
                    &cands,
                    &boxes,
                    &mut near,
                    &mut |poly: Poly| out.push(poly),
                );
            }
        }
        out
    };
    crate::util::par::map_reduce(seeds.len(), 64, run, |mut a, b| {
        a.extend(b);
        a
    })
    .unwrap_or_default()
}

fn diagonal(walls: &Walls) -> f64 {
    let d = sub(walls.hi, walls.lo);
    dot(d, d).sqrt()
}

/// Part of the frame `cell` in element `elem`.
fn seed_cell(walls: &Walls, planes: &[Plane], mut cell: Poly, elem: u32) -> Option<Poly> {
    for c in &walls.cons[walls.elems[elem as usize].cons.clone()] {
        if c.plane != cell.plane {
            match cell.place(planes, c.plane, c.sign) {
                -1 => {}
                1 => return None,
                _ => cell = cell.split(planes, c.plane, c.sign).0,
            }
        }
    }
    Some(cell)
}

/// `cands`: the elements with a box that can touch the box of `cell`.
#[allow(clippy::too_many_arguments)]
fn seed_cells(
    walls: &Walls,
    planes: &[Plane],
    cell: Poly,
    elem: u32,
    s: i8,
    on_plane: &[u32],
    cands: &[u32],
    boxes: &[(P3, P3)],
    near: &mut Vec<u32>,
    emit: &mut impl FnMut(Poly),
) {
    let pi = cell.plane;
    let tol = TOL * diagonal(walls);
    let cons = |k: u32| &walls.cons[walls.elems[k as usize].cons.clone()];
    let (lo, hi) = cell.bounds();
    near.clear();
    near.extend(cands.iter().copied().filter(|&k| {
        let (l, h) = boxes[k as usize];
        k != elem && (0..3).all(|d| l[d] <= hi[d] && h[d] >= lo[d])
    }));
    const OFF: u32 = 1 << 31;
    for k in near.iter_mut() {
        if on_plane.binary_search(k).is_err() {
            *k |= OFF;
        }
    }
    near.sort_unstable();
    for k in near.iter_mut() {
        *k &= !OFF;
    }
    // Bit 0: wall on the negative side of the plane; bit 1: on the positive side.
    let bit = |s: i8| if s > 0 { 1u8 } else { 2 };
    let mut work = vec![(cell, bit(s), 0usize)];
    let mut pts: Vec<P3> = Vec::new();
    while let Some((poly, flags, start)) = work.pop() {
        let mut poly = Some(poly);
        let mut flags = flags;
        let mut index = start;
        pts.clear();
        let (mut lo, mut hi) = ([0.0; 3], [0.0; 3]);
        while index < near.len() {
            let k = near[index];
            index += 1;
            let cur = poly.as_ref().unwrap();
            if pts.is_empty() {
                pts.extend(cur.verts.iter().map(Pt::coords));
                (lo, hi) = cur.bounds();
            }
            let b = boxes[k as usize];
            if (0..3).any(|d| b.0[d] > hi[d] || b.1[d] < lo[d]) {
                continue;
            }
            let mut on = None;
            let mut empty = false;
            for c in cons(k).iter().filter(|c| !c.clip) {
                if c.plane == pi {
                    empty = on.is_some_and(|x| x != c.sign);
                    on = Some(c.sign);
                } else {
                    let r = planes[c.plane as usize];
                    let sc = f64::from(c.sign);
                    empty = pts
                        .iter()
                        .all(|x| sc * (r[0] * x[0] + r[1] * x[1] + r[2] * x[2] + r[3]) > tol);
                }
                if empty {
                    break;
                }
            }
            if empty {
                continue;
            }
            // `None`: all of `cur`.
            let mut inside: Option<Poly> = None;
            let mut outs = Vec::new();
            let mut gone = false;
            for c in cons(k).iter().filter(|c| !c.clip && c.plane != pi) {
                let base = inside.as_ref().unwrap_or(cur);
                match base.place(planes, c.plane, c.sign) {
                    -1 => {}
                    1 => {
                        gone = true;
                        break;
                    }
                    _ => {
                        let (i, o) = base.split(planes, c.plane, c.sign);
                        outs.push(o);
                        inside = Some(i);
                    }
                }
            }
            if gone {
                continue;
            }
            for o in outs {
                work.push((o, flags, index));
            }
            match on {
                None => {
                    poly = None;
                    break;
                }
                Some(sk) if sk == s && k < elem => {
                    poly = None;
                    break;
                }
                Some(sk) => {
                    flags |= bit(sk);
                    if inside.is_some() {
                        poly = inside;
                        pts.clear();
                    }
                    if flags == 3 {
                        poly = None;
                        break;
                    }
                }
            }
        }
        if let Some(p) = poly
            && flags != 3
        {
            emit(if flags == 2 { p } else { p.reversed() });
        }
    }
}

/// Offset surface: triangle mesh, plane id per triangle, outer triangle per gauge plane id.
fn offset(mesh: &Mesh, face: &[u32], t: f64) -> (Mesh, Vec<u32>, HashMap<u32, u32>) {
    let mut w = walls(mesh, face, t);
    let polys = boundary(&mut w);
    let (out, plane_of) = stitch(polys, &w.planes.coef, diagonal(&w));
    let (out, plane_of) = inside(out, plane_of, mesh, t);
    let (out, plane_of) = simplify(out, plane_of, &w.planes.coef, MERGE * t);
    (out, plane_of, w.source)
}

/// Shared vertices (the same exact point), vertices on the edges of other polygons, triangles.
fn stitch(polys: Vec<Poly>, planes: &[Plane], size: f64) -> (Mesh, Vec<u32>) {
    let cell = 1e-8 * size;
    let key = |x: P3| x.map(|c| (c / cell).floor() as i64);
    let verts: Vec<&Pt> = polys.iter().flat_map(|p| &p.verts).collect();
    // Polygon vertex -> plane triple, in the order of the first occurrence.
    let mut by_planes: IdMap<[u32; 3], u32> =
        IdMap::with_capacity_and_hasher(verts.len(), Default::default());
    let mut first: Vec<&Pt> = Vec::new();
    let triple: Vec<u32> = verts
        .iter()
        .map(|v| {
            let mut t = v.planes;
            t.sort_unstable();
            *by_planes.entry(t).or_insert_with(|| {
                first.push(v);
                first.len() as u32 - 1
            })
        })
        .collect();
    let xs: Vec<(P3, [i64; 3])> = crate::util::par::map_reduce(
        first.len(),
        4096,
        |r| {
            first[r]
                .iter()
                .map(|v| {
                    let x = v.point(planes, 1e-3 * cell);
                    (x, key(x))
                })
                .collect()
        },
        |mut a: Vec<_>, b| {
            a.extend(b);
            a
        },
    )
    .unwrap_or_default();
    let mut grid: IdMap<[i64; 3], Vec<u32>> =
        IdMap::with_capacity_and_hasher(xs.len(), Default::default());
    for (i, x) in xs.iter().enumerate() {
        grid.entry(x.1).or_default().push(i as u32);
    }
    // (triple, earlier triple at the same exact point), in the search order of the cells.
    let same: Vec<(u32, u32)> = crate::util::par::map_reduce(
        first.len(),
        4096,
        |r| {
            let mut out = Vec::new();
            for i in r {
                let k = xs[i].1;
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            for &j in grid
                                .get(&[k[0] + dx, k[1] + dy, k[2] + dz])
                                .into_iter()
                                .flatten()
                                .take_while(|&&j| (j as usize) < i)
                            {
                                if first[j as usize]
                                    .planes
                                    .iter()
                                    .all(|&q| side(planes, first[i], q) == 0)
                                {
                                    out.push((i as u32, j));
                                }
                            }
                        }
                    }
                }
            }
            out
        },
        |mut a: Vec<_>, b| {
            a.extend(b);
            a
        },
    )
    .unwrap_or_default();
    let mut coords: Vec<P3> = Vec::new();
    let mut reps: Vec<Pt> = Vec::new();
    let mut ids: Vec<u32> = Vec::with_capacity(first.len());
    let mut rep = vec![false; first.len()];
    let mut m = same.iter().peekable();
    for (i, v) in first.iter().enumerate() {
        let mut found = None;
        while let Some(&&(a, j)) = m.peek() {
            if a as usize != i {
                break;
            }
            m.next();
            if found.is_none() && rep[j as usize] {
                found = Some(ids[j as usize]);
            }
        }
        ids.push(found.unwrap_or_else(|| {
            rep[i] = true;
            coords.push(xs[i].0);
            reps.push(**v);
            coords.len() as u32 - 1
        }));
    }
    // Ring per polygon: (vertex, plane of the edge to the next vertex).
    let mut rings: Vec<(u32, Vec<(u32, u32)>)> = Vec::with_capacity(polys.len());
    let mut at = 0;
    for poly in &polys {
        let mut ring: Vec<(u32, u32)> = Vec::with_capacity(poly.verts.len());
        let n = poly.verts.len();
        for (&t, &e) in triple[at..at + n].iter().zip(&poly.edges) {
            let id = ids[t as usize];
            match ring.last_mut() {
                Some(last) if last.0 == id => last.1 = e,
                _ => ring.push((id, e)),
            }
        }
        while ring.len() > 1 && ring[0].0 == ring[ring.len() - 1].0 {
            ring.pop();
        }
        if ring.len() >= 3 {
            rings.push((poly.plane, ring));
        }
        at += n;
    }
    let rings = cancel(rings, |r| r.1.iter().map(|x| x.0).collect());
    // Extra vertices on each polygon edge, until each directed edge has an opposite edge.
    let mut extra: Vec<Vec<Vec<u32>>> = rings.iter().map(|r| vec![Vec::new(); r.1.len()]).collect();
    fn chain<'a>(
        ring: &[(u32, u32)],
        e: usize,
        extra: &'a [u32],
    ) -> impl Iterator<Item = u32> + Clone + 'a {
        let (u, v) = (ring[e].0, ring[(e + 1) % ring.len()].0);
        std::iter::once(u)
            .chain(extra.iter().copied())
            .chain(std::iter::once(v))
    }
    /// Undirected pieces of the edge and their orientation.
    fn windows<'a>(
        ring: &[(u32, u32)],
        e: usize,
        extra: &'a [u32],
    ) -> impl Iterator<Item = ((u32, u32), i32)> + 'a {
        let c = chain(ring, e, extra);
        c.clone()
            .zip(c.skip(1))
            .map(|(a, b)| ((a.min(b), a.max(b)), if a < b { 1 } else { -1 }))
    }
    let mut prev: (Vec<(usize, usize)>, Vec<u32>) = (Vec::new(), Vec::new());
    loop {
        let edges: usize = rings.iter().map(|r| r.1.len()).sum();
        let mut count: IdMap<(u32, u32), i32> =
            IdMap::with_capacity_and_hasher(edges, Default::default());
        for ((_, ring), x) in rings.iter().zip(&extra) {
            for (e, x) in x.iter().enumerate() {
                for (k, s) in windows(ring, e, x) {
                    *count.entry(k).or_default() += s;
                }
            }
        }
        let open: Vec<(usize, usize)> = crate::util::par::map_reduce(
            rings.len(),
            4096,
            |r| {
                r.flat_map(|p| (0..rings[p].1.len()).map(move |e| (p, e)))
                    .filter(|&(p, e)| {
                        windows(&rings[p].1, e, &extra[p][e]).any(|(k, _)| count[&k] != 0)
                    })
                    .collect()
            },
            |mut a: Vec<_>, b| {
                a.extend(b);
                a
            },
        )
        .unwrap_or_default();
        if open.is_empty() {
            break;
        }
        let mut cands: Vec<u32> = open
            .iter()
            .flat_map(|&(p, e)| chain(&rings[p].1, e, &extra[p][e]))
            .collect();
        cands.sort_unstable();
        cands.dedup();
        // An edge searched in the previous round gives the same answer for the same candidates.
        let again: Vec<bool> = open
            .iter()
            .map(|x| prev.0.binary_search(x).is_ok())
            .collect();
        let fresh: Vec<bool> = cands
            .iter()
            .map(|w| prev.1.binary_search(w).is_err())
            .collect();
        if again.iter().all(|&a| a) && !fresh.contains(&true) {
            break;
        }
        let boxes: Vec<(P3, P3)> = cands
            .iter()
            .map(|&v| {
                let x = coords[v as usize];
                (x.map(|c| c - cell), x.map(|c| c + cell))
            })
            .collect();
        let tree = Tree::new(&boxes);
        let search = |range: std::ops::Range<usize>| {
            let mut found = Vec::new();
            let mut near = Vec::new();
            for (&(p, e), &again) in open[range.clone()].iter().zip(&again[range]) {
                let (plane, ring) = (rings[p].0, &rings[p].1);
                let (u, v) = (ring[e].0, ring[(e + 1) % ring.len()].0);
                let line = [plane, ring[e].1];
                let (xu, xv) = (coords[u as usize], coords[v as usize]);
                near.clear();
                let lo = [0, 1, 2].map(|k| xu[k].min(xv[k]));
                let hi = [0, 1, 2].map(|k| xu[k].max(xv[k]));
                tree.query(lo, hi, &mut near, &boxes);
                let d = sub(xv, xu);
                let len2 = dot(d, d);
                let on: Vec<u32> = near
                    .iter()
                    .filter(|&&i| !again || fresh[i as usize])
                    .map(|&i| cands[i as usize])
                    .filter(|&w| {
                        let lambda = dot(sub(coords[w as usize], xu), d) / len2;
                        w != u
                            && w != v
                            && !extra[p][e].contains(&w)
                            && lambda > 0.0
                            && lambda < 1.0
                            && line
                                .iter()
                                .all(|&q| side(planes, &reps[w as usize], q) == 0)
                    })
                    .collect();
                if !on.is_empty() {
                    found.push((p, e, on));
                }
            }
            found
        };
        let found = crate::util::par::map_reduce(open.len(), 1024, search, |mut a, b| {
            a.extend(b);
            a
        })
        .unwrap_or_default();
        prev = (open, cands);
        let added = !found.is_empty();
        for (p, e, on) in found {
            let ring = &rings[p].1;
            let xu = coords[ring[e].0 as usize];
            let d = sub(coords[ring[(e + 1) % ring.len()].0 as usize], xu);
            let list = &mut extra[p][e];
            list.extend(on);
            list.sort_by(|&a, &b| {
                let at = |w: u32| dot(sub(coords[w as usize], xu), d);
                at(a).total_cmp(&at(b))
            });
        }
        if !added {
            break;
        }
    }
    let mut triangles = Vec::new();
    let mut plane_of = Vec::new();
    for (p, (plane, ring)) in rings.iter().enumerate() {
        let mut full: Vec<(u32, bool)> = Vec::new();
        for e in 0..ring.len() {
            full.push((ring[e].0, true));
            full.extend(extra[p][e].iter().map(|&w| (w, false)));
        }
        for ring in simple_rings(full) {
            let n = ring.len();
            if n < 3 {
                continue;
            }
            let apex =
                (0..n).find(|&i| ring[i].1 && ring[(i + 1) % n].1 && ring[(i + n - 1) % n].1);
            match apex {
                Some(a) => {
                    for k in 1..n - 1 {
                        triangles.push([ring[a].0, ring[(a + k) % n].0, ring[(a + k + 1) % n].0]);
                        plane_of.push(*plane);
                    }
                }
                None => {
                    let mut c = [0.0; 3];
                    for &(v, _) in &ring {
                        for k in 0..3 {
                            c[k] += coords[v as usize][k] / n as f64;
                        }
                    }
                    coords.push(c);
                    let ci = coords.len() as u32 - 1;
                    for k in 0..n {
                        triangles.push([ci, ring[k].0, ring[(k + 1) % n].0]);
                        plane_of.push(*plane);
                    }
                }
            }
        }
    }
    (
        Mesh {
            vertices: coords,
            triangles,
        },
        plane_of,
    )
}

/// Splits a ring at its repeated vertices into rings without repeated vertices.
/// Polygons with the same vertex ring are coincident faces of 2 cells: they cancel by orientation.
fn cancel<T>(items: Vec<T>, ring: impl Fn(&T) -> Vec<u32>) -> Vec<T> {
    let mut net: HashMap<Vec<u32>, (i32, usize)> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        let mut k = ring(item);
        let m = (0..k.len()).min_by_key(|&j| k[j]).unwrap_or(0);
        k.rotate_left(m);
        let mut r = k.clone();
        r[1..].reverse();
        let (key, sign) = if k <= r { (k, 1) } else { (r, -1) };
        let e = net.entry(key).or_insert((0, i));
        e.0 += sign;
        if e.0 == sign {
            e.1 = i;
        }
    }
    let mut keep = vec![false; items.len()];
    for (n, i) in net.into_values() {
        keep[i] = n != 0;
    }
    items
        .into_iter()
        .zip(keep)
        .filter_map(|(item, k)| k.then_some(item))
        .collect()
}

fn simple_rings(ring: Vec<(u32, bool)>) -> Vec<Vec<(u32, bool)>> {
    let mut out = Vec::new();
    let mut path: Vec<(u32, bool)> = Vec::with_capacity(ring.len());
    for item in ring {
        if let Some(i) = path.iter().position(|p| p.0 == item.0) {
            out.push(path.split_off(i));
        }
        path.push(item);
    }
    out.push(path);
    out
}

/// Removes the vertices that do not change the shape and merges the features shorter than `merge`.
fn simplify(mesh: Mesh, plane_of: Vec<u32>, planes: &[Plane], merge: f64) -> (Mesh, Vec<u32>) {
    let (mut mesh, mut plane_of) = compact(mesh, plane_of, planes);
    loop {
        let (merged, merged_planes, changed) = merge_short(mesh, plane_of, planes, merge);
        (mesh, plane_of) = compact(merged, merged_planes, planes);
        if !changed {
            return (mesh, plane_of);
        }
    }
}

/// Collapses the edges shorter than `merge`, shortest first, if the mesh stays valid.
fn merge_short(
    mesh: Mesh,
    plane_of: Vec<u32>,
    planes: &[Plane],
    merge: f64,
) -> (Mesh, Vec<u32>, bool) {
    let Mesh {
        vertices: x,
        mut triangles,
    } = mesh;
    let mut alive = vec![true; triangles.len()];
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); x.len()];
    for (i, t) in triangles.iter().enumerate() {
        for &v in t {
            around[v as usize].push(i as u32);
        }
    }
    let mut edges: Vec<(f64, u32, u32)> = Vec::new();
    for t in &triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let d = sub(x[a as usize], x[b as usize]);
            if a < b && dot(d, d) < merge * merge {
                edges.push((dot(d, d), a, b));
            }
        }
    }
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut guard = Guard::new(&x, &triangles);
    let mut changed = false;
    for &(_, a, b) in &edges {
        for (v, u) in [(a, b), (b, a)] {
            if collapse(
                v,
                u,
                &x,
                &mut triangles,
                &mut alive,
                &mut around,
                &plane_of,
                planes,
                &mut guard,
            ) {
                changed = true;
                break;
            }
        }
    }
    let (mesh, plane_of) = retain(
        Mesh {
            vertices: x,
            triangles,
        },
        plane_of,
        |i| alive[i],
    );
    (mesh, plane_of, changed)
}

/// Moves vertex `v` onto `u` if no triangle turns over, leaves its plane or crosses another one.
#[allow(clippy::too_many_arguments)]
fn collapse(
    v: u32,
    u: u32,
    x: &[P3],
    triangles: &mut [[u32; 3]],
    alive: &mut [bool],
    around: &mut [Vec<u32>],
    plane_of: &[u32],
    planes: &[Plane],
    guard: &mut Guard,
) -> bool {
    let tris: &[[u32; 3]] = triangles;
    let live = |w: u32| {
        around[w as usize]
            .iter()
            .copied()
            .filter(|&t| alive[t as usize])
    };
    let mut shared = [u32::MAX; 2];
    let mut count = 0;
    for t in live(v).filter(|&t| tris[t as usize].contains(&u)) {
        if count < 2 {
            shared[count] = t;
        }
        count += 1;
    }
    if count != 2 {
        return false;
    }
    let [Some(o0), Some(o1)] =
        shared.map(|t| tris[t as usize].iter().copied().find(|&w| w != u && w != v))
    else {
        return false;
    };
    if o0 == o1 {
        return false;
    }
    let moved = || live(v).filter(|&t| !shared.contains(&t));
    for t in moved() {
        let tri = tris[t as usize];
        let old = tri.map(|w| x[w as usize]);
        let new = tri.map(|w| x[if w == v { u } else { w } as usize]);
        let n_old = cross(sub(old[1], old[0]), sub(old[2], old[0]));
        let n_new = cross(sub(new[1], new[0]), sub(new[2], new[0]));
        let q = planes[plane_of[t as usize] as usize];
        let len = dot(n_new, n_new).sqrt();
        if len == 0.0
            || dot(n_new, n_old) <= 0.2 * len * dot(n_old, n_old).sqrt()
            || dot(n_new, [q[0], q[1], q[2]]).abs() < 0.2 * len
        {
            return false;
        }
    }
    // Link condition: u and v share only the 2 opposite vertices.
    let next_to_u = |y: u32| live(u).any(|t| tris[t as usize].contains(&y));
    if live(v).any(|t| {
        tris[t as usize]
            .iter()
            .any(|&y| y != u && y != v && y != o0 && y != o1 && next_to_u(y))
    }) {
        return false;
    }
    let fan: Vec<[u32; 3]> = moved()
        .map(|t| tris[t as usize].map(|w| if w == v { u } else { w }))
        .collect();
    if guard.hits(&fan, v, x, tris, alive) {
        return false;
    }
    for t in shared {
        alive[t as usize] = false;
    }
    for t in std::mem::take(&mut around[v as usize]) {
        if alive[t as usize] {
            for w in triangles[t as usize].iter_mut() {
                if *w == v {
                    *w = u;
                }
            }
            around[u as usize].push(t);
            guard.grow(t, x, triangles);
        }
    }
    true
}

/// Box tree of the triangles. The box of a changed triangle and the boxes of the tree nodes above it
/// grow to hold its new shape.
struct Guard {
    tree: Tree,
    boxes: Vec<(P3, P3)>,
    parent: Vec<u32>,
    leaf: Vec<u32>,
}

fn tri_box(t: [P3; 3]) -> (P3, P3) {
    (
        [0, 1, 2].map(|k| t[0][k].min(t[1][k]).min(t[2][k])),
        [0, 1, 2].map(|k| t[0][k].max(t[1][k]).max(t[2][k])),
    )
}

impl Guard {
    fn new(x: &[P3], triangles: &[[u32; 3]]) -> Guard {
        let boxes: Vec<(P3, P3)> = triangles
            .iter()
            .map(|t| tri_box(t.map(|w| x[w as usize])))
            .collect();
        let tree = Tree::new(&boxes);
        let mut parent = vec![0; tree.nodes.len()];
        let mut leaf = vec![0; boxes.len()];
        for (i, &(_, _, a, b, is_leaf)) in tree.nodes.iter().enumerate() {
            if is_leaf {
                for &item in &tree.items[a as usize..b as usize] {
                    leaf[item as usize] = i as u32;
                }
            } else {
                parent[i + 1] = i as u32;
                parent[a as usize] = i as u32;
            }
        }
        Guard {
            tree,
            boxes,
            parent,
            leaf,
        }
    }

    fn grow(&mut self, t: u32, x: &[P3], triangles: &[[u32; 3]]) {
        let (lo, hi) = tri_box(triangles[t as usize].map(|w| x[w as usize]));
        let join = |b: &mut (P3, P3)| {
            for k in 0..3 {
                b.0[k] = b.0[k].min(lo[k]);
                b.1[k] = b.1[k].max(hi[k]);
            }
        };
        join(&mut self.boxes[t as usize]);
        let mut node = self.leaf[t as usize] as usize;
        loop {
            let n = &mut self.tree.nodes[node];
            let mut b = (n.0, n.1);
            join(&mut b);
            (n.0, n.1) = b;
            if node == 0 {
                break;
            }
            node = self.parent[node] as usize;
        }
    }

    /// True if a triangle of `fan` crosses a triangle without a common vertex, other than the
    /// triangles on `v`.
    fn hits(
        &self,
        fan: &[[u32; 3]],
        v: u32,
        x: &[P3],
        triangles: &[[u32; 3]],
        alive: &[bool],
    ) -> bool {
        let fan: Vec<_> = fan
            .iter()
            .map(|&t| {
                let a = t.map(|w| x[w as usize]);
                (t, a, tri_box(a))
            })
            .collect();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for (_, _, (l, h)) in &fan {
            for k in 0..3 {
                lo[k] = lo[k].min(l[k]);
                hi[k] = hi[k].max(h[k]);
            }
        }
        let mut near = Vec::new();
        self.tree.query(lo, hi, &mut near, &self.boxes);
        near.into_iter().any(|j| {
            let other = triangles[j as usize];
            let (l, h) = self.boxes[j as usize];
            alive[j as usize]
                && !other.contains(&v)
                && fan.iter().any(|&(tri, a, (lo, hi))| {
                    (0..3).all(|k| l[k] <= hi[k] && h[k] >= lo[k])
                        && !other.iter().any(|w| tri.contains(w))
                        && crosses(a, other.map(|w| x[w as usize]))
                })
        })
    }
}

/// True if an edge of one triangle goes through the other triangle.
fn crosses(a: [P3; 3], b: [P3; 3]) -> bool {
    let c = |p: P3| Coord3D {
        x: p[0],
        y: p[1],
        z: p[2],
    };
    let pierces = |p: P3, q: P3, [a, b, d]: [P3; 3]| {
        let side = |y| orient3d(c(a), c(b), c(d), c(y));
        let edge = |u, v| orient3d(c(p), c(q), c(u), c(v));
        let (sp, sq) = (side(p), side(q));
        let s = [edge(a, b), edge(b, d), edge(d, a)];
        (sp > 0.0 && sq < 0.0 || sp < 0.0 && sq > 0.0)
            && (s.iter().all(|&x| x > 0.0) || s.iter().all(|&x| x < 0.0))
    };
    let apart = |[a, b, d]: [P3; 3], o: [P3; 3]| {
        let s = o.map(|y| orient3d(c(a), c(b), c(d), c(y)));
        s.iter().all(|&x| x > 0.0) || s.iter().all(|&x| x < 0.0)
    };
    // Projected along the main axis of the normal of `a`, an edge line of one triangle with the
    // other triangle strictly on its outer side separates them. This is cheap for the near
    // coplanar neighbours, where orient3d needs its exact stages.
    let n = cross(sub(a[1], a[0]), sub(a[2], a[0]));
    let k = (0..3)
        .max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs()))
        .unwrap();
    let c2 = |p: P3| Coord {
        x: p[(k + 1) % 3],
        y: p[(k + 2) % 3],
    };
    let split = |s: [P3; 3], o: [P3; 3]| {
        (0..3).any(|e| {
            let (p, q) = (c2(s[e]), c2(s[(e + 1) % 3]));
            let r = orient2d(p, q, c2(s[(e + 2) % 3]));
            o.iter().all(|&y| {
                let w = orient2d(p, q, c2(y));
                r > 0.0 && w < 0.0 || r < 0.0 && w > 0.0
            })
        })
    };
    !split(a, b)
        && !split(b, a)
        && !apart(a, b)
        && !apart(b, a)
        && (0..3).any(|k| pierces(a[k], a[(k + 1) % 3], b) || pierces(b[k], b[(k + 1) % 3], a))
}

/// Keeps the infill components that hold a ball of diameter `width`: the component minus a
/// wall of `width / 2` is not empty. The test points are the midpoints of the inward rays from the
/// triangle centroids.
fn keep_thick(mesh: Mesh, plane_of: Vec<u32>, width: f64) -> (Mesh, Vec<u32>) {
    let comp = super::bodies(&mesh.vertices, &mesh.triangles);
    let count = comp.iter().max().map_or(0, |&c| c as usize + 1);
    let mut keep = vec![false; count];
    if !mesh.triangles.is_empty() {
        let bvh = Bvh::new(&mesh);
        let p = |v: u32| mesh.vertices[v as usize];
        for (i, &[a, b, c]) in mesh.triangles.iter().enumerate() {
            let k = comp[i] as usize;
            if keep[k] {
                continue;
            }
            let n = cross(sub(p(b), p(a)), sub(p(c), p(a)));
            if dot(n, n) == 0.0 {
                continue;
            }
            let n = unit(n).map(|x| -x);
            let g = [0, 1, 2].map(|j| (p(a)[j] + p(b)[j] + p(c)[j]) / 3.0);
            if let Some((s, _)) = bvh.ray(&mesh, g, n) {
                let m = [0, 1, 2].map(|j| g[j] + 0.5 * s * n[j]);
                keep[k] = bvh.closest(&mesh, m).0 >= 0.5 * width;
            }
        }
    }
    retain(mesh, plane_of, |i| keep[comp[i] as usize])
}

/// Connected parts of the surface across edges with one triangle on each side. One probe per part, next to its
/// largest triangle on the side away from the wall, tells if the part is inside the outer surface and far from it.
fn inside(mesh: Mesh, plane_of: Vec<u32>, outer: &Mesh, t: f64) -> (Mesh, Vec<u32>) {
    let mut uses: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
    for (i, t) in mesh.triangles.iter().enumerate() {
        for k in 0..3 {
            let e = uses.entry((t[k], t[(k + 1) % 3])).or_insert((0, 0));
            e.0 += 1;
            e.1 = i as u32;
        }
    }
    let mut parent: Vec<u32> = (0..mesh.triangles.len() as u32).collect();
    fn root(parent: &mut [u32], mut v: u32) -> u32 {
        while parent[v as usize] != v {
            parent[v as usize] = parent[parent[v as usize] as usize];
            v = parent[v as usize];
        }
        v
    }
    for (&(a, b), &(n, i)) in &uses {
        if n == 1
            && let Some(&(1, j)) = uses.get(&(b, a))
        {
            let (x, y) = (root(&mut parent, i), root(&mut parent, j));
            parent[x.max(y) as usize] = x.min(y);
        }
    }
    let p = |v: u32| mesh.vertices[v as usize];
    let mut largest: HashMap<u32, (f64, usize)> = HashMap::new();
    for (i, &[a, b, c]) in mesh.triangles.iter().enumerate() {
        let n = cross(sub(p(b), p(a)), sub(p(c), p(a)));
        let e = largest
            .entry(root(&mut parent, i as u32))
            .or_insert((-1.0, i));
        if dot(n, n) > e.0 {
            *e = (dot(n, n), i);
        }
    }
    let bvh = Bvh::new(outer);
    let parts: Vec<(u32, usize)> = largest.into_iter().map(|(r, (_, i))| (r, i)).collect();
    let probe = |range: std::ops::Range<usize>| -> Vec<(u32, bool)> {
        parts[range]
            .iter()
            .map(|&(r, i)| {
                let [a, b, c] = mesh.triangles[i];
                let n = unit(cross(sub(p(b), p(a)), sub(p(c), p(a))));
                let g = [0, 1, 2].map(|k| (p(a)[k] + p(b)[k] + p(c)[k]) / 3.0);
                let x = [0, 1, 2].map(|k| g[k] - PROBE * t * n[k]);
                (
                    r,
                    bvh.winding_number(outer, x) > 0.5 && bvh.closest(outer, g).0 > FAR * t,
                )
            })
            .collect()
    };
    let keep: HashMap<u32, bool> =
        crate::util::par::map_reduce(parts.len(), 64, probe, |mut a, b| {
            a.extend(b);
            a
        })
        .unwrap_or_default()
        .into_iter()
        .collect();
    let root_of: Vec<u32> = (0..mesh.triangles.len() as u32)
        .map(|i| root(&mut parent, i))
        .collect();
    retain(mesh, plane_of, |i| keep[&root_of[i]])
}

/// The triangles `keep` selects, with their vertices only.
fn retain(mesh: Mesh, plane_of: Vec<u32>, keep: impl Fn(usize) -> bool) -> (Mesh, Vec<u32>) {
    let mut triangles = Vec::new();
    let mut planes = Vec::new();
    for (i, t) in mesh.triangles.iter().enumerate() {
        if keep(i) {
            triangles.push(*t);
            planes.push(plane_of[i]);
        }
    }
    let mut map = vec![u32::MAX; mesh.vertices.len()];
    let mut vertices = Vec::new();
    for t in &mut triangles {
        for v in t.iter_mut() {
            if map[*v as usize] == u32::MAX {
                map[*v as usize] = vertices.len() as u32;
                vertices.push(mesh.vertices[*v as usize]);
            }
            *v = map[*v as usize];
        }
    }
    (
        Mesh {
            vertices,
            triangles,
        },
        planes,
    )
}

/// True if the height of the triangle is below `THIN` times its longest edge.
fn sliver([a, b, c]: [P3; 3]) -> bool {
    let n = cross(sub(b, a), sub(c, a));
    let longest = [sub(b, a), sub(c, b), sub(a, c)]
        .map(|e| dot(e, e))
        .into_iter()
        .fold(0.0, f64::max);
    dot(n, n) <= THIN * THIN * longest * longest
}

/// Removes the vertices inside one plane and the vertices on a straight edge between 2 planes. Each removal is
/// an edge collapse that keeps all the triangles in their planes with a positive area, so the shape does not change.
fn compact(mut mesh: Mesh, plane_of: Vec<u32>, planes: &[Plane]) -> (Mesh, Vec<u32>) {
    let mut incident: Vec<Vec<u32>> = vec![Vec::new(); mesh.vertices.len()];
    for (i, t) in mesh.triangles.iter().enumerate() {
        for &v in t {
            incident[v as usize].push(i as u32);
        }
    }
    let area = |x: &[P3], [a, b, c]: [u32; 3], plane: u32| {
        let q = planes[plane as usize];
        let k = (0..3)
            .max_by(|&i, &j| q[i].abs().total_cmp(&q[j].abs()))
            .unwrap();
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        let c2 = |v: u32| Coord {
            x: x[v as usize][i],
            y: x[v as usize][j],
        };
        orient2d(c2(a), c2(b), c2(c))
    };
    let mut turn = vec![0.0; planes.len()];
    for (i, &tri) in mesh.triangles.iter().enumerate() {
        turn[plane_of[i] as usize] += area(&mesh.vertices, tri, plane_of[i]);
    }
    let sense: Vec<f64> = (0..mesh.triangles.len())
        .map(|i| {
            let a = area(&mesh.vertices, mesh.triangles[i], plane_of[i]);
            if a != 0.0 {
                a.signum()
            } else {
                turn[plane_of[i] as usize].signum()
            }
        })
        .collect();
    let mut alive = vec![true; mesh.triangles.len()];
    let after = |tri: [u32; 3], v: u32| (tri.iter().position(|&x| x == v).unwrap(), tri);
    let mut work: Vec<u32> = (0..mesh.vertices.len() as u32).rev().collect();
    let mut queued = vec![true; mesh.vertices.len()];
    // Per vertex scratch: the first triangle of v that ends at it, and the stamp of the last link test.
    let mut first = vec![(0u32, 0u32); mesh.vertices.len()];
    let mut mark = vec![0u32; mesh.vertices.len()];
    let mut stamp = 0;
    let mut out: Vec<(u32, bool)> = Vec::new();
    while let Some(v) = work.pop() {
        queued[v as usize] = false;
        incident[v as usize].retain(|&t| alive[t as usize]);
        let tris = std::mem::take(&mut incident[v as usize]);
        if tris.is_empty() {
            continue;
        }
        stamp += 2;
        for &t in tris.iter().rev() {
            let (m, o) = after(mesh.triangles[t as usize], v);
            first[o[(m + 2) % 3] as usize] = (stamp, t);
        }
        // The edge from v to the next vertex of each triangle, and if the 2 triangles on it are in different planes.
        out.clear();
        for &t in &tris {
            let (k, tri) = after(mesh.triangles[t as usize], v);
            let w = tri[(k + 1) % 3];
            let (st, s) = first[w as usize];
            if st != stamp {
                break;
            }
            out.push((w, plane_of[s as usize] != plane_of[t as usize]));
        }
        let fan = out.len() == tris.len();
        let crease = out.iter().filter(|e| e.1).count();
        let plane = |t: &u32| plane_of[*t as usize];
        let p0 = plane(&tris[0]);
        let kinds = match tris.iter().map(plane).find(|&p| p != p0) {
            None => 1,
            Some(p1) if tris.iter().map(plane).all(|p| p == p0 || p == p1) => 2,
            _ => 3,
        };
        let mut done = false;
        if fan && (kinds == 1 && crease == 0 || kinds == 2 && crease == 2) {
            for &(u, on_crease) in &out {
                if kinds == 2 && !on_crease {
                    continue;
                }
                stamp += 2;
                for &t in &incident[u as usize] {
                    if alive[t as usize] {
                        for y in mesh.triangles[t as usize] {
                            mark[y as usize] = stamp;
                        }
                    }
                }
                let mut common = 0;
                for &(w, _) in &out {
                    if w != u && mark[w as usize] == stamp {
                        mark[w as usize] = stamp + 1;
                        common += 1;
                    }
                }
                if common != 2 {
                    continue;
                }
                let ok = tris.iter().all(|&t| {
                    let tri = mesh.triangles[t as usize];
                    let new = tri.map(|x| if x == v { u } else { x });
                    tri.contains(&u)
                        || area(&mesh.vertices, new, plane_of[t as usize]) * sense[t as usize] > 0.0
                            && !sliver(new.map(|x| mesh.vertices[x as usize]))
                });
                if !ok {
                    continue;
                }
                for &t in &tris {
                    let tri = &mut mesh.triangles[t as usize];
                    if tri.contains(&u) {
                        alive[t as usize] = false;
                    } else {
                        tri.iter_mut().filter(|x| **x == v).for_each(|x| *x = u);
                        incident[u as usize].push(t);
                    }
                }
                for &(w, _) in &out {
                    if !queued[w as usize] {
                        queued[w as usize] = true;
                        work.push(w);
                    }
                }
                done = true;
                break;
            }
        }
        if !done {
            incident[v as usize] = tris;
        }
    }
    retain(mesh, plane_of, |i| alive[i])
}
