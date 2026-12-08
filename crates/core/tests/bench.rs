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
    let stl = include_bytes!("../../../assets/cylinder.stl");
    let (record, adapter) = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap()
        .install(|| run(stl, &case, &size, &tangent));
    let variant = match tangent.as_str() {
        "cpu" => env("FEATHER_VARIANT", "baseline"),
        _ => format!("{}-{tangent}", env("FEATHER_VARIANT", "baseline")),
    };
    let line = format!(
        "{{\"platform\":\"native\",\"variant\":\"{variant}\",\"commit\":\"{commit}\",\"tangent\":\"{tangent}\",\"adapter\":{adapter:?},{}\n",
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
fn run(stl: &[u8], case: &str, size: &str, tangent: &str) -> (String, String) {
    if tangent == "cpu" {
        return (
            feather_core::bench::run(stl, case, size).unwrap(),
            String::new(),
        );
    }
    #[cfg(feature = "gpu")]
    return pollster::block_on(async {
        let adapter = feather_core::gpu::init().await.expect("No GPU adapter.");
        let record =
            feather_core::bench::run_async(stl.into(), case.into(), size.into(), tangent.into());
        let record = record.await.unwrap();
        feather_core::gpu::close();
        (record, adapter)
    });
    #[cfg(not(feature = "gpu"))]
    panic!("FEATHER_TANGENT={tangent} needs the features threads,gpu.");
}
