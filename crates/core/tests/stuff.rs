use std::collections::HashMap;

use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::mesh::lattice::Lattice;
use feather_core::mesh::octree::Octree;
use feather_core::mesh::stuff::{Stuffed, stuff, volume};
use feather_core::mesh::{Lock, Point};
use feather_core::stl::{Mesh, parse};

const CUBE: &[u8] = include_bytes!("../../../assets/cube_ascii.stl");
const ALPHA: (f64, f64) = (0.24999, 0.41189);

fn sub(a: Point, b: Point) -> Point {
    [0, 1, 2].map(|k| a[k] - b[k])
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

fn icosphere(levels: u32) -> Mesh {
    let t = (1.0 + 5f64.sqrt()) / 2.0;
    let mut vertices: Vec<Point> = [
        [-1.0, t, 0.0],
        [1.0, t, 0.0],
        [-1.0, -t, 0.0],
        [1.0, -t, 0.0],
        [0.0, -1.0, t],
        [0.0, 1.0, t],
        [0.0, -1.0, -t],
        [0.0, 1.0, -t],
        [t, 0.0, -1.0],
        [t, 0.0, 1.0],
        [-t, 0.0, -1.0],
        [-t, 0.0, 1.0],
    ]
    .to_vec();
    let mut triangles: Vec<[u32; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    for _ in 0..levels {
        let mut mid = HashMap::new();
        let mut m = |a: u32, b: u32, v: &mut Vec<Point>| {
            *mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
                v.push([0, 1, 2].map(|k| (v[a as usize][k] + v[b as usize][k]) / 2.0));
                v.len() as u32 - 1
            })
        };
        triangles = triangles
            .iter()
            .flat_map(|&[a, b, c]| {
                let (x, y, z) = (
                    m(a, b, &mut vertices),
                    m(b, c, &mut vertices),
                    m(c, a, &mut vertices),
                );
                [[a, x, z], [x, b, y], [z, y, c], [x, y, z]]
            })
            .collect();
    }
    for v in &mut vertices {
        let n = dot(*v, *v).sqrt();
        *v = v.map(|x| x / n);
    }
    Mesh {
        vertices,
        triangles,
    }
}

fn run(
    geometry: &Geometry,
    bvh: &Bvh,
    locked: impl Fn(&Lattice) -> Vec<(u32, Point, Lock)>,
) -> Stuffed {
    run_mode(geometry, bvh, locked, false)
}

fn run_mode(
    geometry: &Geometry,
    bvh: &Bvh,
    locked: impl Fn(&Lattice) -> Vec<(u32, Point, Lock)>,
    graded: bool,
) -> Stuffed {
    let m = &geometry.mesh;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &m.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let width = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max) * 1.1;
    let origin = [0, 1, 2].map(|k| (lo[k] + hi[k] - width) / 2.0);
    let sd = |p: Point| bvh.signed_distance(m, p);
    let refine = |q: Point, w: f64| w > 0.1 && sd(q.map(|x| x + w / 2.0)).abs() < w;
    let octree = if graded {
        Octree::build_graded(origin, width, 6, 5, refine, |_, _| false, sd)
    } else {
        Octree::build(origin, width, 6, refine, sd)
    };
    let lattice = Lattice::new(&octree);
    stuff(
        &lattice,
        geometry,
        bvh,
        &locked(&lattice),
        ALPHA.0,
        ALPHA.1,
        graded,
    )
}

fn mesh_volume(m: &Mesh) -> f64 {
    m.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| m.vertices[i as usize]);
            dot(a, cross(b, c)) / 6.0
        })
        .sum()
}

/// Checks positive volumes and conformity. Returns (volume, boundary faces, dihedral range).
fn check(s: &Stuffed) -> (f64, Vec<[u32; 3]>, (f64, f64)) {
    let p = |i: u32| s.nodes[i as usize];
    let mut faces: HashMap<[u32; 3], Vec<bool>> = HashMap::new();
    let (mut total, mut lo, mut hi) = (0.0, 180.0f64, 0.0f64);
    for t in &s.tets {
        let v = volume(t.map(p)) / 6.0;
        assert!(v > 0.0, "{t:?}");
        total += v;
        for f in [[1, 2, 3], [0, 3, 2], [0, 1, 3], [0, 2, 1]] {
            let mut key = f.map(|k| t[k]);
            let mut flip = false;
            for (i, j) in [(0, 1), (1, 2), (0, 1)] {
                if key[i] > key[j] {
                    key.swap(i, j);
                    flip = !flip;
                }
            }
            faces.entry(key).or_default().push(flip);
        }
        for (i, j, k, l) in [
            (0, 1, 2, 3),
            (0, 2, 1, 3),
            (0, 3, 1, 2),
            (1, 2, 0, 3),
            (1, 3, 0, 2),
            (2, 3, 0, 1),
        ] {
            let e = sub(p(t[j]), p(t[i]));
            let n1 = cross(e, sub(p(t[k]), p(t[i])));
            let n2 = cross(e, sub(p(t[l]), p(t[i])));
            let deg = (dot(n1, n2) / (dot(n1, n1) * dot(n2, n2)).sqrt())
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees();
            lo = lo.min(deg);
            hi = hi.max(deg);
        }
    }
    let mut boundary = vec![];
    for (f, o) in faces {
        match o.as_slice() {
            [_] => boundary.push(f),
            [a, b] => assert_ne!(a, b, "{f:?}"),
            _ => panic!("{f:?} {o:?}"),
        }
    }
    (total, boundary, (lo, hi))
}

#[test]
fn sphere() {
    let geometry = Geometry::from_mesh(icosphere(4));
    assert_eq!(geometry.mesh.triangles.len(), 5120);
    let bvh = Bvh::new(&geometry.mesh);
    let s = run(&geometry, &bvh, |_| vec![]);
    assert!(s.conflicts.is_empty(), "{:?}", s.conflicts);
    let (v, boundary, (lo, hi)) = check(&s);
    let exact = mesh_volume(&geometry.mesh);
    println!(
        "sphere: {} tets, volume error {:.3}%, dihedral {lo:.4}..{hi:.4}",
        s.tets.len(),
        100.0 * (v - exact).abs() / exact
    );
    assert!((v - exact).abs() < 0.01 * exact);
    assert!(lo > 9.0 && hi < 162.0);
    for f in boundary {
        for i in f {
            assert!(bvh.closest(&geometry.mesh, s.nodes[i as usize]).0 < 1e-9);
        }
    }
}

#[test]
fn graded_sphere_conforms() {
    let geometry = Geometry::from_mesh(icosphere(2));
    let bvh = Bvh::new(&geometry.mesh);
    let s = run_mode(&geometry, &bvh, |_| vec![], true);
    check(&s);
}

#[test]
fn cube() {
    let geometry = Geometry::from_mesh(parse(CUBE).unwrap());
    let bvh = Bvh::new(&geometry.mesh);
    let corner = [1.0, 1.0, 1.0];
    let s = run(&geometry, &bvh, |_| vec![]);
    let (v, _, (lo, hi)) = check(&s);
    println!(
        "cube: {} tets, volume error {:.3}%, dihedral {lo:.4}..{hi:.4}",
        s.tets.len(),
        100.0 * (v - 8.0).abs() / 8.0
    );
    assert!((v - 8.0).abs() < 0.05 * 8.0);

    let s = run(&geometry, &bvh, |l| {
        let i = (0..l.points.len())
            .min_by(|&a, &b| {
                let d = |i: usize| dot(sub(l.points[i], corner), sub(l.points[i], corner));
                d(a).total_cmp(&d(b))
            })
            .unwrap();
        vec![(i as u32, corner, Lock::Corner(0))]
    });
    check(&s);
    assert!(
        s.nodes
            .iter()
            .zip(&s.locks)
            .any(|(p, l)| *p == corner && *l == Lock::Corner(0))
    );
}
