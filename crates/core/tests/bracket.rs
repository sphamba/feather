use std::time::{Duration, Instant};

use feather_core::fem::assembly::BsrMatrix;
use feather_core::fem::elastic::isotropic_d;
use feather_core::fem::loads::{Load, load_vector};
use feather_core::fem::post::{Post, post_process};
use feather_core::fem::solve_linear;
use feather_core::fem::supports::{Supports, projectors};
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::mesh::tet10::{Tet10Mesh, tet10};
use feather_core::mesh::{Mesher, Params, mesh};
use feather_core::solver::pcg::{self, BlockJacobi, Preconditioner};
use feather_core::solver::pmg::Multigrid;
use feather_core::stl::parse;

struct BracketCase {
    geometry: Geometry,
    fe: Tet10Mesh,
    linear_tets: usize,
    fixed: u32,
    loaded: u32,
    axis: usize,
    force: [f64; 3],
}

fn bracket_case() -> BracketCase {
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
    BracketCase {
        geometry,
        linear_tets: linear.tets.len(),
        fe,
        fixed,
        loaded,
        axis,
        force,
    }
}

struct SolveTiming {
    setup: Duration,
    solve: Duration,
    coarse: Duration,
    iterations: usize,
}

fn benchmark_solve(case: &BracketCase, multigrid: bool) -> (Vec<f64>, SolveTiming) {
    let material = [2000.0, 0.3, 0.0];
    let supports = Supports {
        fixed_faces: vec![case.fixed],
        ..Supports::default()
    };
    let loads = [Load::Force {
        faces: vec![case.loaded],
        f: case.force,
    }];
    let setup_started = Instant::now();
    let matrix = BsrMatrix::assemble(&case.fe.nodes, &case.fe.tets, &isotropic_d(2000.0, 0.3));
    let f = load_vector(
        &case.fe.nodes,
        &case.fe.tets,
        &case.fe.faces,
        &case.fe.face_ids,
        material[2],
        [0.0; 3],
        &loads,
    );
    let projectors = projectors(
        &case.fe.nodes,
        &case.fe.faces,
        &case.fe.face_ids,
        &case.fe.locks,
        Some(&case.geometry),
        &supports,
    );
    let mut multigrid_preconditioner = None;
    let mut jacobi_preconditioner = None;
    let preconditioner: &mut dyn Preconditioner = if multigrid {
        multigrid_preconditioner
            .insert(Multigrid::new(&matrix, &case.fe.tets, &projectors).expect("multigrid setup"))
    } else {
        jacobi_preconditioner
            .insert(BlockJacobi::new(&matrix, &projectors).expect("block Jacobi setup"))
    };
    let setup = setup_started.elapsed();
    let mut iterations = 0;
    let solve_started = Instant::now();
    let u = pcg::solve(
        &matrix,
        &f,
        &projectors,
        preconditioner,
        &mut |iteration, _| iterations = iteration,
    )
    .expect("benchmark solve");
    let solve = solve_started.elapsed();
    let coarse = multigrid_preconditioner
        .map(|preconditioner| preconditioner.coarse_time())
        .unwrap_or_default();
    (
        u,
        SolveTiming {
            setup,
            solve,
            coarse,
            iterations,
        },
    )
}

fn report_benchmark(case: &BracketCase, name: &str, u: &[f64], timing: &SolveTiming) -> Post {
    let result = post_process(&case.fe.nodes, &case.fe.tets, u, [2000.0, 0.3, 0.0]);
    let milliseconds = |duration: Duration| 1000.0 * duration.as_secs_f64();
    eprintln!(
        "bracket preconditioner={name} dofs={} iterations={} setup_ms={:.2} solve_ms={:.2} coarse_ms={:.2} coarse_share={:.1}% max_u={:.12} max_mises={:.12}",
        u.len(),
        timing.iterations,
        milliseconds(timing.setup),
        milliseconds(timing.solve),
        milliseconds(timing.coarse),
        100.0 * timing.coarse.as_secs_f64() / timing.solve.as_secs_f64(),
        result.max_deformation,
        result.max_von_mises,
    );
    result
}

#[test]
#[ignore = "release benchmark"]
fn release_benchmark() {
    let case = bracket_case();
    let (u, timing) = benchmark_solve(&case, false);
    let reference = report_benchmark(&case, "block-jacobi", &u, &timing);
    let (u, timing) = benchmark_solve(&case, true);
    let result = report_benchmark(&case, "multigrid", &u, &timing);
    assert!(
        (result.max_deformation - reference.max_deformation).abs()
            <= 0.005 * reference.max_deformation
    );
    assert!(
        (result.max_von_mises - reference.max_von_mises).abs() <= 0.005 * reference.max_von_mises
    );
}

#[test]
fn bracket_mesh_tet10_linear_solve_and_post_process() {
    let started = Instant::now();
    let BracketCase {
        geometry,
        fe,
        linear_tets,
        fixed,
        loaded,
        axis,
        force,
    } = bracket_case();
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
    const EXPECTED_ITERATIONS: usize = 55;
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
        linear_tets,
        fe.nodes.len(),
        result.max_deformation,
        result.max_von_mises,
        started.elapsed()
    );
}
