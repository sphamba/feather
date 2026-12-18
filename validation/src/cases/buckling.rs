use std::f64::consts::PI;
use std::time::Instant;

use feather_core::fem::analysis::buckling::check;
use feather_core::fem::model::loads::Load;

use super::linear::SHEAR;
use super::{Case, Level, POISSON, Quantity, YOUNG, add_traction, level, solve};
use crate::meshes::{Family, X0, X1, bar};

const WIDTH: f64 = 10.0;
const DEPTH: f64 = 1.5 * WIDTH;
const LENGTH: f64 = 20.0 * WIDTH;

/// Euler load of the fixed-free column about the weak axis, with the Engesser shear correction.
fn critical_load() -> f64 {
    let euler = PI * PI * YOUNG * DEPTH * WIDTH.powi(3) / 12.0 / (4.0 * LENGTH * LENGTH);
    euler / (1.0 + euler / (5.0 / 6.0 * SHEAR * WIDTH * DEPTH))
}

pub fn cases() -> Vec<Case> {
    vec![Case {
        id: "BK-1",
        physics: "buckling",
        title: "Fixed-free column under an axial force",
        parameters: vec![
            ("E", YOUNG),
            ("nu", POISSON),
            ("b", WIDTH),
            ("h", DEPTH),
            ("L", LENGTH),
            ("kappa", 5.0 / 6.0),
        ],
        quantities: vec![Quantity {
            name: "critical_load",
            reference: critical_load(),
            expected_rate: None,
            limit: 0.02,
        }],
        base: 1,
        levels: [4; 5],
        notes: [None; 5],
        curve: &[],
        reference_curve: Vec::new(),
        run: column,
    }]
}

/// The load factor of a unit axial force is the critical load.
fn column(family: Family, n: usize) -> Result<Level, String> {
    let started = Instant::now();
    let mesh = bar(family, [LENGTH, WIDTH, DEPTH], [20 * n, n, n])?;
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    add_traction(&mesh, X1, &mut f, |_, _| [-1.0 / (WIDTH * DEPTH), 0.0, 0.0]);
    let force = Load::Force {
        faces: mesh.app_ids(X1),
        f: [-1.0, 0.0, 0.0],
    };
    let mut solution = solve(&mesh, &[X0], &[], &f, &[force])?;
    let buckling = check(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &vec![true; mesh.tets.len()],
        1.0,
        [YOUNG, POISSON, 0.0, 1.0],
        None,
        solution.matrix.as_ref().ok_or("No stiffness matrix.")?,
        &solution.displacement,
        &solution.projectors,
        2,
        &mut |_, _, _, _| {},
    )?;
    let factor = *buckling.factors.first().ok_or("No buckling mode.")?;
    solution.seconds = started.elapsed().as_secs_f64();
    Ok(level(&mesh, n, &solution, vec![factor]))
}
