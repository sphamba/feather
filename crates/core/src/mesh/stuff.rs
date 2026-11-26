//! Isosurface stuffing stencils (Labelle and Shewchuk 2007, section 3.3).
//!
//! The filled region of a background tet is the polytope spanned by its nonnegative vertices and
//! its cut points. Each tet face is clipped to a triangle or a quad, and each quad is split
//! by the paper's diagonal rules, which only use data of that face, so adjacent tets agree.
//! The polytope is then coned from an apex on the cut surface whose incident quads all have
//! their diagonal through it. Given the face diagonals, the polytope has one triangulation
//! without new vertices, so the result equals the stencils of figure 3. The cones over the
//! faces that contain the apex are flat in every configuration, and only these are dropped.

use super::lattice::Lattice;
use super::{Lock, Point};
use crate::geometry::Geometry;
use crate::geometry::bvh::Bvh;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    Neg,
    Zero,
    Pos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Node {
    Lattice(u32),
    /// The cut point on lattice edge `(i, j)`, with `i < j`.
    Cut(u32, u32),
}

/// One background tet. A BCC tet is `[a, b, c, d]`, with black edges `(a, b)` and `(c, d)`.
/// `black[k]` is true if vertex `k` is on the cubical lattice, false if on the shifted one.
pub struct BccTet {
    pub ids: [u32; 4],
    pub signs: [Sign; 4],
    pub black: [bool; 4],
    pub pos: [Point; 4],
}

/// Local node: `(k, k)` is vertex `k`, `(k, l)` with `k < l` is the cut point on edge `k l`.
type Loc = (usize, usize);

fn edge(k: usize, l: usize) -> Loc {
    (k.min(l), k.max(l))
}

pub fn volume(p: [Point; 4]) -> f64 {
    let d = |i: usize| [0, 1, 2].map(|k| p[i][k] - p[0][k]);
    let (a, b, c) = (d(1), d(2), d(3));
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
        + a[2] * (b[0] * c[1] - b[1] * c[0])
}

/// The cut point that the chosen diagonal of quad face `(p, q, r)` touches (`p`, `q` positive,
/// `r` negative).
fn diagonal_cut(t: &BccTet, mut p: usize, mut q: usize, r: usize, graded: bool) -> Loc {
    if graded && t.ids[p] > t.ids[q] {
        std::mem::swap(&mut p, &mut q);
    }
    let bk = t.black;
    if bk[p] == bk[r] {
        return edge(p, r);
    }
    if bk[q] == bk[r] {
        return edge(q, r);
    }
    // Parity Rule with a = p, c = cut on (q, r). Comparing a with r equals comparing a with c.
    let odd = (0..3).filter(|&k| t.pos[p][k] > t.pos[r][k]).count() % 2 == 1;
    if odd == bk[p] { edge(q, r) } else { edge(p, r) }
}

/// Output tets, positively oriented, given cut point positions from `cut(i, j)`.
pub fn stencil(t: &BccTet, cut: impl Fn(u32, u32) -> Point) -> Vec<[Node; 4]> {
    stencil_mode(t, cut, false)
}

fn stencil_mode(t: &BccTet, cut: impl Fn(u32, u32) -> Point, graded: bool) -> Vec<[Node; 4]> {
    use Sign::*;
    let s = t.signs;
    if !s.contains(&Pos) {
        return vec![];
    }
    let cuts = |k: usize, l: usize| matches!((s[k], s[l]), (Pos, Neg) | (Neg, Pos));
    let mut out: Vec<[Loc; 4]> = vec![];
    if !s.contains(&Neg) {
        out.push([(0, 0), (1, 1), (2, 2), (3, 3)]);
    } else {
        // (omitted vertex, clipped polygon, cut point of the chosen diagonal if a quad)
        let faces: Vec<(usize, Vec<Loc>, Option<Loc>)> = (0..4)
            .map(|o| {
                let f: Vec<usize> = (0..4).filter(|&k| k != o).collect();
                let mut poly = vec![];
                for i in 0..3 {
                    let (u, w) = (f[i], f[(i + 1) % 3]);
                    if s[u] != Neg {
                        poly.push((u, u));
                    }
                    if cuts(u, w) {
                        poly.push(edge(u, w));
                    }
                }
                let diag = (poly.len() == 4).then(|| {
                    let r = *f.iter().find(|&&k| s[k] == Neg).unwrap();
                    let pq: Vec<usize> = f.iter().copied().filter(|&k| k != r).collect();
                    diagonal_cut(t, pq[0], pq[1], r, graded)
                });
                (o, poly, diag)
            })
            .collect();
        let surface = (0..4).filter(|&k| s[k] == Zero).map(|k| (k, k)).chain(
            (0..4).flat_map(|k| (k + 1..4).filter(move |&l| cuts(k, l)).map(move |l| (k, l))),
        );
        let apex = surface
            .clone()
            .find(|v| {
                faces
                    .iter()
                    .all(|(_, poly, d)| d.is_none_or(|d| d == *v || !poly.contains(v)))
            })
            .expect("background tet always has a valid apex");
        for (o, poly, d) in &faces {
            if apex.0 != *o && apex.1 != *o || poly.len() < 3 {
                continue;
            }
            let i = d.map_or(0, |d| poly.iter().position(|&v| v == d).unwrap());
            let n = poly.len();
            for j in 1..n - 1 {
                out.push([apex, poly[i], poly[(i + j) % n], poly[(i + j + 1) % n]]);
            }
        }
    }
    let node = |(k, l): Loc| {
        if k == l {
            Node::Lattice(t.ids[k])
        } else {
            let (i, j) = (t.ids[k].min(t.ids[l]), t.ids[k].max(t.ids[l]));
            Node::Cut(i, j)
        }
    };
    let at = |n: Node| match n {
        Node::Lattice(i) => t.pos[t.ids.iter().position(|&x| x == i).unwrap()],
        Node::Cut(i, j) => cut(i, j),
    };
    out.into_iter()
        .map(|tet| {
            let mut n = tet.map(node);
            if volume(n.map(at)) < 0.0 {
                n.swap(2, 3);
            }
            n
        })
        .collect()
}

pub struct Stuffed {
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    /// Positively oriented.
    pub tets: Vec<[u32; 4]>,
    /// Positions where the lattice is too coarse (edge cut more than once, or a cut on a lattice
    /// edge that lies in an STL face); stage 3 refines there.
    pub conflicts: Vec<Point>,
    pub non_bcc_conflicts: usize,
    /// Output node of each lattice point, `u32::MAX` if unused.
    pub lattice_node: Vec<u32>,
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    [0, 1, 2].map(|k| a[k] + t * (b[k] - a[k]))
}

fn dist(a: Point, b: Point) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

/// Stage 6. `locked`: lattice points already moved onto features by stage 5:
/// (lattice index, new position, lock). They get the sign 0 and never move.
/// An edge cut more than once uses the hit nearest its positive end. An edge with opposite signs
/// but no hit (it grazes or lies in a face) uses the linear interpolation of the distances.
/// Both cases push a conflict at the edge midpoint. A tet with a zero or negative volume is
/// dropped and pushes a conflict at its centroid. A tet with 4 zero vertices is kept only if it
/// touches a locked point and its centroid is inside: it fills the wedge at a convex feature edge.
pub fn stuff(
    lattice: &Lattice,
    geometry: &Geometry,
    bvh: &Bvh,
    locked: &[(u32, Point, Lock)],
    alpha_long: f64,
    alpha_short: f64,
    graded_surface: bool,
) -> Stuffed {
    let mesh = &geometry.mesh;
    let face = |t: u32| geometry.triangle_face[t as usize];
    let mut pos = lattice.points.clone();
    let mut lock: Vec<Option<Lock>> = vec![None; pos.len()];
    let mut fixed = vec![false; pos.len()];
    for &(i, p, l) in locked {
        pos[i as usize] = p;
        lock[i as usize] = Some(l);
        fixed[i as usize] = true;
    }
    let mut dist_to = vec![0.0; pos.len()];
    let mut sign: Vec<Sign> = (0..pos.len())
        .map(|i| {
            if fixed[i] {
                return Sign::Zero;
            }
            let d = bvh.signed_distance(mesh, pos[i]);
            dist_to[i] = d;
            if d == 0.0 {
                lock[i] = Some(Lock::Face(face(bvh.closest(mesh, pos[i]).2)));
            }
            match d {
                _ if d > 0.0 => Sign::Pos,
                _ if d < 0.0 => Sign::Neg,
                _ => Sign::Zero,
            }
        })
        .collect();
    let mut conflicts = vec![];
    let mut non_bcc_conflicts = 0;
    let mut cut: Vec<Option<(Point, u32)>> = lattice
        .edges
        .iter()
        .map(|&[i, j]| {
            let (i, j) = (i as usize, j as usize);
            let (p, n) = match (sign[i], sign[j]) {
                (Sign::Pos, Sign::Neg) => (i, j),
                (Sign::Neg, Sign::Pos) => (j, i),
                _ => return None,
            };
            let (a, b) = (pos[p], pos[n]);
            let hits = bvh.segment_hits(mesh, a, b);
            if hits.len() != 1 {
                conflicts.push(lerp(a, b, 0.5));
            }
            Some(match hits.first() {
                Some(&(t, tri)) => (lerp(a, b, t), face(tri)),
                None => {
                    let q = lerp(a, b, dist_to[p] / (dist_to[p] - dist_to[n]));
                    (q, face(bvh.closest(mesh, q).2))
                }
            })
        })
        .collect();
    let eid = |i: u32, j: u32| lattice.edges.binary_search(&[i.min(j), i.max(j)]).unwrap();
    // A Pos vertex of a tet with two locked vertices anchors the feature chain edge between
    // them: warping it would drop that edge from the mesh. Other points warp normally, so the
    // cut points near them are still removed. Slivers that survive near a locked anchor are
    // caught by verification (docs/mesh_octree.md section 15).
    let mut anchor = vec![false; pos.len()];
    for t in &lattice.tets {
        if t.iter().filter(|&&i| fixed[i as usize]).count() >= 2 {
            for &i in t {
                anchor[i as usize] |= sign[i as usize] == Sign::Pos;
            }
        }
    }
    for (v, nb) in lattice.neighbors().iter().enumerate() {
        if sign[v] == Sign::Zero || anchor[v] {
            continue;
        }
        let best = nb
            .iter()
            .filter_map(|&w| {
                let (c, f) = cut[eid(v as u32, w)]?;
                let w = w as usize;
                let alpha = if lattice.black[v] == lattice.black[w] {
                    alpha_long
                } else {
                    alpha_short
                };
                let d = dist(c, pos[v]);
                (d < alpha * dist(pos[v], pos[w])).then_some((d, c, f))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, c, f)) = best {
            pos[v] = c;
            sign[v] = Sign::Zero;
            lock[v] = Some(Lock::Face(f));
            for &w in nb {
                cut[eid(v as u32, w)] = None;
            }
        }
    }
    let at = |n: Node| match n {
        Node::Lattice(i) => pos[i as usize],
        Node::Cut(i, j) => cut[eid(i, j)].unwrap().0,
    };
    let mut tets: Vec<[Node; 4]> = vec![];
    for (t, &bcc) in lattice.tets.iter().zip(&lattice.bcc) {
        let s = t.map(|i| sign[i as usize]);
        if s == [Sign::Zero; 4] {
            if t.iter().any(|&i| fixed[i as usize])
                && bvh.signed_distance(mesh, centroid(t.map(|i| pos[i as usize]))) > 0.0
            {
                tets.push(t.map(Node::Lattice));
            }
        } else if bcc || graded_surface {
            let b = BccTet {
                ids: *t,
                signs: s,
                black: t.map(|i| lattice.black[i as usize]),
                pos: t.map(|i| pos[i as usize]),
            };
            tets.extend(stencil_mode(&b, |i, j| at(Node::Cut(i, j)), graded_surface));
        } else if s.contains(&Sign::Pos) && s.contains(&Sign::Neg) {
            conflicts.push(centroid(t.map(|i| pos[i as usize])));
            non_bcc_conflicts += 1;
        } else if s.contains(&Sign::Pos) {
            tets.push(t.map(Node::Lattice));
        }
    }
    tets.retain(|t| {
        let p = t.map(at);
        let scale2 = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
            .into_iter()
            .map(|(i, j)| (0..3).map(|k| (p[i][k] - p[j][k]).powi(2)).sum::<f64>())
            .fold(0.0, f64::max);
        let ok = volume(p) > 64.0 * f64::EPSILON * scale2.sqrt().powi(3);
        if !ok {
            conflicts.push(centroid(p));
        }
        ok
    });
    let (mut nodes, mut locks) = (vec![], vec![]);
    let mut lid = vec![u32::MAX; pos.len()];
    let mut cid = vec![u32::MAX; lattice.edges.len()];
    for t in &tets {
        for &n in t {
            match n {
                Node::Lattice(i) => lid[i as usize] = 0,
                Node::Cut(i, j) => cid[eid(i, j)] = 0,
            }
        }
    }
    for (i, id) in lid.iter_mut().enumerate().filter(|(_, id)| **id == 0) {
        *id = nodes.len() as u32;
        nodes.push(pos[i]);
        locks.push(lock[i].unwrap_or(Lock::Free));
    }
    for (e, id) in cid.iter_mut().enumerate().filter(|(_, id)| **id == 0) {
        let (p, f) = cut[e].unwrap();
        *id = nodes.len() as u32;
        nodes.push(p);
        locks.push(Lock::Face(f));
    }
    let tets = tets
        .iter()
        .map(|t| {
            t.map(|n| match n {
                Node::Lattice(i) => lid[i as usize],
                Node::Cut(i, j) => cid[eid(i, j)],
            })
        })
        .collect();
    Stuffed {
        nodes,
        locks,
        tets,
        conflicts,
        non_bcc_conflicts,
        lattice_node: lid,
    }
}

fn centroid(p: [Point; 4]) -> Point {
    [0, 1, 2].map(|k| p.iter().map(|q| q[k]).sum::<f64>() / 4.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    struct Rng(u64);
    impl Rng {
        fn f(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        fn frac(&mut self) -> f64 {
            0.05 + 0.9 * self.f()
        }
    }

    const SIGNS: [Sign; 3] = [Sign::Neg, Sign::Zero, Sign::Pos];

    fn lerp(a: Point, b: Point, f: f64) -> Point {
        [0, 1, 2].map(|k| a[k] + f * (b[k] - a[k]))
    }

    fn rank(n: Node) -> (u32, u32) {
        match n {
            Node::Lattice(i) => (i, i),
            Node::Cut(i, j) => (i, j),
        }
    }

    fn support(n: Node) -> Vec<u32> {
        match n {
            Node::Lattice(i) => vec![i],
            Node::Cut(i, j) => vec![i, j],
        }
    }

    /// Checks positive volumes, no negative vertex, and that each face is either shared by
    /// two tets with opposite orientations or is a boundary face accepted by `boundary`.
    /// Returns the total volume.
    fn check(
        tets: &[[Node; 4]],
        at: impl Fn(Node) -> Point,
        sign: impl Fn(u32) -> Sign,
        boundary: impl Fn(&[Node; 3]) -> bool,
    ) -> f64 {
        let mut faces: HashMap<[Node; 3], Vec<bool>> = HashMap::new();
        let mut total = 0.0;
        for t in tets {
            let v = volume(t.map(&at));
            assert!(v > 1e-9, "{t:?} {v}");
            total += v;
            for n in t {
                if let Node::Lattice(i) = n {
                    assert_ne!(sign(*i), Sign::Neg);
                }
            }
            for f in [[1, 2, 3], [0, 3, 2], [0, 1, 3], [0, 2, 1]] {
                let mut key = f.map(|k| t[k]);
                let mut flip = false;
                for (i, j) in [(0, 1), (1, 2), (0, 1)] {
                    if rank(key[i]) > rank(key[j]) {
                        key.swap(i, j);
                        flip = !flip;
                    }
                }
                faces.entry(key).or_default().push(flip);
            }
        }
        for (f, o) in &faces {
            match o.as_slice() {
                [a, b] => assert_ne!(a, b, "{f:?}"),
                [_] => assert!(boundary(f), "{f:?}"),
                _ => panic!("{f:?} {o:?}"),
            }
        }
        total
    }

    fn on_cut_surface(f: &[Node; 3], sign: impl Fn(u32) -> Sign) -> bool {
        f.iter().all(|n| match n {
            Node::Lattice(i) => sign(*i) == Sign::Zero,
            Node::Cut(..) => true,
        })
    }

    #[test]
    fn graded_diagonal_uses_global_ids() {
        let t = BccTet {
            ids: [2, 1, 0, 3],
            signs: [Sign::Pos, Sign::Pos, Sign::Neg, Sign::Zero],
            black: [true; 4],
            pos: [
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.5, 0.5, 0.5],
                [0.5, -0.5, 0.5],
            ],
        };
        assert_eq!(diagonal_cut(&t, 0, 1, 2, true), edge(1, 2));
        assert_eq!(
            diagonal_cut(&t, 0, 1, 2, true),
            diagonal_cut(&t, 1, 0, 2, true)
        );
        assert_ne!(
            diagonal_cut(&t, 0, 1, 2, false),
            diagonal_cut(&t, 0, 1, 2, true)
        );
    }

    #[test]
    fn all_sign_cases() {
        let pos = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.5, 0.5, 0.5],
            [0.5, -0.5, 0.5],
        ];
        let tet_vol = volume(pos).abs();
        let modes = [
            ([true, true, false, false], false),
            ([true, true, false, false], true),
            ([true, true, true, false], true),
            ([true, false, false, false], true),
            ([true, false, true, false], true),
            ([false, false, false, false], true),
        ];
        let mut rng = Rng(7);
        for trial in 0..50 {
            let mut frac = [[0.5; 4]; 4];
            if trial > 0 {
                frac = frac.map(|r| r.map(|_| rng.frac()));
            }
            let cut = |i: u32, j: u32| {
                lerp(
                    pos[i as usize],
                    pos[j as usize],
                    frac[i as usize][j as usize],
                )
            };
            let at = |n: Node| match n {
                Node::Lattice(i) => pos[i as usize],
                Node::Cut(i, j) => cut(i, j),
            };
            let run = |signs: [Sign; 4], black: [bool; 4], graded: bool| {
                let t = BccTet {
                    ids: [0, 1, 2, 3],
                    signs,
                    black,
                    pos,
                };
                let out = stencil_mode(&t, cut, graded);
                let face = |f: &[Node; 3]| {
                    let s: HashSet<u32> = f.iter().flat_map(|&n| support(n)).collect();
                    s.len() == 3 || on_cut_surface(f, |i| signs[i as usize])
                };
                let v = check(&out, at, |i| signs[i as usize], face);
                if !signs.contains(&Sign::Neg) && signs.contains(&Sign::Pos) {
                    assert!((v - tet_vol).abs() < 1e-12);
                }
                (out.len(), v)
            };
            for code in 0..81 {
                let signs: [Sign; 4] = [0, 1, 2, 3].map(|k| SIGNS[code / 3usize.pow(k) % 3]);
                for (black, graded) in modes {
                    let flip = signs.map(|s| SIGNS[2 - s as usize]);
                    let ((n, v), (_, w)) = (run(signs, black, graded), run(flip, black, graded));
                    let count = |x: Sign| signs.iter().filter(|&&s| s == x).count();
                    let expect = match (count(Sign::Pos), count(Sign::Zero), count(Sign::Neg)) {
                        (0, ..) => 0,
                        (_, _, 0) | (1, ..) => 1,
                        (2, 1, _) => 2,
                        _ => 3,
                    };
                    assert_eq!(n, expect, "{signs:?} {black:?}");
                    let ncuts = (0..4)
                        .flat_map(|k| (k + 1..4).map(move |l| (k, l)))
                        .filter(|&(k, l)| {
                            signs[k] != Sign::Zero && signs[l] != Sign::Zero && signs[k] != signs[l]
                        })
                        .count();
                    if signs != [Sign::Zero; 4] && (trial == 0 || ncuts < 4) {
                        assert!((v + w - tet_vol).abs() < 1e-12, "{signs:?} {v} {w}");
                    }
                }
            }
        }
    }

    #[test]
    fn lattice_conforms() {
        const N: usize = 4;
        let nb = (N + 1).pow(3);
        let id = |i: usize, j: usize, k: usize, red: bool| {
            if red {
                nb + (i * N + j) * N + k
            } else {
                (i * (N + 1) + j) * (N + 1) + k
            }
        };
        let mut pts = vec![[0.0; 3]; nb + N.pow(3)];
        let mut black = vec![false; pts.len()];
        for i in 0..=N {
            for j in 0..=N {
                for k in 0..=N {
                    pts[id(i, j, k, false)] = [i as f64, j as f64, k as f64];
                    black[id(i, j, k, false)] = true;
                    if i < N && j < N && k < N {
                        pts[id(i, j, k, true)] = [i as f64 + 0.5, j as f64 + 0.5, k as f64 + 0.5];
                    }
                }
            }
        }
        let mut bg: Vec<[usize; 4]> = vec![];
        for c in 0..N.pow(3) {
            let c1 = [c / (N * N), c / N % N, c % N];
            for ax in 0..3 {
                if c1[ax] + 1 == N {
                    continue;
                }
                let mut c2 = c1;
                c2[ax] += 1;
                let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
                let corner = |du: usize, dv: usize| {
                    let mut p = c2;
                    p[u] += du;
                    p[v] += dv;
                    id(p[0], p[1], p[2], false)
                };
                let sq = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)];
                for e in 0..4 {
                    bg.push([
                        sq[e],
                        sq[(e + 1) % 4],
                        id(c1[0], c1[1], c1[2], true),
                        id(c2[0], c2[1], c2[2], true),
                    ]);
                }
            }
        }
        let mut bg_faces: HashMap<[usize; 3], u32> = HashMap::new();
        for t in &bg {
            for o in 0..4 {
                let mut f: Vec<usize> = (0..4).filter(|&k| k != o).map(|k| t[k]).collect();
                f.sort();
                *bg_faces.entry([f[0], f[1], f[2]]).or_default() += 1;
            }
        }
        assert!(bg_faces.values().all(|&c| c <= 2));
        let hull: HashSet<[u32; 3]> = bg_faces
            .iter()
            .filter(|e| *e.1 == 1)
            .map(|(f, _)| f.map(|i| i as u32))
            .collect();

        let mut rng = Rng(42);
        let mut filled = 0;
        for seed in 0..600 {
            let mode = seed % 3;
            let (c, r) = ([0; 3].map(|_| 1.0 + 2.0 * rng.f()), 0.8 + 1.7 * rng.f());
            let nrm = [0; 3].map(|_| rng.f() - 0.5);
            let signs: Vec<Sign> = pts
                .iter()
                .map(|p| {
                    let x = rng.f();
                    if mode == 2 {
                        return SIGNS[(3.0 * x) as usize];
                    }
                    if x < 0.15 {
                        return Sign::Zero;
                    }
                    let d = [0, 1, 2].map(|k| p[k] - c[k]);
                    let f = if mode == 0 {
                        (0..3).map(|k| d[k] * nrm[k]).sum::<f64>()
                    } else {
                        r * r - (0..3).map(|k| d[k] * d[k]).sum::<f64>()
                    };
                    if f > 0.0 { Sign::Pos } else { Sign::Neg }
                })
                .collect();
            let mut frac: HashMap<(u32, u32), f64> = HashMap::new();
            for t in &bg {
                for k in 0..4 {
                    for l in k + 1..4 {
                        let e = (t[k].min(t[l]) as u32, t[k].max(t[l]) as u32);
                        frac.entry(e).or_insert_with(|| rng.frac());
                    }
                }
            }
            let cut = |i: u32, j: u32| lerp(pts[i as usize], pts[j as usize], frac[&(i, j)]);
            let mut out = vec![];
            for t in &bg {
                let tet = BccTet {
                    ids: t.map(|i| i as u32),
                    signs: t.map(|i| signs[i]),
                    black: t.map(|i| black[i]),
                    pos: t.map(|i| pts[i]),
                };
                out.extend(stencil(&tet, cut));
            }
            filled += out.len();
            let sign = |i: u32| signs[i as usize];
            let at = |n: Node| match n {
                Node::Lattice(i) => pts[i as usize],
                Node::Cut(i, j) => cut(i, j),
            };
            check(&out, at, sign, |f| {
                let mut s: Vec<u32> = f.iter().flat_map(|&n| support(n)).collect();
                s.sort();
                s.dedup();
                on_cut_surface(f, sign) || s.len() == 3 && hull.contains(&[s[0], s[1], s[2]])
            });
        }
        assert!(filled > 0);
    }
}
