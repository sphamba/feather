use std::f64::consts::PI;

use feather_core::fem::loads::Load;

use super::linear::SIDE;
use super::{
    Case, Level, Nonlinear, POISSON, Quantity, YOUNG, level, solve_nonlinear, surface_mean,
};
use crate::meshes::{Family, X0, X1, bar};

const SLENDERNESS: f64 = 20.0;
const LENGTH: f64 = SLENDERNESS * SIDE;
/// Tip rotation at the full load: a quarter circle.
const ANGLE: f64 = PI / 2.0;
/// Face ids of the root nodes that hold the rigid body modes.
const LATERAL: u32 = 100;
const VERTICAL: u32 = 101;
const QUAD8_END: &str = "The end face has QUAD8 faces. The follower moment of the solver \
                         integrates only on TRI6 faces.";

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
            },
            Quantity {
                name: "tip_z",
                reference: z,
                expected_rate: None,
            },
        ],
        base: 1,
        levels: [3, 2, 0, 0],
        notes: [None, None, Some(QUAD8_END), Some(QUAD8_END)],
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

/// The moment about `−y` turns the tip face toward `+z`. The root face slides on `x = 0`, so it
/// is free to take the Poisson and anticlastic strains of pure bending. The 2 root nodes on
/// `y = a/2`, at `z = 0` and `z = a`, have `u_y = 0` in pure bending. They also hold `u_z` at
/// `z = 0`. The tip position is relative to the root.
fn cantilever(family: Family, n: usize) -> Result<Level, String> {
    let mut mesh = bar(
        family,
        [LENGTH, SIDE, SIDE],
        [SLENDERNESS as usize * n, n, n],
    )?;
    let root = |z: f64| {
        (0..mesh.nodes.len() as u32)
            .min_by(|&i, &j| {
                let distance = |node: u32| {
                    let [x, y, w] = mesh.nodes[node as usize];
                    x.abs() + (y - 0.5 * SIDE).abs() + (w - z).abs()
                };
                distance(i).total_cmp(&distance(j))
            })
            .unwrap()
    };
    let (bottom, top) = (root(0.0), root(SIDE));
    for (node, id) in [(bottom, LATERAL), (top, LATERAL), (bottom, VERTICAL)] {
        mesh.faces.push(vec![node; 6]);
        mesh.face_ids.push(id);
    }
    let sliding = [
        (X0, [1.0, 0.0, 0.0]),
        (LATERAL, [0.0, 1.0, 0.0]),
        (VERTICAL, [0.0, 0.0, 1.0]),
    ];
    let moment = ANGLE * bending_stiffness() / LENGTH;
    let loads = [Load::Moment {
        faces: vec![X1],
        m: [0.0, -moment, 0.0],
    }];
    let kind = Nonlinear {
        large_rotation: true,
        large_strain: false,
        hardening: None,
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
