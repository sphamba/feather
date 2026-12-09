use feather_core::fem::supports::Displacement;

use super::linear::{AREA, BEAM_LENGTH, SHEAR, SIDE};
use super::{Case, Level, POISSON, Quantity, YOUNG, app_supports, level, solve_app};
use crate::meshes::{Family, X0, X1, bar};

/// The tip force of LE-2. The set tip deflection is the beam deflection under this force.
const FORCE: f64 = 10.0;

/// The tip deflection per unit tip force of a Timoshenko cantilever.
fn compliance() -> f64 {
    let inertia = SIDE.powi(4) / 12.0;
    BEAM_LENGTH.powi(3) / (3.0 * YOUNG * inertia) + BEAM_LENGTH / (5.0 / 6.0 * SHEAR * AREA)
}

pub fn cases() -> Vec<Case> {
    vec![Case {
        id: "DC-1",
        physics: "linear",
        title: "Cantilever with a set tip deflection",
        parameters: vec![
            ("E", YOUNG),
            ("nu", POISSON),
            ("a", SIDE),
            ("L", BEAM_LENGTH),
            ("delta", FORCE * compliance()),
            ("kappa", 5.0 / 6.0),
        ],
        quantities: vec![Quantity {
            name: "reaction_force",
            reference: FORCE,
            expected_rate: None,
            limit: 0.05,
        }],
        base: 1,
        levels: [0, 0, 0, 0, 4],
        notes: [None; 5],
        curve: &[],
        reference_curve: Vec::new(),
        run: tip_deflection,
    }]
}

/// The LE-2 cantilever with a Free displacement item on the tip face in place of the force.
fn tip_deflection(family: Family, n: usize) -> Result<Level, String> {
    let mesh = bar(family, [BEAM_LENGTH, SIDE, SIDE], [10 * n, n, n])?;
    let mut supports = app_supports(&mesh, &[X0], &[]);
    supports.displacements.push(Displacement {
        faces: mesh.app_ids(X1),
        value: [0.0, 0.0, FORCE * compliance()],
        ..Displacement::default()
    });
    let solution = solve_app(&mesh, &supports, &[], (YOUNG, POISSON, None))?;
    let reaction = solution
        .reactions
        .first()
        .ok_or("The solve gave no reaction.")?[2];
    Ok(level(&mesh, n, &solution, vec![reaction]))
}
