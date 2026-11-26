use super::Point;
use super::octree::{Octree, corner};
use std::collections::{HashMap, HashSet};

/// Background grid of Labelle and Shewchuk (2007), figure 10. It fills the root cube: a leaf face on
/// the root boundary gets a point at its center and is treated as a face with a center vertex.
/// A BCC tet is stored as `[a, b, c, d]`: `(a, b)` is its black edge between cube corners and
/// `(c, d)` its black edge between cube centers, with `c` and `d` swapped if needed for a
/// positive orientation.
pub struct Lattice {
    pub points: Vec<Point>,
    pub black: Vec<bool>,
    pub width: Vec<f64>,
    pub edges: Vec<[u32; 2]>,
    pub tets: Vec<[u32; 4]>,
    pub bcc: Vec<bool>,
}

impl Lattice {
    pub fn new(octree: &Octree) -> Self {
        let leaves: Vec<_> = octree.leaf_keys().collect();
        let mut keys: Vec<([i64; 3], i64, bool)> = Vec::new();
        for &(l, q) in &leaves {
            let s = octree.size(l);
            keys.push((q.map(|v| v + s / 2), s, false));
            keys.extend((0..8).map(|i| (corner(q, s, i), s, true)));
            for (a, t) in (0..3).flat_map(|a| [(a, 0), (a, s)]) {
                let mut d = q.map(|v| v + s / 2);
                d[a] = q[a] + t;
                if d[a] == 0 || d[a] == octree.size(0) {
                    keys.push((d, s, true));
                }
            }
        }
        keys.sort_unstable();
        keys.dedup_by_key(|k| k.0);
        let index: HashMap<[i64; 3], u32> = keys
            .iter()
            .enumerate()
            .map(|(i, k)| (k.0, i as u32))
            .collect();
        let id = |p: [i64; 3]| index.get(&p).copied();
        let vol = |v: [u32; 4]| {
            let [a, b, c, d] = v.map(|i| keys[i as usize].0);
            let e = |p: [i64; 3]| std::array::from_fn::<i128, 3, _>(|i| (p[i] - a[i]) as i128);
            let (b, c, d) = (e(b), e(c), e(d));
            b[0] * (c[1] * d[2] - c[2] * d[1])
                + b[1] * (c[2] * d[0] - c[0] * d[2])
                + b[2] * (c[0] * d[1] - c[1] * d[0])
        };
        let (mut tets, mut bcc, mut seen) = (Vec::new(), Vec::new(), HashSet::new());
        let mut push = |mut v: [u32; 4], is_bcc: bool| {
            if is_bcc {
                v = [
                    v[0].min(v[1]),
                    v[0].max(v[1]),
                    v[2].min(v[3]),
                    v[2].max(v[3]),
                ];
            }
            if vol(v) < 0 {
                v.swap(2, 3);
            }
            let mut k = v;
            k.sort_unstable();
            if seen.insert(k) {
                tets.push(v);
                bcc.push(is_bcc);
            }
        };
        for &(l, q) in &leaves {
            let (s, h) = (octree.size(l), octree.size(l) / 2);
            let c = q.map(|v| v + h);
            let b = q.map(|v| (v / s) & 1);
            for a in 0..3 {
                let (u, w) = ((a + 1) % 3, (a + 2) % 3);
                for side in [-1, 1] {
                    let at = |du: i64, dw: i64| {
                        let mut p = c;
                        p[a] += side * h;
                        p[u] += du;
                        p[w] += dw;
                        p
                    };
                    let mut n = q;
                    n[a] += side * s;
                    let mut c2 = c;
                    c2[a] += side * s;
                    let ids = |p: [i64; 3]| id(p).unwrap();
                    let ci = ids(c);
                    let edges = [(h, 0), (-h, 0), (0, h), (0, -h)].map(|(du, dw)| {
                        let ends = if du != 0 {
                            [(du, h), (du, -h)]
                        } else {
                            [(h, dw), (-h, dw)]
                        };
                        (id(at(du, dw)), ends.map(|(x, y)| ids(at(x, y))))
                    });
                    if let Some(d) = id(at(0, 0)) {
                        for (m, [p0, p1]) in edges {
                            match m {
                                None => push([p0, p1, d, ci], false),
                                Some(m) => {
                                    for p in [p0, p1] {
                                        push([p, m, d, ci], false);
                                    }
                                }
                            }
                        }
                    } else if octree.nodes.contains(&(l, n)) {
                        let c2 = ids(c2);
                        for (m, [p0, p1]) in edges {
                            match m {
                                None => push([p0, p1, ci, c2], true),
                                Some(m) => {
                                    for p in [p0, p1] {
                                        push([p, m, ci, c2], false);
                                    }
                                }
                            }
                        }
                    } else {
                        let flip = (side + 1) / 2 != b[a];
                        let off = |x: usize| if (b[x] == 1) != flip { h } else { -h };
                        let (su, sw) = (off(u), off(w));
                        let (p0, p2) = (ids(at(su, sw)), ids(at(-su, -sw)));
                        push([ci, p0, p2, ids(at(su, -sw))], false);
                        push([ci, p0, p2, ids(at(-su, sw))], false);
                    }
                }
            }
        }
        let mut edges: Vec<[u32; 2]> = tets
            .iter()
            .flat_map(|t| {
                [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
                    .map(|(i, j)| [t[i].min(t[j]), t[i].max(t[j])])
            })
            .collect();
        edges.sort_unstable();
        edges.dedup();
        let unit = octree.unit();
        Lattice {
            points: keys.iter().map(|k| octree.point(k.0)).collect(),
            black: keys.iter().map(|k| k.2).collect(),
            width: keys.iter().map(|k| k.1 as f64 * unit).collect(),
            edges,
            tets,
            bcc,
        }
    }

    pub fn neighbors(&self) -> Vec<Vec<u32>> {
        let mut n = vec![Vec::new(); self.points.len()];
        for &[a, b] in &self.edges {
            n[a as usize].push(b);
            n[b as usize].push(a);
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(a: Point, b: Point) -> Point {
        std::array::from_fn(|i| a[i] - b[i])
    }
    fn cross(a: Point, b: Point) -> Point {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }
    fn dot(a: Point, b: Point) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn check(t: &Octree, m: &Lattice) {
        let p = |i: u32| m.points[i as usize];
        let mut total = 0.0;
        let mut faces: HashMap<[u32; 3], usize> = HashMap::new();
        for (k, v) in m.tets.iter().enumerate() {
            let [a, b, c, d] = v.map(p);
            let vol = dot(sub(b, a), cross(sub(c, a), sub(d, a))) / 6.0;
            assert!(vol > 0.0);
            total += vol;
            for skip in 0..4 {
                let mut f: Vec<u32> = (0..4).filter(|&i| i != skip).map(|i| v[i]).collect();
                f.sort_unstable();
                *faces.entry([f[0], f[1], f[2]]).or_default() += 1;
            }
            if m.bcc[k] {
                assert!(m.black[v[0] as usize] && m.black[v[1] as usize]);
                assert!(!m.black[v[2] as usize] && !m.black[v[3] as usize]);
            }
            for (i, j, x, y) in [
                (0, 1, 2, 3),
                (0, 2, 1, 3),
                (0, 3, 1, 2),
                (1, 2, 0, 3),
                (1, 3, 0, 2),
                (2, 3, 0, 1),
            ] {
                let e = sub(p(v[j]), p(v[i]));
                let n1 = cross(e, sub(p(v[x]), p(v[i])));
                let n2 = cross(e, sub(p(v[y]), p(v[i])));
                let deg = (dot(n1, n2) / (dot(n1, n1) * dot(n2, n2)).sqrt())
                    .acos()
                    .to_degrees();
                assert!(
                    [45.0, 60.0, 90.0, 120.0]
                        .iter()
                        .any(|&r: &f64| (deg - r).abs() < 1e-6),
                    "{deg}"
                );
            }
        }
        assert!((total - t.width.powi(3)).abs() < 1e-9 * t.width.powi(3));
        let on_root = |q: Point, a: usize| {
            let x = (q[a] - t.origin[a]) / t.width;
            x.abs() < 1e-12 || (x - 1.0).abs() < 1e-12
        };
        for (f, n) in faces {
            let boundary = (0..3).any(|a| f.iter().all(|&i| on_root(p(i), a)));
            assert_eq!(
                n,
                if boundary { 1 } else { 2 },
                "{:?}",
                f.map(|i| (p(i), m.width[i as usize], m.black[i as usize]))
            );
        }
        let nb = m.neighbors();
        assert_eq!(nb.iter().map(Vec::len).sum::<usize>(), 2 * m.edges.len());
    }

    #[test]
    fn uniform() {
        let t = Octree::build([-1.0, 0.0, 2.0], 2.0, 3, |_, w| w > 0.5, |_| 1.0);
        let m = Lattice::new(&t);
        check(&t, &m);
        assert_eq!(m.points.len(), 125 + 64 + 6 * 16);
        assert_eq!(m.bcc.iter().filter(|&&b| b).count(), 4 * 3 * 16 * 3);
        assert_eq!(m.bcc.iter().filter(|&&b| !b).count(), 4 * 6 * 16);
    }

    fn sphere() -> (Octree, Lattice, impl Fn(Point) -> f64) {
        let f = |p: Point| 0.3 - dot(sub(p, [0.51, 0.52, 0.49]), sub(p, [0.51, 0.52, 0.49])).sqrt();
        let t = Octree::build(
            [0.0; 3],
            1.0,
            5,
            |q, w| f(q.map(|v| v + w / 2.0)).abs() < w,
            f,
        );
        let m = Lattice::new(&t);
        (t, m, f)
    }

    #[test]
    fn graded_sphere() {
        let (t, m, f) = sphere();
        check(&t, &m);
        let widths: HashSet<u64> = m.width.iter().map(|w| w.to_bits()).collect();
        assert!(widths.len() >= 3);
        for (k, v) in m.tets.iter().enumerate() {
            let s = v.map(|i| f(m.points[i as usize]));
            if s.iter().any(|&x| x <= 0.0) && s.iter().any(|&x| x >= 0.0) {
                assert!(m.bcc[k], "{v:?} {s:?}");
            }
        }
    }

    #[test]
    fn deterministic() {
        let (_, a, _) = sphere();
        let (_, b, _) = sphere();
        assert_eq!(a.points, b.points);
        assert_eq!(a.tets, b.tets);
        assert_eq!(a.edges, b.edges);
    }
}
