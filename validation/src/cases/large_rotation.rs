use std::f64::consts::PI;

use feather_core::fem::model::loads::Load;

use super::linear::SIDE;
use super::{
    Case, Level, Nonlinear, POISSON, Quantity, YOUNG, level, sliding_root, solve_nonlinear,
    surface_mean,
};
use crate::meshes::{Family, X0, X1, bar};

const SLENDERNESS: f64 = 20.0;
const LENGTH: f64 = SLENDERNESS * SIDE;
/// Tip rotation at the full load: a quarter circle.
const ANGLE: f64 = PI / 2.0;
const MIX_STALL: &str = "At n = 2 the solve stops at 95 % of the moment. Near the converged state of a \
                         load step, the linear solve of the nonsymmetric tangent of the follower \
                         moment stops at a relative residual of approximately 0.1. Thus each load \
                         step is cut, and the step becomes too small. The levels n = 2 and n = 4 \
                         are not in the results.";

fn bending_stiffness() -> f64 {
    YOUNG * SIDE.powi(4) / 12.0
}

/// Tip displacement of the beam bent to a circle arc of angle `θ = ML/(EI)`.
fn tip(angle: f64) -> [f64; 2] {
    if angle == 0.0 {
        return [0.0; 2];
    }
    [
        LENGTH * (angle.sin() / angle - 1.0),
        LENGTH * (1.0 - angle.cos()) / angle,
    ]
}

pub fn cases() -> Vec<Case> {
    let moment = ANGLE * bending_stiffness() / LENGTH;
    let [x, z] = tip(ANGLE);
    vec![Case {
        id: "LR-1",
        physics: "large_rotation",
        title: "Slender cantilever bent by a tip moment",
        parameters: vec![
            ("E", YOUNG),
            ("nu", POISSON),
            ("a", SIDE),
            ("L", LENGTH),
            ("M", moment),
            ("theta", ANGLE),
        ],
        quantities: vec![
            Quantity {
                name: "tip_x",
                reference: x,
                expected_rate: None,
                limit: 0.01,
            },
            Quantity {
                name: "tip_z",
                reference: z,
                expected_rate: None,
                limit: 2e-3,
            },
        ],
        base: 1,
        levels: [3, 3, 3, 1, 0],
        notes: [None, None, None, Some(MIX_STALL), None],
        curve: &["moment", "tip_x", "tip_z"],
        reference_curve: (0..=20)
            .map(|i| {
                let angle = ANGLE * i as f64 / 20.0;
                [
                    vec![angle * bending_stiffness() / LENGTH],
                    tip(angle).to_vec(),
                ]
                .concat()
            })
            .collect(),
        run: cantilever,
    }]
}

/// The moment about `−y` turns the tip face toward `+z`. The tip position is relative to the root.
fn cantilever(family: Family, n: usize) -> Result<Level, String> {
    let mut mesh = bar(
        family,
        [LENGTH, SIDE, SIDE],
        [SLENDERNESS as usize * n, n, n],
    )?;
    let sliding = sliding_root(&mut mesh, SIDE);
    let moment = ANGLE * bending_stiffness() / LENGTH;
    let loads = [Load::Moment {
        faces: vec![X1],
        m: [0.0, -moment, 0.0],
    }];
    let kind = Nonlinear {
        large_rotation: true,
        large_strain: false,
        hardening: None,
        arc_length: false,
    };
    let measure = |u: &[f64]| {
        [0, 2]
            .map(|i| {
                surface_mean(&mesh, X1, u, |_, _, u| u[i])
                    - surface_mean(&mesh, X0, u, |_, _, u| u[i])
            })
            .to_vec()
    };
    let f = vec![0.0; 3 * mesh.nodes.len()];
    let solution = solve_nonlinear(&mesh, &[], &sliding, &f, &loads, &kind, moment, &measure)?;
    let values = measure(&solution.displacement);
    Ok(level(&mesh, n, &solution, values))
}
