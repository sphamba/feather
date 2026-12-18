#![cfg(feature = "threads")]

use std::time::Instant;

use feather_core::api::part::load_stl;
use feather_core::util::par::take_phases;

/// Meshes and solves one app asset with the wall, large rotation, large strain
/// and plasticity on, at `FEATHER_THREADS` threads (default 1).
#[test]
#[ignore = "release benchmark"]
fn parallel_phase_times() {
    let threads = std::env::var("FEATHER_THREADS").map_or(1, |value| value.parse().unwrap());
    let bytes = include_bytes!("../../../../assets/cylinder.stl");
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap()
        .install(|| {
            take_phases();
            feather_core::solver::pcg::reset_kernel_timing();
            let started = Instant::now();
            let mut part = load_stl(bytes).unwrap();
            let mut mesh = part
                .mesh(Some(1.2), Some(0.2), None, None, None, None, None)
                .unwrap();
            let mut meshed = started.elapsed();
            let rounds: usize =
                std::env::var("FEATHER_ROUNDS").map_or(2, |value| value.parse().unwrap());
            let mut solution = None;
            for round in 0..=rounds {
                if round > 0 {
                    let refining = Instant::now();
                    mesh = part
                        .refine(Some(1.2), Some(0.2), None, None, None, None, None)
                        .unwrap();
                    meshed += refining.elapsed();
                }
                eprintln!(
                    "round {round}: {} nodes, {:.3} s",
                    mesh.node_count(),
                    started.elapsed().as_secs_f64()
                );
                solution = Some(
                    part.solve(
                        vec![3500.0, 0.36, 1.24e-9, 50.0, 100.0],
                        vec![0.0; 3],
                        1.0,
                        vec![0],
                        vec![],
                        vec![],
                        vec![],
                        vec![],
                        vec![1],
                        vec![0],
                        vec![1.0, 0.0, 0.0, -6000.0],
                        None,
                        Some(1.2),
                        Some(0.2),
                        Some(true),
                        Some(true),
                        Some(true),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .unwrap(),
                );
            }
            let solution = solution.unwrap();
            let total = started.elapsed();
            eprintln!(
                "threads {threads}: {} nodes, {} tets, {} prisms, {} pyramids",
                mesh.node_count(),
                mesh.tet_count(),
                mesh.prism_count(),
                mesh.pyramid_count()
            );
            eprintln!("kernels {:?}", feather_core::solver::pcg::kernel_timing());
            for (name, time) in take_phases() {
                eprintln!("phase {name}: {:.3} s", time.as_secs_f64());
            }
            eprintln!(
                "mesh {:.3} s, solve {:.3} s, total {:.3} s",
                meshed.as_secs_f64(),
                (total - meshed).as_secs_f64(),
                total.as_secs_f64()
            );
            eprintln!(
                "max |u| {:.9}, max Mises {:.9}, max plastic {:.9}, iterations {}, load {}",
                solution.max_deformation(),
                solution.max_von_mises(),
                solution.max_plastic_strain(),
                solution.iterations(),
                solution.load_fraction()
            );
            assert!(solution.max_plastic_strain() > 0.0);
        });
}
