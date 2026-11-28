use std::time::Instant;

use feather_core::fem::loads::Load;
use feather_core::fem::post::post_process;
use feather_core::fem::solve_linear;
use feather_core::fem::supports::Supports;
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::mesh::tet10::tet10;
use feather_core::mesh::{Mesher, Params, mesh};
use feather_core::stl::parse;

#[test]
fn bracket_mesh_tet10_linear_solve_and_post_process() {
    let started = Instant::now();
    let geometry = Geometry::from_mesh(
        parse(include_bytes!("../../../assets/bracket.stl")).expect("valid bracket STL"),
    );
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for position in &geometry.mesh.vertices {
        for component in 0..3 {
            lo[component] = lo[component].min(position[component]);
            hi[component] = hi[component].max(position[component]);
        }
    }
    let extents = [0, 1, 2].map(|component| hi[component] - lo[component]);
    let diagonal = extents
        .iter()
        .map(|value| value * value)
        .sum::<f64>()
        .sqrt();
    let axis = (0..3)
        .max_by(|&a, &b| extents[a].total_cmp(&extents[b]))
        .unwrap();

    let centers = geometry
        .faces
        .iter()
        .map(|face| {
            let mut center = [0.0; 3];
            let mut count = 0;
            for &triangle in &face.triangles {
                let vertices = geometry.mesh.triangles[triangle as usize]
                    .map(|node| geometry.mesh.vertices[node as usize]);
                for position in vertices {
                    for component in 0..3 {
                        center[component] += position[component];
                    }
                    count += 1;
                }
            }
            center.map(|value| value / count as f64)
        })
        .collect::<Vec<_>>();
    let fixed = (0..centers.len())
        .min_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    let loaded = (0..centers.len())
        .max_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    let mut force = [0.0; 3];
    force[axis] = 10.0;

    let linear = mesh(
        &geometry,
        &Params {
            h_global: diagonal,
            max_depth: 3,
            max_passes: 1,
            mesher: Mesher::Octree,
            ..Params::default()
        },
        None,
        &mut |_, _| {},
    )
    .unwrap();
    let bvh = Bvh::new(&geometry.mesh);
    let fe = tet10(&linear, &geometry, &bvh);
    let supports = Supports {
        fixed_faces: vec![fixed],
        ..Supports::default()
    };
    let loads = [Load::Force {
        faces: vec![loaded],
        f: force,
    }];
    let material = [2000.0, 0.3, 0.0];
    let mut iterations = 0;
    let displacement = solve_linear(
        &fe.nodes,
        &fe.tets,
        &fe.faces,
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        material,
        [0.0; 3],
        &supports,
        &loads,
        &mut |iteration, _| iterations = iteration,
    )
    .unwrap();
    const BLOCK_JACOBI_ITERATIONS: usize = 997;
    const EXPECTED_ITERATIONS: usize = 44;
    assert!(5 * iterations < BLOCK_JACOBI_ITERATIONS);
    assert!(
        50 * iterations.abs_diff(EXPECTED_ITERATIONS) <= EXPECTED_ITERATIONS,
        "bracket iterations {iterations} differ from {EXPECTED_ITERATIONS} by more than 2%"
    );
    let result = post_process(&fe.nodes, &fe.tets, &displacement, material);
    const BLOCK_JACOBI_MAX_DEFORMATION: f64 = 2.8438921838341567;
    const BLOCK_JACOBI_MAX_VON_MISES: f64 = 2.8871208766720162;
    assert!(
        (result.max_deformation - BLOCK_JACOBI_MAX_DEFORMATION).abs()
            <= 0.005 * BLOCK_JACOBI_MAX_DEFORMATION
    );
    assert!(
        (result.max_von_mises - BLOCK_JACOBI_MAX_VON_MISES).abs()
            <= 0.005 * BLOCK_JACOBI_MAX_VON_MISES
    );
    assert!(displacement.iter().all(|value| value.is_finite()));
    assert!(result.deformation.iter().all(|value| value.is_finite()));
    assert!(result.stress.iter().all(|value| value.is_finite()));
    assert!(!result.deformation.is_empty());
    assert!(result.max_deformation > 0.0 && result.max_deformation.is_finite());
    assert!(result.max_von_mises.is_finite());
    assert!(
        result
            .max_deformation_at
            .iter()
            .all(|value| value.is_finite())
    );
    assert!(
        result
            .max_von_mises_at
            .iter()
            .all(|value| value.is_finite())
    );
    eprintln!(
        "bracket: fixed face {fixed}, loaded face {loaded}, axis {axis}, {} TET4, {} TET10 nodes, {iterations} iterations, max |u|={} mm, max Mises={} MPa, {:?}",
        linear.tets.len(),
        fe.nodes.len(),
        result.max_deformation,
        result.max_von_mises,
        started.elapsed()
    );
}
