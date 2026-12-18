use std::collections::HashMap;
use std::f64::consts::PI;

use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::geometry::infill::{Infill, MERGE, infill};
use feather_core::io::stl::Mesh;
use robust::{Coord, Coord3D, orient2d, orient3d};

const T: f64 = 0.8;
const W: f64 = 0.4;

type P = [f64; 3];

/// Closed surface of the union of the cells of a grid with the node coordinates `axes`.
fn cells(axes: [&[f64]; 3], filled: impl Fn([usize; 3]) -> bool) -> Mesh {
    let n = axes.map(|a| a.len() - 1);
    let full = |c: [isize; 3]| {
        (0..3).all(|k| c[k] >= 0 && (c[k] as usize) < n[k]) && filled(c.map(|x| x as usize))
    };
    let mut index = HashMap::new();
    let mut vertices = Vec::new();
    let mut node = |p: [usize; 3]| {
        *index.entry(p).or_insert_with(|| {
            vertices.push([axes[0][p[0]], axes[1][p[1]], axes[2][p[2]]]);
            vertices.len() as u32 - 1
        })
    };
    let mut triangles = Vec::new();
    for i in 0..n[0] {
        for j in 0..n[1] {
            for k in 0..n[2] {
                let c = [i, j, k];
                if !filled(c) {
                    continue;
                }
                for axis in 0..3 {
                    for dir in [-1isize, 1] {
                        let mut o = c.map(|x| x as isize);
                        o[axis] += dir;
                        if full(o) {
                            continue;
                        }
                        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                        let mut base = c;
                        base[axis] += usize::from(dir > 0);
                        let corner = |du: usize, dv: usize| {
                            let mut p = base;
                            p[u] += du;
                            p[v] += dv;
                            p
                        };
                        let mut q =
                            [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)].map(&mut node);
                        if dir < 0 {
                            q.reverse();
                        }
                        triangles.push([q[0], q[1], q[2]]);
                        triangles.push([q[0], q[2], q[3]]);
                    }
                }
            }
        }
    }
    Mesh {
        vertices,
        triangles,
    }
}

fn block(size: P) -> Mesh {
    cells([&[0.0, size[0]], &[0.0, size[1]], &[0.0, size[2]]], |_| {
        true
    })
}

/// Counterclockwise polygon in the xy plane, extruded from z = 0 to `h`.
fn extrude(poly: &[[f64; 2]], h: f64) -> Mesh {
    let n = poly.len() as u32;
    let mut vertices: Vec<P> = poly.iter().map(|p| [p[0], p[1], 0.0]).collect();
    vertices.extend(poly.iter().map(|p| [p[0], p[1], h]));
    let mut triangles = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        triangles.push([i, j, j + n]);
        triangles.push([i, j + n, i + n]);
    }
    let c = |i: usize| Coord {
        x: poly[i][0],
        y: poly[i][1],
    };
    let mut ring: Vec<usize> = (0..poly.len()).collect();
    while ring.len() > 3 {
        let m = ring.len();
        let ear = (0..m)
            .find(|&i| {
                let (a, b, d) = (ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]);
                orient2d(c(a), c(b), c(d)) > 0.0
                    && ring.iter().all(|&x| {
                        x == a
                            || x == b
                            || x == d
                            || !(orient2d(c(a), c(b), c(x)) >= 0.0
                                && orient2d(c(b), c(d), c(x)) >= 0.0
                                && orient2d(c(d), c(a), c(x)) >= 0.0)
                    })
            })
            .unwrap();
        let (a, b, d) = (ring[(ear + m - 1) % m], ring[ear], ring[(ear + 1) % m]);
        triangles.push([d as u32, b as u32, a as u32]);
        triangles.push([a as u32 + n, b as u32 + n, d as u32 + n]);
        ring.remove(ear);
    }
    let [a, b, d] = [ring[0], ring[1], ring[2]].map(|x| x as u32);
    triangles.push([d, b, a]);
    triangles.push([a + n, b + n, d + n]);
    Mesh {
        vertices,
        triangles,
    }
}

/// Regular `n`-gon of circumradius `r` at z = 0, closed by an apex at height `h` (cone) or by a
/// copy at height `h` (cylinder).
fn revolve(n: usize, r: f64, h: f64, cylinder: bool) -> Mesh {
    let ring = |z: f64| {
        (0..n).map(move |i| {
            let a = 2.0 * PI * i as f64 / n as f64;
            [r * a.cos(), r * a.sin(), z]
        })
    };
    let mut vertices: Vec<P> = vec![[0.0, 0.0, 0.0], [0.0, 0.0, h]];
    vertices.extend(ring(0.0));
    if cylinder {
        vertices.extend(ring(h));
    }
    let n32 = n as u32;
    let mut triangles = Vec::new();
    for i in 0..n32 {
        let (a, b) = (2 + i, 2 + (i + 1) % n32);
        triangles.push([0, b, a]);
        if cylinder {
            triangles.push([a, b, b + n32]);
            triangles.push([a, b + n32, a + n32]);
            triangles.push([1, a + n32, b + n32]);
        } else {
            triangles.push([a, b, 1]);
        }
    }
    Mesh {
        vertices,
        triangles,
    }
}

fn volume(mesh: &Mesh) -> f64 {
    mesh.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|v| mesh.vertices[v as usize]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

/// Connected triangle sets.
fn shells(mesh: &Mesh) -> usize {
    let mut parent: Vec<usize> = (0..mesh.vertices.len()).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for t in &mesh.triangles {
        for k in 0..3 {
            let (a, b) = (
                root(&mut parent, t[k] as usize),
                root(&mut parent, t[(k + 1) % 3] as usize),
            );
            parent[a] = b;
        }
    }
    let mut used: Vec<usize> = mesh
        .triangles
        .iter()
        .map(|t| root(&mut parent, t[0] as usize))
        .collect();
    used.sort_unstable();
    used.dedup();
    used.len()
}

fn coord(p: P) -> Coord3D<f64> {
    Coord3D {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

fn pierces(p: P, q: P, [a, b, c]: [P; 3]) -> bool {
    let side = |x| orient3d(coord(a), coord(b), coord(c), coord(x));
    let edge = |u, v| orient3d(coord(p), coord(q), coord(u), coord(v));
    let (sp, sq) = (side(p), side(q));
    let s = [edge(a, b), edge(b, c), edge(c, a)];
    (sp > 0.0 && sq < 0.0 || sp < 0.0 && sq > 0.0)
        && (s.iter().all(|&x| x > 0.0) || s.iter().all(|&x| x < 0.0))
}

/// Rule checks: closed, manifold, not self-intersecting, at `T` or more from the outer surface.
fn check(outer: &Mesh, solid: &Infill, t: f64) {
    let mesh = &solid.mesh;
    let mut directed: HashMap<(u32, u32), i32> = HashMap::new();
    for tri in &mesh.triangles {
        assert!(tri[0] != tri[1] && tri[1] != tri[2] && tri[2] != tri[0]);
        for k in 0..3 {
            *directed.entry((tri[k], tri[(k + 1) % 3])).or_default() += 1;
        }
    }
    for (&(a, b), &n) in &directed {
        assert_eq!(n, 1, "edge {a} {b} is used {n} times");
        assert_eq!(directed.get(&(b, a)), Some(&1), "edge {a} {b} is open");
    }
    let p = |v: u32| mesh.vertices[v as usize];
    let tris: Vec<[P; 3]> = mesh.triangles.iter().map(|t| t.map(p)).collect();
    let bounds: Vec<(P, P)> = tris
        .iter()
        .map(|t| {
            (
                [0, 1, 2].map(|k| t.iter().map(|x| x[k]).fold(f64::INFINITY, f64::min)),
                [0, 1, 2].map(|k| t.iter().map(|x| x[k]).fold(f64::NEG_INFINITY, f64::max)),
            )
        })
        .collect();
    let mut order: Vec<usize> = (0..tris.len()).collect();
    order.sort_by(|&a, &b| bounds[a].0[0].total_cmp(&bounds[b].0[0]));
    for (x, &i) in order.iter().enumerate() {
        for &j in &order[x + 1..] {
            if bounds[j].0[0] > bounds[i].1[0] {
                break;
            }
            if (0..3).any(|k| bounds[j].0[k] > bounds[i].1[k] || bounds[j].1[k] < bounds[i].0[k]) {
                continue;
            }
            let (ti, tj) = (mesh.triangles[i], mesh.triangles[j]);
            if ti.iter().any(|v| tj.contains(v)) {
                continue;
            }
            let cross = |a: [P; 3], b: [P; 3]| (0..3).any(|k| pierces(a[k], a[(k + 1) % 3], b));
            assert!(
                !cross(tris[i], tris[j]) && !cross(tris[j], tris[i]),
                "triangles {i} and {j} intersect"
            );
        }
    }
    let bvh = Bvh::new(outer);
    let tol = 1e-9 + MERGE * t;
    for tri in &tris {
        let mut samples = tri.to_vec();
        samples.push([0, 1, 2].map(|k| (tri[0][k] + tri[1][k] + tri[2][k]) / 3.0));
        for s in samples {
            let d = bvh.closest(outer, s).0;
            assert!(d >= t - tol, "point {s:?} at {d} from the outer surface");
            assert!(
                bvh.winding_number(outer, s) > 0.5,
                "point {s:?} outside the part"
            );
        }
    }
}

fn run(outer: Mesh) -> (Mesh, Infill) {
    let geometry = Geometry::from_mesh(outer.clone());
    let solid = infill(&geometry, T, W).unwrap();
    check(&outer, &solid, T);
    (outer, solid)
}

fn edges(solid: &Infill) -> usize {
    solid.geometry.as_ref().map_or(0, |g| g.edges.len())
}

fn assert_close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1e-12), "{a} != {b}");
}

#[test]
fn cube() {
    let (_, s) = run(block([10.0; 3]));
    assert_close(volume(&s.mesh), (10.0 - 2.0 * T).powi(3), 1e-9);
    assert_eq!(shells(&s.mesh), 1);
    assert_eq!(edges(&s), 12);
}

#[test]
fn cylinder() {
    let (n, r, h) = (48, 6.0, 10.0);
    let (_, s) = run(revolve(n, r, h, true));
    let apothem = r * (PI / n as f64).cos() - T;
    let area = n as f64 * apothem * apothem * (PI / n as f64).tan();
    assert_close(volume(&s.mesh), area * (h - 2.0 * T), 1e-9);
    assert_eq!(shells(&s.mesh), 1);
}

#[test]
fn l_bracket() {
    let poly = [
        [0.0, 0.0],
        [12.0, 0.0],
        [12.0, 4.0],
        [4.0, 4.0],
        [4.0, 12.0],
        [0.0, 12.0],
    ];
    let (_, s) = run(extrude(&poly, 8.0));
    let inner = (12.0 - 2.0 * T) * (4.0 - 2.0 * T) + (4.0 - 2.0 * T) * (8.0);
    assert_close(volume(&s.mesh), inner * (8.0 - 2.0 * T), 1e-9);
    assert_eq!(edges(&s), 18);
}

#[test]
fn box_with_hole() {
    let a: &[f64] = &[0.0, 4.0, 8.0, 12.0];
    let (_, s) = run(cells([a, a, &[0.0, 6.0]], |c| c != [1, 1, 0]));
    let ring = (12.0 - 2.0 * T).powi(2) - (4.0 + 2.0 * T).powi(2);
    assert_close(volume(&s.mesh), ring * (6.0 - 2.0 * T), 1e-9);
    assert_eq!(shells(&s.mesh), 1);
    assert_eq!(edges(&s), 24);
}

#[test]
fn box_cavity() {
    let a: &[f64] = &[0.0, 4.0, 8.0, 12.0];
    let (_, s) = run(cells([a, a, a], |c| c != [1, 1, 1]));
    let v = (12.0 - 2.0 * T).powi(3) - (4.0 + 2.0 * T).powi(3);
    assert_close(volume(&s.mesh), v, 1e-9);
    assert_eq!(shells(&s.mesh), 2);
    assert_eq!(edges(&s), 24);
}

/// Triangle profile with the tip angle `deg`, extruded.
fn knife(deg: f64) {
    let half = (deg / 2.0).to_radians();
    let (len, h) = (30.0, 6.0);
    let poly = [
        [0.0, 0.0],
        [len, -len * half.tan()],
        [len, len * half.tan()],
    ];
    let (_, s) = run(extrude(&poly, h));
    let side = len / half.cos();
    let base = 2.0 * len * half.tan();
    let area = len * base / 2.0;
    let r = 2.0 * area / (2.0 * side + base);
    let inner = area * ((r - T) / r).powi(2);
    assert_close(volume(&s.mesh), inner * (h - 2.0 * T), 1e-9);
    assert_eq!(edges(&s), 9);
}

#[test]
fn knife_10() {
    knife(10.0);
}

#[test]
fn knife_30() {
    knife(30.0);
}

/// Block with a V notch of the angle `deg` from the top face. The notch bottom gets a cut plane.
fn notch(deg: f64) {
    let half = (deg / 2.0).to_radians();
    let (depth, h) = (8.0, 6.0);
    let poly = [
        [-10.0, 0.0],
        [10.0, 0.0],
        [10.0, 12.0],
        [depth * half.tan(), 12.0],
        [0.0, 12.0 - depth],
        [-depth * half.tan(), 12.0],
        [-10.0, 12.0],
    ];
    let (outer, s) = run(extrude(&poly, h));
    // The infill tip is at T from the notch edge, along the bisector.
    let tip = s
        .mesh
        .vertices
        .iter()
        .filter(|v| v[0].abs() < T)
        .map(|v| 12.0 - depth - v[1])
        .fold(f64::INFINITY, f64::min);
    assert_close(tip, T, 1e-9);
    assert_eq!(shells(&s.mesh), 1);
    assert_eq!(edges(&s), 24);
    assert!(volume(&s.mesh) < volume(&outer));
}

#[test]
fn notch_10() {
    notch(10.0);
}

#[test]
fn notch_45() {
    notch(45.0);
}

/// Regular pyramid: the infill is the copy scaled about the insphere center.
fn pyramid(n: usize, merged: bool) {
    let (r, h) = (8.0, 12.0);
    let (outer, s) = run(revolve(n, r, h, false));
    let apothem = r * (PI / n as f64).cos();
    let slant = (apothem * apothem + h * h).sqrt();
    let inradius = apothem * h / (apothem + slant);
    assert_close(
        volume(&s.mesh),
        volume(&outer) * ((inradius - T) / inradius).powi(3),
        1e-6,
    );
    let top = s
        .mesh
        .vertices
        .iter()
        .map(|v| v[2])
        .fold(f64::NEG_INFINITY, f64::max);
    let apex = s
        .mesh
        .vertices
        .iter()
        .filter(|v| v[2] > top - MERGE * T)
        .count();
    if merged {
        assert_eq!(apex, 1);
    } else {
        assert_eq!(edges(&s), 2 * n);
    }
}

#[test]
fn pyramid_apex() {
    pyramid(4, false);
}

#[test]
fn cone_apex() {
    pyramid(64, true);
}

fn plate(thickness: f64) -> Infill {
    run(block([20.0, 20.0, thickness])).1
}

#[test]
fn thin_plate_kept() {
    let s = plate(2.0 * T + 2.0 * W);
    assert_close(volume(&s.mesh), (20.0 - 2.0 * T).powi(2) * 2.0 * W, 1e-9);
}

#[test]
fn thin_plate_dropped() {
    assert!(plate(2.0 * T + 0.5 * W).mesh.triangles.is_empty());
}

#[test]
fn walls_touch() {
    assert!(plate(2.0 * T).mesh.triangles.is_empty());
}

#[test]
fn walls_merge() {
    assert!(plate(1.5 * T).mesh.triangles.is_empty());
}

#[test]
fn dumbbell() {
    let x: &[f64] = &[0.0, 8.0, 14.0, 22.0];
    let y: &[f64] = &[0.0, 3.0, 3.0 + 1.5 * T, 8.0];
    let (_, s) = run(cells([x, y, &[0.0, 8.0]], |[i, j, _]| i != 1 || j == 1));
    assert_eq!(shells(&s.mesh), 2);
    assert_close(volume(&s.mesh), 2.0 * (8.0 - 2.0 * T).powi(3), 1e-9);
}

#[test]
fn plate_with_thin_area() {
    let a: &[f64] = &[0.0, 6.0, 12.0, 18.0];
    let (_, s) = run(cells([a, a, &[0.0, 1.5 * T, 6.0]], |c| c != [1, 1, 1]));
    assert_eq!(shells(&s.mesh), 1);
    let edges_n: usize = {
        let mut e: Vec<(u32, u32)> = s
            .mesh
            .triangles
            .iter()
            .flat_map(|t| (0..3).map(move |k| (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]))))
            .collect();
        e.sort_unstable();
        e.dedup();
        e.len()
    };
    let euler = s.mesh.vertices.len() as i64 - edges_n as i64 + s.mesh.triangles.len() as i64;
    assert_eq!(euler, 0, "the infill is a ring");
    let ring = (18.0 - 2.0 * T).powi(2) - (6.0 + 2.0 * T).powi(2);
    assert_close(volume(&s.mesh), ring * (6.0 - 2.0 * T), 1e-9);
}
