use std::f64::consts::PI;
use std::time::Instant;

use feather_core::fem::Faces;
use feather_core::fem::analysis::modal::check;

use super::{Case, Level, POISSON, Quantity, Solution, YOUNG, app_supports, constraints, level};
use crate::meshes::{Family, X0, bar};

const WIDTH: f64 = 10.0;
const DEPTH: f64 = 1.5 * WIDTH;
const LENGTH: f64 = 20.0 * WIDTH;
const DENSITY: f64 = 1.2e-9;

/// Euler-Bernoulli frequency of the fixed-free beam about the weak axis, with the root `beta`
/// of `1 + cos(beta) cosh(beta) = 0`.
fn frequency(beta: f64) -> f64 {
    let stiffness = YOUNG * DEPTH * WIDTH.powi(3) / 12.0;
    beta * beta / (2.0 * PI * LENGTH * LENGTH) * (stiffness / (DENSITY * WIDTH * DEPTH)).sqrt()
}

pub fn cases() -> Vec<Case> {
    vec![Case {
        id: "MD-1",
        physics: "modal",
        title: "Free vibration of a cantilever",
        parameters: vec![
            ("E", YOUNG),
            ("nu", POISSON),
            ("rho", DENSITY),
            ("b", WIDTH),
            ("h", DEPTH),
            ("L", LENGTH),
        ],
        quantities: vec![
            Quantity {
                name: "frequency_1",
                reference: frequency(1.875_104_068_711_961),
                expected_rate: None,
                limit: 0.01,
            },
            Quantity {
                name: "frequency_2",
                reference: frequency(4.694_091_132_974_175),
                expected_rate: None,
                limit: 0.01,
            },
        ],
        base: 1,
        levels: [4; 5],
        notes: [None; 5],
        curve: &[],
        reference_curve: Vec::new(),
        run: cantilever,
    }]
}

/// The first and the third mode are the first 2 bending modes about the weak axis. The second
/// mode bends about the strong axis.
fn cantilever(family: Family, n: usize) -> Result<Level, String> {
    let started = Instant::now();
    let mesh = bar(family, [LENGTH, WIDTH, DEPTH], [20 * n, n, n])?;
    let material = [YOUNG, POISSON, DENSITY, 1.0];
    let progress = &mut |_: &str, _, _, _| {};
    let modal = match &mesh.app {
        Some(app) => check(
            &mesh.nodes,
            &mesh.tets,
            &mesh.prisms,
            &mesh.pyramids,
            &app.raw_cells,
            Faces::new(&app.faces, &app.quads),
            &app.face_ids,
            &app.locks,
            Some(&app.geometry),
            &app_supports(&mesh, &[X0], &[]),
            app.infill,
            material,
            None,
            3,
            progress,
        )?,
        None => {
            let (supports, faces, face_ids) = constraints(&mesh, &[X0], &[]);
            check(
                &mesh.nodes,
                &mesh.tets,
                &mesh.prisms,
                &mesh.pyramids,
                &vec![true; mesh.tets.len()],
                Faces::tri6(&faces),
                &face_ids,
                &[],
                None,
                &supports,
                1.0,
                material,
                None,
                3,
                progress,
            )?
        }
    };
    let [first, _, second] = modal.frequencies[..] else {
        return Err("The check did not find 3 modes.".to_string());
    };
    let solution = Solution {
        seconds: started.elapsed().as_secs_f64(),
        ..Solution::default()
    };
    Ok(level(&mesh, n, &solution, vec![first, second]))
}
