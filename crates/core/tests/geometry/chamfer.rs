use std::collections::HashSet;

use feather_core::geometry::Geometry;
use feather_core::io::stl::Mesh;
use feather_core::mesh::quality::report;
use feather_core::mesh::surface::features::FeatureError;
use feather_core::mesh::{Params, Point, boundary_triangles, mesh, volume};

const SIDE: f64 = 10.0;

/// Prism of the counterclockwise `profile` from z = 0 to `height`, caps as fans from the centroid.
fn prism(profile: &[[f64; 2]], height: f64) -> Geometry {
    let n = profile.len() as u32;
    let mut vertices: Vec<Point> = profile.iter().map(|p| [p[0], p[1], 0.0]).collect();
    vertices.extend(profile.iter().map(|p| [p[0], p[1], height]));
    let c = [0, 1].map(|k| profile.iter().map(|p| p[k]).sum::<f64>() / n as f64);
    vertices.extend([[c[0], c[1], 0.0], [c[0], c[1], height]]);
    let mut triangles = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        triangles.extend([
            [i, j, n + j],
            [i, n + j, n + i],
            [2 * n, j, i],
            [2 * n + 1, n + i, n + j],
        ]);
    }
    Geometry::from_mesh(Mesh {
        vertices,
        triangles,
    })
}

/// A cube with its edge at x = y = SIDE cut by a 45° chamfer of one row of triangles.
fn chamfered_cube(width: f64) -> Geometry {
    let c = width / std::f64::consts::SQRT_2;
    prism(
        &[
            [0.0, 0.0],
            [SIDE, 0.0],
            [SIDE, SIDE - c],
            [SIDE - c, SIDE],
            [0.0, SIDE],
        ],
        SIDE,
    )
}

fn check(width: f64, h_global: f64) {
    let name = format!("chamfer {width} mm, h {h_global}");
    let params = Params {
        h_global,
        ..Params::default()
    };
    let m = mesh(&chamfered_cube(width), &params, None, &mut |_, _| {})
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    for t in &m.tets {
        assert!(
            volume(t.map(|i| m.nodes[i as usize])) > 0.0,
            "{name}: {t:?}"
        );
    }
    let c = width / std::f64::consts::SQRT_2;
    let part = SIDE * SIDE * SIDE - 0.5 * c * c * SIDE;
    let tets = report(&m.nodes, &m.tets).volume;
    assert!(
        (tets - part).abs() < 1e-6 * part,
        "{name}: volume {tets}, part {part}"
    );
    let edges: HashSet<(u32, u32)> = m
        .tets
        .iter()
        .flat_map(|t| {
            [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
                .map(|(a, b)| (t[a].min(t[b]), t[a].max(t[b])))
        })
        .collect();
    let surface: HashSet<u32> = boundary_triangles(&m.tets).into_iter().flatten().collect();
    for corner in [[SIDE, SIDE - c], [SIDE - c, SIDE]] {
        let mut chain: Vec<(f64, u32)> = surface
            .iter()
            .filter(|&&i| {
                let p = m.nodes[i as usize];
                (p[0] - corner[0]).abs() < 1e-9 && (p[1] - corner[1]).abs() < 1e-9
            })
            .map(|&i| (m.nodes[i as usize][2], i))
            .collect();
        chain.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(
            chain.first().is_some_and(|p| p.0.abs() < 1e-9)
                && chain.last().is_some_and(|p| (p.0 - SIDE).abs() < 1e-9),
            "{name}: chamfer edge at {corner:?} has no end nodes"
        );
        for w in chain.windows(2) {
            let (a, b) = (w[0].1, w[1].1);
            assert!(
                edges.contains(&(a.min(b), a.max(b))),
                "{name}: chamfer edge at {corner:?} is not in the mesh"
            );
        }
    }
}

#[test]
fn one_segment_chamfer() {
    for width in [0.1, 0.2, 0.5] {
        for h_global in [0.0, 3.0_f64.sqrt() * SIDE / 8.0] {
            check(width, h_global);
        }
    }
}

#[test]
fn chamfer_on_a_huge_part_gives_an_error() {
    let result = mesh(
        &prism(
            &[
                [0.0, -40.0],
                [50.0, -40.0],
                [50.0, 10.0],
                [25.2, 10.0],
                [25.0, 9.8],
                [0.0, -4e17],
            ],
            20.0,
        ),
        &Params::default(),
        None,
        &mut |_, _| {},
    );
    assert!(
        matches!(result, Err(FeatureError::CloseFeatures { .. })),
        "{:?}",
        result.map(|m| m.tets.len())
    );
}
