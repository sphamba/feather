use feather_core::geometry::bvh::{Bvh, local_thickness};
use feather_core::io::stl::{Mesh, parse};

const CUBE: &[u8] = include_bytes!("../data/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("../data/cylinder.stl");
const BRACKET: &[u8] = include_bytes!("../../../../assets/bracket.stl");

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn bounds(mesh: &Mesh) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// Points in the bounding box enlarged by 20 % on each side.
fn points(mesh: &Mesh, n: usize) -> Vec<[f64; 3]> {
    let (lo, hi) = bounds(mesh);
    let mut rng = Lcg(42);
    (0..n)
        .map(|_| [0, 1, 2].map(|k| lo[k] + (hi[k] - lo[k]) * (1.4 * rng.next() - 0.2)))
        .collect()
}

fn exact_winding(mesh: &Mesh, q: [f64; 3]) -> f64 {
    let sub = |a: [f64; 3]| [a[0] - q[0], a[1] - q[1], a[2] - q[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let len = |a: [f64; 3]| dot(a, a).sqrt();
    mesh.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|v| sub(mesh.vertices[v as usize]));
            let bc = [
                b[1] * c[2] - b[2] * c[1],
                b[2] * c[0] - b[0] * c[2],
                b[0] * c[1] - b[1] * c[0],
            ];
            let den = len(a) * len(b) * len(c)
                + dot(a, b) * len(c)
                + dot(a, c) * len(b)
                + dot(b, c) * len(a);
            2.0 * dot(a, bc).atan2(den)
        })
        .sum::<f64>()
        / (4.0 * std::f64::consts::PI)
}

fn check(bytes: &[u8]) {
    let mesh = parse(bytes).unwrap();
    let bvh = Bvh::new(&mesh);
    let (lo, hi) = bounds(&mesh);
    let far = [0, 1, 2].map(|k| hi[k] + 2.0 * (hi[k] - lo[k]) + 0.123);
    let mut inside = 0;
    for p in points(&mesh, 200) {
        let (d, q, t) = bvh.closest(&mesh, p);
        let brute = (0..mesh.triangles.len())
            .map(|i| {
                let single = Mesh {
                    vertices: mesh.vertices.clone(),
                    triangles: vec![mesh.triangles[i]],
                };
                Bvh::new(&single).closest(&single, p).0
            })
            .fold(f64::INFINITY, f64::min);
        assert!((d - brute).abs() <= 1e-12 * (1.0 + brute), "{d} {brute}");
        let dq = (0..3).map(|k| (q[k] - p[k]).powi(2)).sum::<f64>().sqrt();
        assert!((dq - d).abs() <= 1e-12 * (1.0 + d) && (t as usize) < mesh.triangles.len());

        let w = bvh.winding_number(&mesh, p);
        let exact = exact_winding(&mesh, p);
        assert!((w - exact).abs() < 1e-2, "{w} {exact}");
        let parity = bvh.segment_hits(&mesh, p, far).len() % 2 == 1;
        assert!(
            (exact - if parity { 1.0 } else { 0.0 }).abs() < 1e-6,
            "{exact}"
        );
        inside += parity as usize;

        let s = bvh.signed_distance(&mesh, p);
        assert_eq!(s, if parity { d } else { -d });
    }
    assert!(inside > 10 && inside < 190, "{inside}");
}

#[test]
fn cube() {
    check(CUBE);
}

#[test]
fn cylinder() {
    check(CYLINDER);
}

#[test]
fn bracket() {
    check(BRACKET);
}

#[test]
fn cube_queries() {
    let mesh = parse(CUBE).unwrap();
    let bvh = Bvh::new(&mesh);
    let hits = bvh.segment_hits(&mesh, [-3.0, 0.2, 0.3], [3.0, 0.2, 0.3]);
    let t: Vec<f64> = hits.iter().map(|h| h.0).collect();
    assert_eq!(t.len(), 2);
    assert!((t[0] - 1.0 / 3.0).abs() < 1e-12 && (t[1] - 2.0 / 3.0).abs() < 1e-12);
    // Through the diagonal edges of the side faces: one hit per face after merging.
    assert_eq!(
        bvh.segment_hits(&mesh, [-3.0, 0.0, 0.0], [3.0, 0.0, 0.0])
            .len(),
        2
    );

    let (t, _) = bvh.ray(&mesh, [0.0; 3], [0.0, 0.0, 2.0]).unwrap();
    assert!((t - 0.5).abs() < 1e-12);
    assert!(bvh.ray(&mesh, [0.0, 0.0, 1.5], [0.0, 0.0, 1.0]).is_none());

    // A corner ray along any inward direction leaves the [-1, 1]^3 cube after a distance
    // between the edge length 2 and the space diagonal 2√3.
    for h in local_thickness(&mesh, &bvh) {
        assert!((2.0 - 1e-9..=2.0 * 3f64.sqrt() + 1e-9).contains(&h), "{h}");
    }
}

/// T-section extruded along z in two layers: a 4 mm wall (x in [-2, 2], y in [-400, 0]) on a
/// 4 mm plate (x in [-40, 40], y in [0, 4]). At the concave corners the vertex normal grazes the
/// plate, and its ray runs about 42 mm along the plate.
#[test]
fn concave_corner_thickness() {
    let profile = [
        [-2.0, -400.0],
        [2.0, -400.0],
        [2.0, 0.0],
        [40.0, 0.0],
        [40.0, 4.0],
        [-40.0, 4.0],
        [-40.0, 0.0],
        [-2.0, 0.0],
    ];
    let vertices = [0.0, 15.0, 30.0]
        .iter()
        .flat_map(|&z| profile.map(|[x, y]| [x, y, z]))
        .collect();
    let mut triangles = Vec::new();
    for layer in [0, 8] {
        for i in 0..8 {
            let (b0, b1) = (layer + i, layer + (i + 1) % 8);
            triangles.extend([[b0, b1, b1 + 8], [b0, b1 + 8, b0 + 8]]);
        }
    }
    let cap = [
        [0, 1, 2],
        [0, 2, 7],
        [5, 6, 7],
        [5, 7, 2],
        [5, 2, 3],
        [5, 3, 4],
    ];
    triangles.extend(cap.map(|[a, b, c]| [a, c, b]));
    triangles.extend(cap.map(|t| t.map(|v| v + 16)));
    let mesh = Mesh {
        vertices,
        triangles,
    };
    let thickness = local_thickness(&mesh, &Bvh::new(&mesh));
    for corner in [10, 15] {
        assert!(
            (thickness[corner] - 4.0).abs() < 1e-9,
            "{}",
            thickness[corner]
        );
    }
}

/// Slab of depth 1 under the grid `xs` x `ys` at z = 0. A sliver triangle `[v, a, b]` on the top
/// face (v raised by 1e-5, b 0.01 under the edge) is almost normal to the vertex normal at v. Its
/// side ray grazes the top face and comes down onto it at 0.05 from v, past the 0.01 row.
#[test]
fn sliver_fan_thickness() {
    let (xs, ys) = ([-1.0, 0.0, 1.0, 2.0], [-3.0, -0.01, 0.0, 1.0]);
    let (nx, ny) = (xs.len(), ys.len());
    let top = |i: usize, j: usize| j * nx + i;
    let bottom = |i: usize, j: usize| nx * ny + top(i, j);
    let mut vertices: Vec<[f64; 3]> = [0.0, -1.0]
        .iter()
        .flat_map(|&z| ys.iter().flat_map(move |&y| xs.map(|x| [x, y, z])))
        .collect();
    let mut triangles = Vec::new();
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            let [p, q, r, s] = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            for [a, b, c] in [[p, q, r], [p, r, s]] {
                triangles.push([top(a.0, a.1), top(b.0, b.1), top(c.0, c.1)].map(|v| v as u32));
                triangles
                    .push([bottom(a.0, a.1), bottom(c.0, c.1), bottom(b.0, b.1)].map(|v| v as u32));
            }
        }
    }
    let ring = (0..nx - 1)
        .map(|i| (i, 0))
        .chain((0..ny - 1).map(|j| (nx - 1, j)))
        .chain((1..nx).rev().map(|i| (i, ny - 1)))
        .chain((1..ny).rev().map(|j| (0, j)));
    for (p, q) in ring.clone().zip(ring.cycle().skip(1)) {
        let [pt, pb, qt, qb] = [
            top(p.0, p.1),
            bottom(p.0, p.1),
            top(q.0, q.1),
            bottom(q.0, q.1),
        ];
        triangles.extend([[pt, pb, qb], [pt, qb, qt]].map(|t| t.map(|v| v as u32)));
    }
    let (v, a, c) = (top(1, 2), top(2, 2), top(2, 3));
    vertices[v][2] = 1e-5;
    vertices.push([0.5, 2e-6, -0.01]);
    let b = vertices.len() - 1;
    let k = triangles
        .iter()
        .position(|&t| t == [v, a, c].map(|v| v as u32))
        .unwrap();
    triangles[k] = [v, b, c].map(|v| v as u32);
    triangles.extend([[b, a, c], [v, a, b]].map(|t| t.map(|v| v as u32)));
    let mesh = Mesh {
        vertices,
        triangles,
    };
    let h = local_thickness(&mesh, &Bvh::new(&mesh))[v];
    assert!((h - 1.0).abs() < 1e-2, "{h}");
}
