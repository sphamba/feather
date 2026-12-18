use std::f64::consts::{FRAC_PI_2, PI, TAU};

use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl::Mesh;
use feather_core::mesh::size::{SAG_VOLUME, SizeField};
use feather_core::mesh::surface::features::sag_feature_nodes;
use feather_core::mesh::{Params, mesh, volume};

/// Closed prism of the counterclockwise `rings` (an outer ring, then an optional hole ring with the
/// same count) from z = 0 to `height`. Without a hole, each cap is a fan from the ring centroid.
fn extrude(rings: &[Vec<[f64; 2]>], height: f64) -> Mesh {
    let n = rings[0].len() as u32;
    let mut vertices = Vec::new();
    for z in [0.0, height] {
        for ring in rings {
            vertices.extend(ring.iter().map(|p| [p[0], p[1], z]));
        }
    }
    let at = |ring: u32, top: bool, i: u32| (top as u32 * rings.len() as u32 + ring) * n + i % n;
    let mut triangles = Vec::new();
    for i in 0..n {
        let (b0, b1, t0, t1) = (
            at(0, false, i),
            at(0, false, i + 1),
            at(0, true, i),
            at(0, true, i + 1),
        );
        triangles.extend([[b0, b1, t1], [b0, t1, t0]]);
    }
    if rings.len() == 2 {
        for i in 0..n {
            let (b0, b1, t0, t1) = (
                at(1, false, i),
                at(1, false, i + 1),
                at(1, true, i),
                at(1, true, i + 1),
            );
            triangles.extend([[b0, t1, b1], [b0, t0, t1]]);
            let (o0, o1, h0, h1) = (
                at(0, true, i),
                at(0, true, i + 1),
                at(1, true, i),
                at(1, true, i + 1),
            );
            triangles.extend([[o0, o1, h1], [o0, h1, h0]]);
            let (o0, o1, h0, h1) = (
                at(0, false, i),
                at(0, false, i + 1),
                at(1, false, i),
                at(1, false, i + 1),
            );
            triangles.extend([[o0, h1, o1], [o0, h0, h1]]);
        }
    } else {
        let c = [0, 1].map(|k| rings[0].iter().map(|p| p[k]).sum::<f64>() / n as f64);
        for (top, z) in [(false, 0.0), (true, height)] {
            let center = vertices.len() as u32;
            vertices.push([c[0], c[1], z]);
            for i in 0..n {
                let (a, b) = (at(0, top, i), at(0, top, i + 1));
                triangles.push(if top { [center, a, b] } else { [center, b, a] });
            }
        }
    }
    Mesh {
        vertices,
        triangles,
    }
}

fn arc(center: [f64; 2], radius: f64, from: f64, to: f64, segments: usize) -> Vec<[f64; 2]> {
    (0..segments)
        .map(|i| {
            let angle = from + (to - from) * i as f64 / segments as f64;
            [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ]
        })
        .collect()
}

fn stl_volume(mesh: &Mesh) -> f64 {
    mesh.triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| mesh.vertices[i as usize]);
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn small_fillet_stays_coarse_and_large_cylinder_keeps_the_volume() {
    // 50 mm box with a 0.5 mm fillet at (0, 50) and a half cylinder of radius 25 on the side x = 50.
    let box_with = |corner: Vec<[f64; 2]>| {
        let mut profile = vec![[0.0, 0.0]];
        profile.extend(arc([50.0, 25.0], 25.0, -FRAC_PI_2, FRAC_PI_2, 48));
        profile.extend(corner);
        extrude(&[profile], 20.0)
    };
    let stl = box_with(arc([0.5, 49.5], 0.5, FRAC_PI_2, PI, 8));
    let reference = stl_volume(&stl);
    let geometry = Geometry::from_mesh(stl);
    let chamfered = Geometry::from_mesh(box_with(vec![[0.5, 50.0], [0.0, 49.5]]));
    let near = |nodes: &[[f64; 3]], x: f64, y: f64| {
        nodes
            .iter()
            .filter(|p| (p[0] - x).hypot(p[1] - y) < 2.0)
            .count()
    };
    let run = |geometry: &Geometry, follow_curvature| {
        let params = Params {
            follow_curvature,
            ..Params::default()
        };
        let m = mesh(geometry, &params, None, &mut |_, _| {}).unwrap();
        let v: f64 = m
            .tets
            .iter()
            .map(|t| volume(t.map(|i| m.nodes[i as usize])) / 6.0)
            .sum();
        let (fillet, corner) = (near(&m.nodes, 0.5, 49.5), near(&m.nodes, 0.0, 0.0));
        eprintln!(
            "follow {follow_curvature}: nodes {} fillet {fillet} corner {corner} volume error {:.4} %",
            m.nodes.len(),
            100.0 * (v - reference).abs() / reference
        );
        (fillet, (v - reference).abs() / reference)
    };
    let (fillet, error) = run(&geometry, false);
    let (chamfer, _) = run(&chamfered, false);
    let (fine_fillet, _) = run(&geometry, true);
    // The fillet is a face between two planes, so it meshes like a chamfer of the same width.
    assert!(
        fillet <= 2 * chamfer,
        "{fillet} nodes at the fillet, {chamfer} at a chamfer"
    );
    assert!(error <= SAG_VOLUME, "volume error {error}");
    assert!(
        fine_fillet > 100 * fillet,
        "{fine_fillet} nodes at the followed fillet"
    );
}

#[test]
fn small_hole_keeps_a_triangle() {
    let plate = extrude(
        &[
            arc([0.0, 0.0], 25.0, 0.0, TAU, 48),
            arc([0.0, 0.0], 0.02, 0.0, TAU, 48),
        ],
        20.0,
    );
    let geometry = Geometry::from_mesh(plate);
    let size = SizeField::new(
        &geometry,
        &Bvh::new(&geometry.mesh),
        1e9,
        0.5,
        false,
        0.0,
        1.5,
        None,
    );
    let (_, segments) = sag_feature_nodes(
        &geometry,
        |_| 1e9,
        24f64.to_radians(),
        size.sag,
        0.0,
        |_| false,
        &[],
    );
    for (e, edge) in geometry.edges.iter().enumerate() {
        let p = geometry.mesh.vertices[edge.points[0] as usize];
        let count = segments.iter().filter(|s| s.edge == e as u32).count();
        if p[0].hypot(p[1]) < 1.0 {
            assert_eq!(count, 3);
        } else {
            assert!(count > 3);
        }
    }
}
