use feather_core::fem::model::loads::Load;
use feather_core::fem::model::supports::Contact;

use super::linear::{AREA, BAR_LENGTH, SIDE};
use super::{
    Case, Level, POISSON, Quantity, YOUNG, app_input, level, sample, solve_app, stress,
    surface_mean,
};
use crate::meshes::{Family, X0, X1, X2, X3, Y0, Z0, bar_pair};

/// More than the bounding-box diagonal / 1000, so `fuse_gaps` does not join the 2 bars.
const GAP: f64 = 0.5;
const FORCE: f64 = 4000.0;

pub fn cases() -> Vec<Case> {
    let contact = (FORCE - GAP * YOUNG * AREA / BAR_LENGTH) / 2.0;
    vec![Case {
        id: "CT-1",
        physics: "contact",
        title: "2 bars close a gap",
        parameters: vec![
            ("E", YOUNG),
            ("nu", POISSON),
            ("a", SIDE),
            ("L", BAR_LENGTH),
            ("g", GAP),
            ("P", FORCE),
        ],
        quantities: vec![
            Quantity {
                name: "end_displacement",
                reference: (FORCE - contact) * BAR_LENGTH / (YOUNG * AREA),
                expected_rate: None,
                limit: 5e-6,
            },
            Quantity {
                name: "contact_force",
                reference: contact,
                expected_rate: None,
                limit: 1e-5,
            },
            Quantity {
                name: "stress",
                reference: -contact / AREA,
                expected_rate: None,
                limit: 2e-6,
            },
        ],
        base: 1,
        levels: [4; 5],
        notes: [None; 5],
        curve: &[],
        reference_curve: Vec::new(),
        run: gap,
    }]
}

/// Each bar has a homogeneous uniaxial stress. The far ends and the planes `y = 0` and `z = 0`
/// slide, so the 2 bars do not move as rigid bodies before the contact closes.
fn gap(family: Family, n: usize) -> Result<Level, String> {
    let mesh = bar_pair(family, [BAR_LENGTH, SIDE, SIDE], GAP, [5 * n, n, n])?;
    let sliding = [
        (X0, [1.0, 0.0, 0.0]),
        (X3, [1.0, 0.0, 0.0]),
        (Y0, [0.0, 1.0, 0.0]),
        (Z0, [0.0, 0.0, 1.0]),
    ];
    let mut input = app_input(&mesh, &[], &sliding, &[], &[X1, X2])?;
    input.0.contacts.push(Contact {
        faces: mesh.app_ids(X1),
        b_faces: mesh.app_ids(X2),
        ..Contact::default()
    });
    let force = Load::Force {
        faces: mesh.app_ids(X1),
        f: [FORCE, 0.0, 0.0],
    };
    let solution = solve_app(&mesh, &input, &[force], (YOUNG, POISSON, None))?;
    let u = &solution.displacement;
    let end = surface_mean(&mesh, X1, u, |_, _, u| u[0]);
    let pushed: f64 = solution
        .pairs
        .iter()
        .filter(|pair| pair.active)
        .map(|pair| pair.force)
        .sum();
    // On a side face: the hex centres are the singular apexes of the pyramids.
    let middle = [1.5 * BAR_LENGTH + GAP, SIDE / 2.0, 0.0];
    let sigma = stress(&sample(&mesh, u, middle)?);
    Ok(level(&mesh, n, &solution, vec![end, pushed, sigma[0][0]]))
}
