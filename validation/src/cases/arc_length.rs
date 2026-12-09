use std::f64::consts::PI;

use super::linear::SIDE;
use super::{
    Case, Level, Nonlinear, POISSON, Quantity, YOUNG, add_traction, level, solve_nonlinear,
};
use crate::meshes::{Family, X0, X1, bar};

const SPAN: f64 = 40.0 * SIDE;
const WIDTH: f64 = 2.0 * SIDE;
/// Initial rise over the radius of gyration. Above 4 the arch snaps through. Below
/// `√32.7 = 5.72` the compression stays below the antisymmetric buckling load.
const RISE: f64 = 5.0;
const TOP: u32 = 6;

fn gyration() -> f64 {
    SIDE / 12f64.sqrt()
}

/// The load amplitude `q₀` of the dimensionless load `Q = 2q₀/(EIk⁴r)`, `k = 2π/L`.
fn line_load(load: f64) -> f64 {
    let stiffness = YOUNG * WIDTH * SIDE.powi(3) / 12.0;
    load * stiffness * (2.0 * PI / SPAN).powi(4) * gyration() / 2.0
}

/// Dimensionless load at the dimensionless amplitude `η/r` of the clamped arch.
fn load(amplitude: f64) -> f64 {
    RISE - amplitude + amplitude * (RISE * RISE - amplitude * amplitude) / 16.0
}

/// The 2 limit points are at `η/r = ±√((ē² − 16)/3)`.
fn limit(sign: f64) -> f64 {
    load(sign * ((RISE * RISE - 16.0) / 3.0).sqrt())
}

pub fn cases() -> Vec<Case> {
    vec![Case {
        id: "AL-1",
        physics: "arc_length",
        title: "Snap-through of a shallow clamped arch",
        parameters: vec![
            ("E", YOUNG),
            ("nu", POISSON),
            ("h", SIDE),
            ("b", WIDTH),
            ("L", SPAN),
            ("e", RISE * gyration()),
            ("q0", line_load(2.0 * RISE)),
        ],
        quantities: vec![
            Quantity {
                name: "upper_limit",
                reference: line_load(limit(1.0)),
                expected_rate: None,
                limit: 0.05,
            },
            Quantity {
                name: "lower_limit",
                reference: line_load(limit(-1.0)),
                expected_rate: None,
                limit: 0.05,
            },
            Quantity {
                name: "apex_deflection",
                reference: 2.0 * RISE * gyration(),
                expected_rate: None,
                limit: 0.02,
            },
        ],
        base: 1,
        levels: [2, 2, 2, 2, 0],
        notes: [None; 5],
        curve: &["q0", "apex_deflection"],
        reference_curve: (0..=60)
            .map(|i| {
                let amplitude = RISE * (1.0 - i as f64 / 30.0);
                vec![line_load(load(amplitude)), (RISE - amplitude) * gyration()]
            })
            .collect(),
        run: arch,
    }]
}

/// A bar `L × b × h` with its nodes moved up by `e(1 − cos 2πx/L)/2`, clamped on the 2 end
/// faces. The load `q₀ cos(2πx/L)` per length acts along `z` on the top face: down in the
/// middle half, up near the ends.
fn arch(family: Family, n: usize) -> Result<Level, String> {
    let mut mesh = bar(family, [SPAN, WIDTH, SIDE], [40 * n, 2 * n, n])?;
    let rise = RISE * gyration();
    for node in &mut mesh.nodes {
        node[2] += 0.5 * rise * (1.0 - (2.0 * PI * node[0] / SPAN).cos());
    }
    let tolerance = 1e-6 * SPAN;
    let apex: Vec<usize> = (0..mesh.nodes.len())
        .filter(|&node| {
            let [x, _, z] = mesh.nodes[node];
            (x - 0.5 * SPAN).abs() < tolerance && (z - 0.5 * SIDE - rise).abs() < tolerance
        })
        .collect();
    if apex.is_empty() {
        return Err("The mesh has no node on the apex line.".to_string());
    }
    let q0 = line_load(2.0 * RISE);
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    add_traction(&mesh, TOP, &mut f, |point, normal| {
        [
            0.0,
            0.0,
            q0 * (2.0 * PI * point[0] / SPAN).cos() * normal[2].abs() / WIDTH,
        ]
    });
    let kind = Nonlinear {
        large_rotation: true,
        large_strain: false,
        hardening: None,
        arc_length: true,
    };
    let measure = |u: &[f64]| {
        vec![-apex.iter().map(|&node| u[3 * node + 2]).sum::<f64>() / apex.len() as f64]
    };
    let solution = solve_nonlinear(&mesh, &[X0, X1], &[], &f, &[], &kind, q0, &measure)?;
    let loads: Vec<f64> = solution.curve.iter().map(|row| row[0]).collect();
    let peak = loads
        .windows(2)
        .position(|pair| pair[1] < pair[0])
        .unwrap_or(loads.len() - 1);
    let lower = loads[peak..].iter().copied().fold(f64::INFINITY, f64::min);
    let values = vec![loads[peak], lower, measure(&solution.displacement)[0]];
    Ok(level(&mesh, n, &solution, values))
}
