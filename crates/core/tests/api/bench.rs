#![cfg(feature = "threads")]

use std::io::Write;

fn env(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.into())
}

/// Runs one benchmark case in a Rayon pool of `FEATHER_THREADS` threads and appends one JSON
/// line to `FEATHER_OUT` (default: standard output).
#[test]
#[ignore = "release benchmark"]
fn bench_case() {
    let threads: usize = env("FEATHER_THREADS", "1").parse().unwrap();
    let case = env("FEATHER_CASE", "E");
    let size = env("FEATHER_SIZE", "3.5k");
    let commit = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_default();
    let tangent = env("FEATHER_TANGENT", "cpu");
    let solver = env("FEATHER_SOLVER", "cpu");
    let stl = include_bytes!("../../../../assets/cylinder.stl");
    let (record, adapter) = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap()
        .install(|| run(stl, &case, &size, &tangent, &solver));
    let mut variant = env("FEATHER_VARIANT", "baseline");
    if tangent != "cpu" {
        variant = format!("{variant}-{tangent}");
    }
    if solver != "cpu" {
        variant = format!("{variant}-solver-{solver}");
    }
    let line = format!(
        "{{\"platform\":\"native\",\"variant\":\"{variant}\",\"commit\":\"{commit}\",\"tangent\":\"{tangent}\",\"solver\":\"{solver}\",\"adapter\":{adapter:?},{}\n",
        &record[1..]
    );
    match std::env::var("FEATHER_OUT") {
        Ok(path) => std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap()
            .write_all(line.as_bytes())
            .unwrap(),
        Err(_) => print!("{line}"),
    }
}

/// The record and the GPU adapter name. The GPU device lives in the thread that runs the case.
fn run(stl: &[u8], case: &str, size: &str, tangent: &str, solver: &str) -> (String, String) {
    if tangent == "cpu" && solver == "cpu" {
        return (
            feather_core::bench::run(stl, case, size).unwrap(),
            String::new(),
        );
    }
    #[cfg(feature = "gpu")]
    return pollster::block_on(async {
        let adapter = feather_core::gpu::init().await.expect("No GPU adapter.");
        let record = feather_core::bench::run_async(
            stl.into(),
            case.into(),
            size.into(),
            tangent.into(),
            solver.into(),
        );
        let record = record.await.unwrap();
        feather_core::gpu::close();
        (record, adapter)
    });
    #[cfg(not(feature = "gpu"))]
    panic!("FEATHER_TANGENT={tangent} and FEATHER_SOLVER={solver} need the features threads,gpu.");
}

#[cfg(feature = "gpu")]
fn field(record: &str, name: &str) -> f64 {
    let start = record.rfind(&format!("\"{name}\":")).unwrap() + name.len() + 3;
    let end = start + record[start..].find([',', '}']).unwrap();
    record[start..end].parse().unwrap()
}

#[cfg(feature = "gpu")]
#[test]
fn gpu_solver_check_values_match_the_cpu_solver() {
    let stl = include_bytes!("../../../../assets/cylinder.stl");
    for case in ["E", "PL", "PLC"] {
        let cpu = feather_core::bench::run(stl, case, "3.5k").unwrap();
        let gpu = pollster::block_on(async {
            if let Err(error) = feather_core::gpu::init().await {
                eprintln!("Test skipped. There is no GPU adapter: {error}");
                return None;
            }
            let record = feather_core::bench::run_async(
                stl.to_vec(),
                case.into(),
                "3.5k".into(),
                "cpu".into(),
                "mixed".into(),
            );
            let record = record.await.unwrap();
            feather_core::gpu::close();
            Some(record)
        });
        let Some(gpu) = gpu else { return };
        for name in ["max_displacement", "max_von_mises", "max_plastic_strain"] {
            let (expected, actual) = (field(&cpu, name), field(&gpu, name));
            let difference = (actual - expected).abs() / expected.abs().max(1e-12);
            eprintln!("{case} {name}: {actual} and {expected}, relative difference {difference:e}");
            assert!(difference < 1e-4, "{case} {name}: {actual} != {expected}");
        }
        eprintln!(
            "{case}: {} and {} Newton, {} and {} PCG iterations",
            field(&gpu, "newton"),
            field(&cpu, "newton"),
            field(&gpu, "pcg"),
            field(&cpu, "pcg")
        );
    }
}
