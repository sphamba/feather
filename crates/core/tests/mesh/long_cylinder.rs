use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};
use std::time::Instant;

use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl::Mesh;
use feather_core::mesh::size::SizeField;
use feather_core::mesh::{Params, Point, TetMesh, boundary_triangles, mesh};

fn tall_cylinder(segments: usize) -> Mesh {
    let radius = 5.0;
    let length = 100.0;
    let mut vertices = vec![[0.0, 0.0, 0.0], [0.0, 0.0, length]];
    for z in [0.0, length] {
        for i in 0..segments {
            let angle = i as f64 * TAU / segments as f64;
            vertices.push([radius * angle.cos(), radius * angle.sin(), z]);
        }
    }
    let mut triangles = Vec::new();
    for i in 0..segments as u32 {
        let j = (i + 1) % segments as u32;
        let (bottom, top) = (2 + i, 2 + i + segments as u32);
        let (next_bottom, next_top) = (2 + j, 2 + j + segments as u32);
        triangles.extend([
            [0, next_bottom, bottom],
            [1, top, next_top],
            [bottom, next_bottom, next_top],
            [bottom, next_top, top],
        ]);
    }
    Mesh {
        vertices,
        triangles,
    }
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn circumference_count(mesh: &TetMesh, z0: f64, z1: f64) -> usize {
    const SEGMENTS: i32 = 64;
    boundary_triangles(&mesh.tets)
        .iter()
        .filter(|triangle| is_lateral(triangle.map(|node| mesh.nodes[node as usize])))
        .flatten()
        .map(|&node| mesh.nodes[node as usize])
        .filter(|p| (z0..=z1).contains(&p[2]) && p[0].hypot(p[1]) > 4.0)
        .map(|p| {
            let sector = (p[1].atan2(p[0]) / TAU * SEGMENTS as f64).round() as i32;
            sector.rem_euclid(SEGMENTS)
        })
        .collect::<BTreeSet<_>>()
        .len()
}

fn is_lateral(p: [Point; 3]) -> bool {
    let normal = cross(
        [0, 1, 2].map(|k| p[1][k] - p[0][k]),
        [0, 1, 2].map(|k| p[2][k] - p[0][k]),
    );
    let length = normal.iter().map(|x| x * x).sum::<f64>().sqrt();
    length > 0.0 && normal[2].abs() / length < 0.25
}

fn radial_deviation(mesh: &TetMesh, z0: f64, z1: f64) -> (usize, f64, f64) {
    let deviations: Vec<_> = boundary_triangles(&mesh.tets)
        .iter()
        .filter_map(|triangle| {
            let p = triangle.map(|node| mesh.nodes[node as usize]);
            let center = [0, 1, 2].map(|k| p.iter().map(|point| point[k]).sum::<f64>() / 3.0);
            ((z0..=z1).contains(&center[2]) && is_lateral(p))
                .then(|| (center[0].hypot(center[1]) - 5.0).abs())
        })
        .collect();
    let count = deviations.len();
    let mean = deviations.iter().sum::<f64>() / count.max(1) as f64;
    let max = deviations.into_iter().fold(0.0, f64::max);
    (count, mean, max)
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn cap_to_cap_cylinder_refinement_covers_the_middle() {
    let source = tall_cylinder(64);
    assert!(source.triangles.iter().any(|triangle| {
        let zs = triangle.map(|node| source.vertices[node as usize][2]);
        zs.contains(&0.0) && zs.contains(&100.0)
    }));
    let geometry = Geometry::from_mesh(source);
    let bvh = Bvh::new(&geometry.mesh);
    let diagonal = 10.0_f64.hypot(10.0).hypot(100.0);
    let h_global = diagonal / 4.0;
    let side = 5.0 * (PI / 64.0).cos();
    let size = SizeField::new(&geometry, &bvh, h_global, 0.5, true, 0.0, 1.5, None);

    let started = Instant::now();
    let tet4 = mesh(&geometry, &Params::default(), None, &mut |_, _| {}).unwrap();
    let counts = [
        circumference_count(&tet4, 0.0, 1.0),
        circumference_count(&tet4, 49.0, 51.0),
        circumference_count(&tet4, 99.0, 100.0),
    ];
    let deviations = [
        radial_deviation(&tet4, 0.0, 5.0),
        radial_deviation(&tet4, 45.0, 55.0),
        radial_deviation(&tet4, 95.0, 100.0),
    ];
    println!(
        "long_cylinder h_side_z0={:.9} h_side_z50={:.9} h_side_z100={:.9} h_global={h_global:.9}",
        size.at([side, 0.0, 0.0]),
        size.at([side, 0.0, 50.0]),
        size.at([side, 0.0, 100.0])
    );
    println!(
        "long_cylinder tet4_nodes={} tet4_tets={} mesh_ms={:.3} circumference_end0={} circumference_mid={} circumference_end1={}",
        tet4.nodes.len(),
        tet4.tets.len(),
        started.elapsed().as_secs_f64() * 1000.0,
        counts[0],
        counts[1],
        counts[2]
    );
    for (name, location, (count, mean, max)) in [
        ("end0", "0..5", deviations[0]),
        ("mid", "45..55", deviations[1]),
        ("end1", "95..100", deviations[2]),
    ] {
        println!(
            "long_cylinder radial_deviation location={name} z={location} triangles={count} mean_mm={mean:.9} max_mm={max:.9}"
        );
    }

    assert!(deviations[1].0 > 0);
    assert!(
        counts[1] + 2 >= counts[0].min(counts[2]),
        "middle circumference {} is coarser than the ends {:?}",
        counts[1],
        counts
    );
    assert!(
        deviations[1].1 <= 0.10,
        "middle mean centroid radial deviation is {:.9} mm, measurements {:?}",
        deviations[1].1,
        deviations
    );
    let max_chord = 4.0 / 3.0 * 2.5;
    let chord_sagitta = 5.0 - (5.0_f64.powi(2) - max_chord * max_chord / 4.0).sqrt();
    let source_sagitta = 5.0 * (1.0 - (PI / 64.0).cos());
    let sagitta_bound = chord_sagitta + source_sagitta;
    println!(
        "long_cylinder radial_deviation_max_bound_mm={sagitta_bound:.9} chord_sagitta_mm={chord_sagitta:.9} source_sagitta_mm={source_sagitta:.9}"
    );
    assert!(
        deviations[1].2 <= sagitta_bound,
        "middle maximum centroid radial deviation is {:.9} mm, sagitta bound is {sagitta_bound:.9} mm, measurements {:?}",
        deviations[1].2,
        deviations
    );
}
