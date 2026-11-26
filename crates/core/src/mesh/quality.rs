use std::collections::{HashMap, HashSet};

use super::stuff::{Stuffed, volume};
use super::{Params, Point};
use crate::geometry::bvh::Bvh;
use crate::geometry::{cross, dot, sub};
use crate::stl::Mesh;

/// Interior dihedral angles in degrees, at the edges 01, 02, 03, 12, 13, 23.
pub fn dihedral_angles(p: [Point; 4]) -> [f64; 6] {
    [
        (0, 1, 2, 3),
        (0, 2, 1, 3),
        (0, 3, 1, 2),
        (1, 2, 0, 3),
        (1, 3, 0, 2),
        (2, 3, 0, 1),
    ]
    .map(|(i, j, k, l)| {
        let e = sub(p[j], p[i]);
        let (n1, n2) = (cross(e, sub(p[k], p[i])), cross(e, sub(p[l], p[i])));
        (dot(n1, n2) / (dot(n1, n1) * dot(n2, n2)).sqrt())
            .clamp(-1.0, 1.0)
            .acos()
            .to_degrees()
    })
}

pub struct Report {
    pub min_dihedral: f64,
    pub max_dihedral: f64,
    pub volume: f64,
}

pub fn report(nodes: &[Point], tets: &[[u32; 4]]) -> Report {
    let mut r = Report {
        min_dihedral: f64::INFINITY,
        max_dihedral: f64::NEG_INFINITY,
        volume: 0.0,
    };
    for t in tets {
        let p = t.map(|i| nodes[i as usize]);
        r.volume += volume(p) / 6.0;
        for a in dihedral_angles(p) {
            r.min_dihedral = r.min_dihedral.min(a);
            r.max_dihedral = r.max_dihedral.max(a);
        }
    }
    r
}

fn mean<const N: usize>(p: [Point; N]) -> Point {
    [0, 1, 2].map(|k| p.iter().map(|q| q[k]).sum::<f64>() / N as f64)
}

/// Stage 7 (docs/mesh.md section 10.1). `paths`: the lattice paths of the feature segments,
/// from `Warp::paths`. `width(p)`: local lattice width. Returns the conflict positions.
pub fn verify(
    s: &Stuffed,
    paths: &[Vec<(u32, Point)>],
    mesh: &Mesh,
    bvh: &Bvh,
    params: &Params,
    width: impl Fn(Point) -> f64,
) -> Vec<Point> {
    let mut conflicts = vec![];
    let mut edges = HashSet::new();
    let mut faces: HashMap<[u32; 3], u32> = HashMap::new();
    for t in &s.tets {
        for i in 0..4 {
            for j in i + 1..4 {
                edges.insert((t[i].min(t[j]), t[i].max(t[j])));
            }
            let mut f: [u32; 3] = std::array::from_fn(|k| t[(i + 1 + k) % 4]);
            f.sort_unstable();
            *faces.entry(f).or_default() += 1;
        }
    }
    for path in paths {
        for w in path.windows(2) {
            let [a, b] = [w[0].0, w[1].0].map(|i| s.lattice_node[i as usize]);
            if a == u32::MAX || b == u32::MAX || !edges.contains(&(a.min(b), a.max(b))) {
                conflicts.push(mean([w[0].1, w[1].1]));
            }
        }
    }
    for t in &s.tets {
        let p = t.map(|i| s.nodes[i as usize]);
        let min = dihedral_angles(p).into_iter().fold(f64::INFINITY, f64::min);
        if volume(p) <= 0.0 || min < params.theta_reject {
            conflicts.push(mean(p));
        }
        for i in 0..4 {
            let mut f: [u32; 3] = std::array::from_fn(|k| t[(i + 1 + k) % 4]);
            f.sort_unstable();
            let c = mean(f.map(|i| s.nodes[i as usize]));
            if faces[&f] == 1 && bvh.closest(mesh, c).0 > params.d_max * width(c) {
                conflicts.push(c);
            }
        }
    }
    conflicts
}
