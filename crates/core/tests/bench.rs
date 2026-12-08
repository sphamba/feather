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
    let record = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap()
        .install(|| {
            feather_core::bench::run(include_bytes!("../../../assets/cylinder.stl"), &case, &size)
        })
        .unwrap();
    let line = format!(
        "{{\"platform\":\"native\",\"variant\":\"{}\",\"commit\":\"{commit}\",{}\n",
        env("FEATHER_VARIANT", "baseline"),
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
