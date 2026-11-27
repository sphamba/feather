use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::{Bvh, local_thickness};
use feather_core::mesh::Lock;
use feather_core::mesh::features::{
    FeatureNode, FeatureSegment, check, delaunay_feature_nodes, feature_nodes, separation,
};
use feather_core::mesh::size::SizeField;
use feather_core::stl::parse;

const CUBE: &[u8] = include_bytes!("../../../assets/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("../../../assets/cylinder.stl");
const BRACKET: &[u8] = include_bytes!("../../../assets/bracket.stl");
const THETA: f64 = std::f64::consts::FRAC_PI_4;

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

fn geometry(bytes: &[u8]) -> Geometry {
    Geometry::from_mesh(parse(bytes).unwrap())
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

fn bounds(g: &Geometry) -> ([f64; 3], [f64; 3]) {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &g.mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

fn on_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> bool {
    let ab = dist(a, b);
    (dist(a, p) + dist(p, b) - ab).abs() <= 1e-9 * ab.max(1.0)
}

fn assert_consistent(g: &Geometry, nodes: &[FeatureNode], segments: &[FeatureSegment]) {
    for (i, v) in g.vertices.iter().enumerate() {
        assert_eq!(nodes[i].lock, Lock::Corner(i as u32));
        assert_eq!(nodes[i].position, g.mesh.vertices[v.point as usize]);
    }
    for (e, edge) in g.edges.iter().enumerate() {
        let segs: Vec<&FeatureSegment> = segments.iter().filter(|s| s.edge == e as u32).collect();
        assert!(!segs.is_empty());
        for w in segs.windows(2) {
            assert_eq!(w[0].nodes[1], w[1].nodes[0]);
        }
        let poly: Vec<[f64; 3]> = edge
            .points
            .iter()
            .map(|&i| g.mesh.vertices[i as usize])
            .collect();
        for s in &segs {
            assert_eq!(s.polyline[0], nodes[s.nodes[0] as usize].position);
            assert_eq!(
                *s.polyline.last().unwrap(),
                nodes[s.nodes[1] as usize].position
            );
            for &n in &s.nodes {
                let p = nodes[n as usize].position;
                assert!(poly.windows(2).any(|w| on_segment(p, w[0], w[1])));
                if let Lock::Edge(id) = nodes[n as usize].lock {
                    assert_eq!(id, e as u32);
                }
            }
        }
        let closed = edge.points[0] == *edge.points.last().unwrap();
        if closed {
            assert_eq!(segs[0].nodes[0], segs.last().unwrap().nodes[1]);
        }
    }
}

#[test]
fn check_assets() {
    for bytes in [CUBE, CYLINDER, BRACKET] {
        assert_eq!(check(&geometry(bytes)), Ok(()));
    }
}

#[test]
fn cube_huge_h() {
    let g = geometry(CUBE);
    let (nodes, segments) = feature_nodes(&g, |_| 1e9, THETA);
    assert_eq!(nodes.len(), 8);
    assert_eq!(segments.len(), 12);
    assert!(
        nodes
            .iter()
            .all(|n| n.position.iter().all(|c| c.abs() == 1.0))
    );
    assert_consistent(&g, &nodes, &segments);
    assert!(separation(&nodes).iter().all(|&d| (d - 2.0).abs() < 1e-12));
}

#[test]
fn delaunay_cube_huge_h() {
    let g = geometry(CUBE);
    let (nodes, segments) = delaunay_feature_nodes(&g, |_| 1e9, THETA);
    assert_eq!(nodes.len(), 20);
    assert_eq!(segments.len(), 24);
    assert_consistent(&g, &nodes, &segments);
    for (e, edge) in g.edges.iter().enumerate() {
        let first = edge.points[0];
        let last = *edge.points.last().unwrap();
        if first == last {
            continue;
        }
        let a = g.mesh.vertices[first as usize];
        let b = g.mesh.vertices[last as usize];
        assert!(
            nodes.iter().any(|n| {
                n.lock == Lock::Edge(e as u32)
                    && on_segment(n.position, a, b)
                    && dist(n.position, a) > 1e-9
                    && dist(n.position, b) > 1e-9
            }),
            "open feature edge {e} has no strictly interior edge node"
        );
    }
}

#[test]
fn cube_quarter_h() {
    let g = geometry(CUBE);
    let (nodes, segments) = feature_nodes(&g, |_| 0.5, THETA);
    assert_eq!(nodes.len(), 8 + 12 * 3);
    assert_eq!(segments.len(), 12 * 4);
    assert_consistent(&g, &nodes, &segments);
    for s in &segments {
        assert!(
            (dist(
                nodes[s.nodes[0] as usize].position,
                nodes[s.nodes[1] as usize].position
            ) - 0.5)
                .abs()
                < 1e-9
        );
    }
    assert!(separation(&nodes).iter().all(|&d| (d - 0.5).abs() < 1e-9));
}

#[test]
fn cylinder_huge_h() {
    let g = geometry(CYLINDER);
    let (nodes, segments) = feature_nodes(&g, |_| 1e9, THETA);
    assert_consistent(&g, &nodes, &segments);
    for (e, edge) in g.edges.iter().enumerate() {
        assert_eq!(edge.points[0], *edge.points.last().unwrap());
        assert!(segments.iter().filter(|s| s.edge == e as u32).count() >= 8);
    }
}

#[test]
fn bracket_consistent() {
    let g = geometry(BRACKET);
    let (lo, hi) = bounds(&g);
    let (nodes, segments) = feature_nodes(&g, |_| dist(lo, hi) / 20.0, THETA);
    assert_consistent(&g, &nodes, &segments);
    let sep = separation(&nodes);
    let mut rng = Lcg(7);
    for _ in 0..50 {
        let i = (rng.next() * nodes.len() as f64) as usize;
        let brute = (0..nodes.len())
            .filter(|&j| j != i)
            .map(|j| dist(nodes[i].position, nodes[j].position))
            .fold(f64::INFINITY, f64::min);
        assert_eq!(sep[i], brute);
    }
}

#[test]
fn size_field() {
    let g_ratio = 1.5;
    for bytes in [CUBE, CYLINDER, BRACKET] {
        let g = geometry(bytes);
        let bvh = Bvh::new(&g.mesh);
        let (lo, hi) = bounds(&g);
        let h_global = dist(lo, hi) / 4.0;
        let field = SizeField::new(&g, &bvh, h_global, 0.5, g_ratio, None);
        for (p, t) in g.mesh.vertices.iter().zip(local_thickness(&g.mesh, &bvh)) {
            assert!(field.at(*p) <= h_global + 1e-12);
            if t < f64::INFINITY {
                assert!(field.at(*p) <= 2.0 * t + 1e-9);
            }
        }
        let min_ext = (0..3).map(|k| hi[k] - lo[k]).fold(f64::INFINITY, f64::min);
        let max_ext = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
        let cell = (min_ext / 32.0).max(max_ext / 64.0);
        let mut rng = Lcg(11);
        let mut point = || [0, 1, 2].map(|k| lo[k] + (hi[k] - lo[k]) * rng.next());
        for _ in 0..2000 {
            let (x, y) = (point(), point());
            let (hx, hy) = (field.at(x), field.at(y));
            assert!(hx > 0.0 && hx <= h_global + 1e-12);
            assert!(
                (hx - hy).abs() <= (g_ratio - 1.0) * (dist(x, y) * 3f64.sqrt() + cell) + 1e-9,
                "{hx} {hy}"
            );
        }
    }

    let g = geometry(CUBE);
    let field = SizeField::new(
        &g,
        &Bvh::new(&g.mesh),
        1e9,
        0.5,
        g_ratio,
        Some(&|p: [f64; 3]| 0.1 + p[0].abs()),
    );
    assert!(field.at([0.0; 3]) <= 0.1 + 1e-9);
    assert!(field.at([0.0, 0.0, 0.95]) <= 1.0 + 1e-9);
}
