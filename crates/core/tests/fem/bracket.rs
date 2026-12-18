use std::time::{Duration, Instant};

use feather_core::fem::analysis::elastic::{INFILL_MODULUS_N, isotropic_d};
use feather_core::fem::assembly::BsrMatrix;
use feather_core::fem::model::loads::{Load, load_vector};
use feather_core::fem::model::supports::{Supports, projectors};
use feather_core::fem::post::{Post, post_process};
use feather_core::fem::{Faces, solve_linear, solve_linear_contact};
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl::parse;
use feather_core::mesh::tet10::{Tet10Mesh, tet10};
use feather_core::mesh::{Params, mesh};
use feather_core::solver::pcg::{self, BlockJacobi, Preconditioner};
use feather_core::solver::pmg::Multigrid;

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
        parse(include_bytes!("../../../../assets/bracket.stl")).expect("valid bracket STL"),
    );
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for position in &geometry.mesh.vertices {
        for component in 0..3 {
            lo[component] = lo[component].min(position[component]);
            hi[component] = hi[component].max(position[component]);
        }
    }
    let extents = [0, 1, 2].map(|component| hi[component] - lo[component]);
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
            follow_curvature: true,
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
    assembly: Duration,
    coarse_matrix: Duration,
    coarse: Duration,
    kernels: pcg::KernelTiming,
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
    let assembly_started = Instant::now();
    let matrix = BsrMatrix::assemble(&case.fe.nodes, &case.fe.tets, &isotropic_d(2000.0, 0.3));
    let assembly = assembly_started.elapsed();
    let f = load_vector(
        &case.fe.nodes,
        &case.fe.tets,
        Faces::new(&case.fe.faces, &case.fe.quads),
        &case.fe.face_ids,
        &case.fe.locks,
        Some(&case.geometry),
        1.0,
        material[2],
        [0.0; 3],
        &loads,
    );
    let projectors = projectors(
        &case.fe.nodes,
        Faces::new(&case.fe.faces, &case.fe.quads),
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
    pcg::reset_kernel_timing();
    let u = pcg::solve(
        &matrix,
        &f,
        &projectors,
        preconditioner,
        &mut |iteration, _, _| iterations = iteration,
    )
    .expect("benchmark solve");
    let kernels = pcg::kernel_timing();
    let solve = solve_started.elapsed();
    let (coarse, coarse_matrix) = multigrid_preconditioner
        .map(|preconditioner| {
            (
                preconditioner.coarse_time(),
                preconditioner.coarse_matrix_time(),
            )
        })
        .unwrap_or_default();
    (
        u,
        SolveTiming {
            setup,
            solve,
            assembly,
            coarse_matrix,
            coarse,
            kernels,
            iterations,
        },
    )
}

fn report_benchmark(case: &BracketCase, name: &str, u: &[f64], timing: &SolveTiming) -> Post {
    let post_started = Instant::now();
    let result = post_process(&case.fe.nodes, &case.fe.tets, u, [2000.0, 0.3, 0.0]);
    let post = post_started.elapsed();
    let milliseconds = |duration: Duration| 1000.0 * duration.as_secs_f64();
    eprintln!(
        "bracket preconditioner={name} dofs={} iterations={} assembly_ms={:.2} setup_ms={:.2} coarse_matrix_ms={:.2} outer_pcg_mat_vec_ms={:.2} chebyshev_ms={:.2} coarse_solve_ms={:.2} vector_ops_ms={:.2} solve_ms={:.2} coarse_share={:.1}% post_ms={:.2} max_u={:.12} max_mises={:.12}",
        u.len(),
        timing.iterations,
        milliseconds(timing.assembly),
        milliseconds(timing.setup),
        milliseconds(timing.coarse_matrix),
        milliseconds(timing.kernels.outer_pcg_mat_vec),
        milliseconds(timing.kernels.chebyshev),
        milliseconds(timing.coarse),
        milliseconds(timing.kernels.vector_ops),
        milliseconds(timing.solve),
        100.0 * timing.coarse.as_secs_f64() / timing.solve.as_secs_f64(),
        milliseconds(post),
        result.max_deformation,
        result.max_von_mises,
    );
    result
}

#[cfg(feature = "threads")]
#[test]
fn solve_and_post_are_identical_with_one_two_four_and_eight_threads() {
    let case = bracket_case();
    let supports = Supports {
        fixed_faces: vec![case.fixed],
        ..Supports::default()
    };
    let loads = [Load::Force {
        faces: vec![case.loaded],
        f: case.force,
    }];
    let material = [2000.0, 0.3, 0.0];
    let run = || {
        let displacement = solve_linear(
            &case.fe.nodes,
            &case.fe.tets,
            Faces::new(&case.fe.faces, &case.fe.quads),
            &case.fe.face_ids,
            &case.fe.locks,
            Some(&case.geometry),
            material,
            [0.0; 3],
            &supports,
            &loads,
            &mut |_, _, _| {},
        )
        .unwrap();
        let post = post_process(&case.fe.nodes, &case.fe.tets, &displacement, material);
        (displacement, post)
    };
    let serial_pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let (serial_displacement, serial) = serial_pool.install(run);
    for threads in [2, 4, 8] {
        let parallel_pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let (parallel_displacement, parallel) = parallel_pool.install(run);

        assert_eq!(parallel_displacement, serial_displacement);
        assert_eq!(parallel.deformation, serial.deformation);
        assert_eq!(parallel.stress, serial.stress);
        assert_eq!(parallel.stress_components, serial.stress_components);
        assert_eq!(parallel.max_deformation, serial.max_deformation);
        assert_eq!(parallel.max_deformation_at, serial.max_deformation_at);
        assert_eq!(parallel.max_von_mises, serial.max_von_mises);
        assert_eq!(parallel.max_von_mises_at, serial.max_von_mises_at);
    }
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

#[cfg(feature = "threads")]
#[test]
#[ignore = "release benchmark"]
fn release_thread_scaling_benchmark() {
    let case = bracket_case();
    let milliseconds = |duration: Duration| 1000.0 * duration.as_secs_f64();
    for threads in [1, 2, 4, 8] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let (dofs, timing, post_time, max_u, max_mises) = pool.install(|| {
            let (u, timing) = benchmark_solve(&case, true);
            let post_started = Instant::now();
            let result = post_process(&case.fe.nodes, &case.fe.tets, &u, [2000.0, 0.3, 0.0]);
            (
                u.len(),
                timing,
                post_started.elapsed(),
                result.max_deformation,
                result.max_von_mises,
            )
        });
        eprintln!(
            "solve_benchmark case=bracket threads={threads} tets={} dofs={dofs} iterations={} setup_ms={:.3} solve_ms={:.3} assembly_solve_total_ms={:.3} post_ms={:.3} max_u={max_u:.12} max_mises={max_mises:.12}",
            case.fe.tets.len(),
            timing.iterations,
            milliseconds(timing.setup),
            milliseconds(timing.solve),
            milliseconds(timing.setup + timing.solve),
            milliseconds(post_time),
        );
    }
}

#[test]
#[ignore = "release benchmark"]
fn buckling_time() {
    let case = bracket_case();
    let supports = Supports {
        fixed_faces: vec![case.fixed],
        ..Supports::default()
    };
    let solution = solve_linear_contact(
        &case.fe.nodes,
        &case.fe.tets,
        Faces::new(&case.fe.faces, &case.fe.quads),
        &case.fe.face_ids,
        &case.fe.locks,
        Some(&case.geometry),
        [2000.0, 0.3, 0.0],
        None,
        [0.0; 3],
        &supports,
        &[Load::Force {
            faces: vec![case.loaded],
            f: case.force.map(|value| -value),
        }],
        &mut |_, _, _, _| {},
    )
    .unwrap();
    let started = Instant::now();
    let result = feather_core::fem::analysis::buckling::check(
        &case.fe.nodes,
        &case.fe.tets,
        &[],
        &[],
        &vec![true; case.fe.tets.len()],
        1.0,
        [2000.0, 0.3, 0.0, INFILL_MODULUS_N],
        None,
        &solution.matrix,
        &solution.displacement,
        &solution.projectors,
        3,
        &mut |_, _, _, _| {},
    )
    .unwrap();
    eprintln!(
        "bracket checkBuckling: {:.3} s, factors {:?}",
        started.elapsed().as_secs_f64(),
        result.factors
    );
}

#[test]
fn bracket_back_contact_converges_without_penetration_or_tension() {
    let mut case = bracket_case();
    let linear = mesh(&case.geometry, &Params::default(), None, &mut |_, _| {}).unwrap();
    case.fe = tet10(&linear, &case.geometry, &Bvh::new(&case.geometry.mesh));
    let wall = (0..case.geometry.faces.len())
        .find(|&id| {
            case.geometry.faces[id].triangles.iter().all(|&triangle| {
                case.geometry.mesh.triangles[triangle as usize]
                    .iter()
                    .all(|&node| case.geometry.mesh.vertices[node as usize][0].abs() < 1e-12)
            })
        })
        .unwrap() as u32;
    let fixed = (0..case.geometry.faces.len())
        .filter(|&id| {
            case.geometry.faces[id].triangles.iter().all(|&triangle| {
                case.geometry.mesh.triangles[triangle as usize]
                    .iter()
                    .all(|&node| case.geometry.mesh.vertices[node as usize][0] <= 15.0)
            }) && {
                let area_normal =
                    case.geometry.faces[id]
                        .triangles
                        .iter()
                        .fold([0.0; 3], |sum, &triangle| {
                            let [a, b, c] = case.geometry.mesh.triangles[triangle as usize]
                                .map(|node| case.geometry.mesh.vertices[node as usize]);
                            let ab: [f64; 3] = std::array::from_fn(|axis| b[axis] - a[axis]);
                            let ac: [f64; 3] = std::array::from_fn(|axis| c[axis] - a[axis]);
                            [
                                sum[0] + ab[1] * ac[2] - ab[2] * ac[1],
                                sum[1] + ab[2] * ac[0] - ab[0] * ac[2],
                                sum[2] + ab[0] * ac[1] - ab[1] * ac[0],
                            ]
                        });
                area_normal.iter().map(|v| v * v).sum::<f64>() < 1.0
            }
        })
        .map(|id| id as u32)
        .collect::<Vec<_>>();
    let load = (0..case.geometry.faces.len())
        .filter(|&id| {
            case.geometry.faces[id].triangles.iter().all(|&triangle| {
                case.geometry.mesh.triangles[triangle as usize]
                    .iter()
                    .all(|&node| case.geometry.mesh.vertices[node as usize][2].abs() < 1e-12)
            })
        })
        .max_by_key(|&id| case.geometry.faces[id].triangles.len())
        .unwrap() as u32;
    assert_eq!(fixed.len(), 2);
    let supports = Supports {
        fixed_faces: fixed,
        lift_faces: vec![wall],
        ..Supports::default()
    };
    let mut last = (String::new(), 0, f64::NAN);
    let result = solve_linear_contact(
        &case.fe.nodes,
        &case.fe.tets,
        Faces::new(&case.fe.faces, &case.fe.quads),
        &case.fe.face_ids,
        &case.fe.locks,
        Some(&case.geometry),
        [2000.0, 0.3, 0.0],
        None,
        [0.0; 3],
        &supports,
        &[Load::Pressure {
            faces: vec![load],
            p: -0.1,
        }],
        &mut |stage, iteration, residual, _| {
            if stage != last.0 {
                if !last.0.is_empty() {
                    eprintln!("{}: iteration={} residual={:.3e}", last.0, last.1, last.2);
                }
                last.0 = stage.to_string();
            }
            last.1 = iteration;
            last.2 = residual;
        },
    );
    eprintln!("{}: iteration={} residual={:.3e}", last.0, last.1, last.2);
    let result = result.unwrap();
    assert!(result.displacement.iter().all(|value| value.is_finite()));
    let size = (0..3)
        .map(|axis| {
            let (lo, hi) = case
                .fe
                .nodes
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), point| {
                    (lo.min(point[axis]), hi.max(point[axis]))
                });
            (hi - lo).powi(2)
        })
        .sum::<f64>()
        .sqrt();
    let wall_faces: Vec<usize> = case
        .fe
        .face_ids
        .iter()
        .enumerate()
        .filter_map(|(index, &id)| (id == wall).then_some(index))
        .collect();
    for &index in &wall_faces {
        assert!(result.gaps[index] <= 1e-9 * size);
        if result.active[index] {
            assert!(result.forces[index] >= -1e-9, "tension on face {index}");
        }
        for &node in &case.fe.faces[index] {
            let penetration = -result.displacement[3 * node as usize];
            assert!(
                penetration <= 1e-9 * size,
                "penetration at node {node}: {penetration}"
            );
        }
    }
    let material = [2000.0, 0.3, 0.0];
    let loads = [Load::Pressure {
        faces: vec![load],
        p: -0.1,
    }];
    let matrix = BsrMatrix::assemble(
        &case.fe.nodes,
        &case.fe.tets,
        &isotropic_d(material[0], material[1]),
    );
    let f = load_vector(
        &case.fe.nodes,
        &case.fe.tets,
        Faces::new(&case.fe.faces, &case.fe.quads),
        &case.fe.face_ids,
        &case.fe.locks,
        Some(&case.geometry),
        1.0,
        material[2],
        [0.0; 3],
        &loads,
    );
    let mut reaction = matrix.mat_vec(&result.displacement);
    for (reaction, load) in reaction.iter_mut().zip(&f) {
        *reaction -= load;
    }
    let mut supported = vec![false; case.fe.nodes.len()];
    let mut fixed_nodes = vec![false; case.fe.nodes.len()];
    for ((face, &id), &active) in case
        .fe
        .faces
        .iter()
        .zip(&case.fe.face_ids)
        .zip(&result.active)
    {
        if supports.fixed_faces.contains(&id) {
            for &node in face {
                supported[node as usize] = true;
                fixed_nodes[node as usize] = true;
            }
        } else if id == wall && active {
            for &node in face {
                supported[node as usize] = true;
            }
        }
    }
    let load_norm = f.iter().map(|value| value * value).sum::<f64>().sqrt();
    let free_residual = reaction
        .as_chunks::<3>()
        .0
        .iter()
        .zip(&supported)
        .filter(|(_, supported)| !**supported)
        .flat_map(|(node, _)| node)
        .map(|value| value * value)
        .sum::<f64>()
        .sqrt();
    assert!(
        free_residual <= 1e-3 * load_norm,
        "free-node residual: {free_residual}"
    );
    for &index in &wall_faces {
        for &node in &case.fe.faces[index] {
            let node = node as usize;
            if fixed_nodes[node] {
                continue;
            }
            let gap = -result.displacement[3 * node];
            let force = reaction[3 * node];
            if gap < -1e-9 * size {
                assert!(
                    force.abs() <= 1e-3 * load_norm,
                    "reaction {force} at open node {node}"
                );
            } else {
                assert!(
                    force >= -1e-6 * load_norm,
                    "tension at node {node}: force {force}, gap {gap}"
                );
            }
        }
    }
    for axis in 0..3 {
        let applied = f.iter().skip(axis).step_by(3).sum::<f64>();
        let support_reaction = reaction
            .iter()
            .skip(axis)
            .step_by(3)
            .enumerate()
            .filter(|(node, _)| supported[*node])
            .map(|(_, value)| value)
            .sum::<f64>();
        let imbalance = support_reaction + applied;
        assert!(
            imbalance.abs() <= 1e-3 * load_norm,
            "load imbalance on axis {axis}: {imbalance}"
        );
    }
    let active = wall_faces
        .iter()
        .filter(|&&index| result.active[index])
        .count();
    eprintln!(
        "default bracket contact: {active}/{} active TRI6 faces",
        wall_faces.len()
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
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        material,
        [0.0; 3],
        &supports,
        &loads,
        &mut |iteration, _, _| iterations = iteration,
    )
    .unwrap();
    const BLOCK_JACOBI_ITERATIONS: usize = 1002;
    const EXPECTED_ITERATIONS: usize = 92;
    assert!(5 * iterations < BLOCK_JACOBI_ITERATIONS);
    assert!(
        50 * iterations.abs_diff(EXPECTED_ITERATIONS) <= EXPECTED_ITERATIONS,
        "bracket iterations {iterations} differ from {EXPECTED_ITERATIONS} by more than 2%"
    );
    let result = post_process(&fe.nodes, &fe.tets, &displacement, material);
    const DELAUNAY_MAX_DEFORMATION: f64 = 0.5978082152022259;
    const DELAUNAY_MAX_VON_MISES: f64 = 2.0646641333786837;
    assert!(
        (result.max_deformation - DELAUNAY_MAX_DEFORMATION).abs()
            <= 0.005 * DELAUNAY_MAX_DEFORMATION,
        "maximum deformation {}",
        result.max_deformation
    );
    assert!(
        (result.max_von_mises - DELAUNAY_MAX_VON_MISES).abs() <= 0.005 * DELAUNAY_MAX_VON_MISES,
        "maximum von Mises {}",
        result.max_von_mises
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
