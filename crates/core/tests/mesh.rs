use std::collections::HashSet;

use feather_core::geometry::Geometry;
use feather_core::mesh::quality::report;
use feather_core::mesh::stuff::volume;
use feather_core::mesh::{Lock, Params, Point, TetMesh, mesh};
use feather_core::stl::parse;

const CUBE: &[u8] = include_bytes!("../../../assets/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("../../../assets/cylinder.stl");
const BRACKET: &[u8] = include_bytes!("../../../assets/bracket.stl");

fn run(name: &str, bytes: &[u8], params: &Params) -> (Geometry, TetMesh, f64) {
    let g = Geometry::from_mesh(parse(bytes).unwrap());
    let t0 = std::time::Instant::now();
    let m = mesh(&g, params, None, &mut |s, p| {
        eprintln!("{name} {p} {s} {:?}", t0.elapsed())
    })
    .unwrap();
    let v_stl: f64 = g
        .mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| g.mesh.vertices[i as usize]);
            volume([[0.0; 3], a, b, c]) / 6.0
        })
        .sum();
    let r = report(&m.nodes, &m.tets);
    let error = (r.volume - v_stl).abs() / v_stl;
    eprintln!(
        "{name}: {} passes, {} nodes, {} tets, dihedral {:.2}..{:.2}, volume error {:.4} %, warnings {:?}",
        m.passes,
        m.nodes.len(),
        m.tets.len(),
        r.min_dihedral,
        r.max_dihedral,
        100.0 * error,
        m.warnings
    );
    for t in &m.tets {
        assert!(volume(t.map(|i| m.nodes[i as usize])) > 0.0, "{t:?}");
    }
    (g, m, error)
}

fn edges(m: &TetMesh) -> HashSet<(u32, u32)> {
    m.tets
        .iter()
        .flat_map(|t| {
            [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
                .map(|(i, j)| (t[i].min(t[j]), t[i].max(t[j])))
        })
        .collect()
}

/// Checks that the locked nodes of each feature edge, ordered along the polyline, are joined by mesh edges.
/// Returns the number of locked nodes on each edge.
fn chains(g: &Geometry, m: &TetMesh) -> Vec<usize> {
    let e = edges(m);
    let corner_of = |i: usize| match m.locks[i] {
        Lock::Corner(c) => Some(g.vertices[c as usize].point),
        _ => None,
    };
    g.edges
        .iter()
        .enumerate()
        .map(|(id, edge)| {
            let poly: Vec<Point> = edge
                .points
                .iter()
                .map(|&i| g.mesh.vertices[i as usize])
                .collect();
            let arc = |p: Point| {
                let mut s = 0.0;
                let mut best = (f64::INFINITY, 0.0);
                for w in poly.windows(2) {
                    let d: Point = [0, 1, 2].map(|k| w[1][k] - w[0][k]);
                    let l = (0..3).map(|k| d[k] * d[k]).sum::<f64>().sqrt();
                    let t = ((0..3).map(|k| (p[k] - w[0][k]) * d[k]).sum::<f64>() / (l * l))
                        .clamp(0.0, 1.0);
                    let q: Point = [0, 1, 2].map(|k| w[0][k] + t * d[k]);
                    let e = (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>();
                    if e < best.0 {
                        best = (e, s + t * l);
                    }
                    s += l;
                }
                best.1
            };
            let mut on: Vec<(f64, u32)> = (0..m.nodes.len())
                .filter(|&i| {
                    m.locks[i] == Lock::Edge(id as u32)
                        || corner_of(i).is_some_and(|c| {
                            c == edge.points[0] || c == *edge.points.last().unwrap()
                        })
                })
                .map(|i| (arc(m.nodes[i]), i as u32))
                .collect();
            on.sort_by(|a, b| a.0.total_cmp(&b.0));
            let closed = edge.points[0] == *edge.points.last().unwrap();
            let mut ids: Vec<u32> = on.iter().map(|x| x.1).collect();
            if closed {
                ids.push(ids[0]);
            }
            for w in ids.windows(2) {
                assert!(
                    e.contains(&(w[0].min(w[1]), w[0].max(w[1]))),
                    "edge {id}: {:?} {:?}",
                    m.nodes[w[0] as usize],
                    m.nodes[w[1] as usize]
                );
            }
            on.len()
        })
        .collect()
}

#[test]
fn cube() {
    let (g, m, error) = run("cube", CUBE, &Params::default());
    let corners: Vec<Point> = m
        .nodes
        .iter()
        .zip(&m.locks)
        .filter(|(_, l)| matches!(l, Lock::Corner(_)))
        .map(|(p, _)| *p)
        .collect();
    assert_eq!(corners.len(), 8);
    assert!(corners.iter().all(|p| p.iter().all(|c| c.abs() == 1.0)));
    assert_eq!(g.edges.len(), 12);
    assert!(chains(&g, &m).iter().all(|&n| n >= 2));
    assert!(error < 0.001);
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
}

#[test]
fn cylinder() {
    let (g, m, error) = run("cylinder", CYLINDER, &Params::default());
    let n = chains(&g, &m);
    eprintln!("cylinder: locked nodes per edge {n:?}");
    assert!(n.iter().all(|&n| n >= 8));
    assert!(error < 0.01);
}

#[test]
fn bracket() {
    // Depth 5 keeps this debug test small; upgrade to the production depth for stress tests.
    let params = Params {
        max_depth: 5,
        ..Params::default()
    };
    let (_, m, error) = run("bracket", BRACKET, &params);
    assert!(error < 0.02);
    assert!(report(&m.nodes, &m.tets).min_dihedral >= params.theta_reject);
}

#[test]
fn deterministic() {
    let (_, a, _) = run("cube", CUBE, &Params::default());
    let (_, b, _) = run("cube", CUBE, &Params::default());
    assert_eq!(a.nodes, b.nodes);
    assert_eq!(a.tets, b.tets);
}
