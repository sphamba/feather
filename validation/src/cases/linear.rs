use std::f64::consts::PI;

use feather_core::fem::loads::Load;

use super::{
    Case, Level, POISSON, Quantity, YOUNG, add_traction, level, sample, solve, stress, surface_mean,
};
use crate::meshes::{Family, INNER, X0, X1, Y0, Z0, bar, dot, sphere, unit};

pub const SHEAR: f64 = YOUNG / (2.0 * (1.0 + POISSON));
pub const SIDE: f64 = 10.0;
pub const AREA: f64 = SIDE * SIDE;
pub const BAR_LENGTH: f64 = 50.0;
const BAR_FORCE: f64 = 1000.0;
pub const BEAM_LENGTH: f64 = 100.0;
const BEAM_FORCE: f64 = 10.0;
/// Sections of the centroid line far from the clamp and the loaded end. Each level has hex faces
/// there.
const BEND_START: f64 = 0.3 * BEAM_LENGTH;
const BEND_END: f64 = 0.7 * BEAM_LENGTH;
const SHAFT_LENGTH: f64 = 100.0;
const TORQUE: f64 = 1000.0;
pub const INNER_RADIUS: f64 = 10.0;
pub const OUTER_RADIUS: f64 = 20.0;
const PRESSURE: f64 = 10.0;

pub fn cases() -> Vec<Case> {
    let inertia = SIDE.powi(4) / 12.0;
    let (k1, k2) = torsion_factors();
    let shell = PRESSURE * INNER_RADIUS.powi(3) / (OUTER_RADIUS.powi(3) - INNER_RADIUS.powi(3));
    vec![
        Case {
            id: "LE-1",
            physics: "linear",
            title: "Bar in tension",
            parameters: vec![
                ("E", YOUNG),
                ("nu", POISSON),
                ("a", SIDE),
                ("L", BAR_LENGTH),
                ("P", BAR_FORCE),
            ],
            quantities: vec![
                Quantity {
                    name: "end_displacement",
                    reference: BAR_FORCE * BAR_LENGTH / (YOUNG * AREA),
                    expected_rate: None,
                },
                Quantity {
                    name: "stress",
                    reference: BAR_FORCE / AREA,
                    expected_rate: None,
                },
            ],
            base: 1,
            levels: [4, 4, 4, 4, 0],
            notes: [None; 5],
            curve: &[],
            reference_curve: Vec::new(),
            run: tension,
        },
        Case {
            id: "LE-2",
            physics: "linear",
            title: "Cantilever with a tip shear force",
            parameters: vec![
                ("E", YOUNG),
                ("nu", POISSON),
                ("a", SIDE),
                ("L", BEAM_LENGTH),
                ("P", BEAM_FORCE),
                ("kappa", 5.0 / 6.0),
            ],
            quantities: vec![
                // The clamped solid is stiffer than the shear term of the beam formula.
                Quantity {
                    name: "tip_deflection",
                    reference: BEAM_FORCE * BEAM_LENGTH.powi(3) / (3.0 * YOUNG * inertia)
                        + BEAM_FORCE * BEAM_LENGTH / (5.0 / 6.0 * SHEAR * AREA),
                    expected_rate: None,
                },
                Quantity {
                    name: "bending_deflection",
                    reference: {
                        let (span, arm) = (BEND_END - BEND_START, BEAM_LENGTH - BEND_START);
                        BEAM_FORCE / (YOUNG * inertia)
                            * (span * span * arm / 2.0 - span.powi(3) / 6.0)
                    },
                    expected_rate: Some(2.0),
                },
            ],
            base: 1,
            levels: [4, 4, 4, 4, 4],
            notes: [None; 5],
            curve: &[],
            reference_curve: Vec::new(),
            run: cantilever,
        },
        Case {
            id: "LE-3",
            physics: "linear",
            title: "Square shaft in torsion",
            parameters: vec![
                ("E", YOUNG),
                ("nu", POISSON),
                ("a", SIDE),
                ("L", SHAFT_LENGTH),
                ("T", TORQUE),
                ("k1", k1),
                ("k2", k2),
            ],
            quantities: vec![
                Quantity {
                    name: "twist",
                    reference: TORQUE * SHAFT_LENGTH / (k1 * SHEAR * SIDE.powi(4)),
                    expected_rate: Some(2.0),
                },
                Quantity {
                    name: "shear_stress",
                    reference: TORQUE / (k2 * SIDE.powi(3)),
                    expected_rate: Some(2.0),
                },
            ],
            base: 1,
            levels: [4, 4, 4, 4, 4],
            notes: [None; 5],
            curve: &[],
            reference_curve: Vec::new(),
            run: torsion,
        },
        Case {
            id: "LE-4",
            physics: "linear",
            title: "Thick hollow sphere with internal pressure",
            parameters: vec![
                ("E", YOUNG),
                ("nu", POISSON),
                ("a", INNER_RADIUS),
                ("b", OUTER_RADIUS),
                ("p", PRESSURE),
            ],
            quantities: vec![
                Quantity {
                    name: "inner_displacement",
                    reference: shell / YOUNG
                        * ((1.0 - 2.0 * POISSON) * INNER_RADIUS
                            + (1.0 + POISSON) * OUTER_RADIUS.powi(3)
                                / (2.0 * INNER_RADIUS.powi(2))),
                    expected_rate: Some(2.0),
                },
                Quantity {
                    name: "hoop_stress",
                    reference: shell * (1.0 + OUTER_RADIUS.powi(3) / (2.0 * INNER_RADIUS.powi(3))),
                    expected_rate: Some(2.0),
                },
            ],
            base: 1,
            levels: [4, 4, 4, 4, 4],
            notes: [None; 5],
            curve: &[],
            reference_curve: Vec::new(),
            run: sphere_pressure,
        },
    ]
}

/// Saint-Venant factors of the square section: `J = k1 a⁴` and `τ_max = T / (k2 a³)`.
fn torsion_factors() -> (f64, f64) {
    let odd = (1..200).step_by(2).map(|n| n as f64);
    let k1 = (1.0
        - 192.0 / PI.powi(5)
            * odd
                .clone()
                .map(|n| (n * PI / 2.0).tanh() / n.powi(5))
                .sum::<f64>())
        / 3.0;
    let stress = 1.0
        - 8.0 / (PI * PI)
            * odd
                .map(|n| 1.0 / ((n * PI / 2.0).cosh() * n * n))
                .sum::<f64>();
    (k1, k1 / stress)
}

fn tension(family: Family, n: usize) -> Result<Level, String> {
    let mesh = bar(family, [BAR_LENGTH, SIDE, SIDE], [5 * n, n, n])?;
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    add_traction(&mesh, X1, &mut f, |_, _| [BAR_FORCE / AREA, 0.0, 0.0]);
    let sliding = [
        (X0, [1.0, 0.0, 0.0]),
        (Y0, [0.0, 1.0, 0.0]),
        (Z0, [0.0, 0.0, 1.0]),
    ];
    let solution = solve(&mesh, &[], &sliding, &f, &[])?;
    let u = &solution.displacement;
    let end = surface_mean(&mesh, X1, u, |_, _, u| u[0]);
    let center = sample(&mesh, u, [BAR_LENGTH / 2.0, SIDE / 2.0, 0.0])?;
    Ok(level(&mesh, n, &solution, vec![end, stress(&center)[0][0]]))
}

fn cantilever(family: Family, n: usize) -> Result<Level, String> {
    let mesh = bar(family, [BEAM_LENGTH, SIDE, SIDE], [10 * n, n, n])?;
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    add_traction(&mesh, X1, &mut f, |_, _| [0.0, 0.0, BEAM_FORCE / AREA]);
    let force = Load::Force {
        faces: mesh.app_ids(X1),
        f: [0.0, 0.0, BEAM_FORCE],
    };
    let solution = solve(&mesh, &[X0], &[], &f, &[force])?;
    let u = &solution.displacement;
    let tip = surface_mean(&mesh, X1, u, |_, _, u| u[2]);
    // The curvature of the centroid line is M/(EI) in the 3D flexure solution, so the deflection
    // from the tangent at BEND_START has no shear term.
    let start = sample(&mesh, u, [BEND_START, SIDE / 2.0, SIDE / 2.0])?;
    let end = sample(&mesh, u, [BEND_END, SIDE / 2.0, SIDE / 2.0])?;
    let bending = end.displacement[2]
        - start.displacement[2]
        - start.gradient[2][0] * (BEND_END - BEND_START);
    Ok(level(&mesh, n, &solution, vec![tip, bending]))
}

/// The twist is the rate of the section rotation on the band from 3L/8 to 5L/8, times L.
fn torsion(family: Family, n: usize) -> Result<Level, String> {
    let mesh = bar(family, [SHAFT_LENGTH, SIDE, SIDE], [10 * n, n, n])?;
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    let polar = SIDE.powi(4) / 6.0;
    let middle = SIDE / 2.0;
    add_traction(&mesh, X1, &mut f, |x, _| {
        [0.0, -(x[2] - middle), x[1] - middle].map(|value| TORQUE / polar * value)
    });
    let moment = Load::Moment {
        faces: mesh.app_ids(X1),
        m: [TORQUE, 0.0, 0.0],
    };
    let solution = solve(&mesh, &[X0], &[], &f, &[moment])?;
    let u = &solution.displacement;
    let rotation = |x: f64| -> Result<f64, String> {
        let at = |y, z| sample(&mesh, u, [x, y, z]).map(|sample| sample.displacement);
        let about_z = (at(SIDE, middle)?[2] - at(0.0, middle)?[2]) / SIDE;
        let about_y = (at(middle, 0.0)?[1] - at(middle, SIDE)?[1]) / SIDE;
        Ok((about_z + about_y) / 2.0)
    };
    let (start, end) = (3.0 * SHAFT_LENGTH / 8.0, 5.0 * SHAFT_LENGTH / 8.0);
    let twist = (rotation(end)? - rotation(start)?) / (end - start) * SHAFT_LENGTH;
    let side = stress(&sample(&mesh, u, [SHAFT_LENGTH / 2.0, SIDE, middle])?);
    let shear = side[0][1].hypot(side[0][2]);
    Ok(level(&mesh, n, &solution, vec![twist, shear]))
}

fn sphere_pressure(family: Family, n: usize) -> Result<Level, String> {
    let mesh = sphere(family, [INNER_RADIUS, OUTER_RADIUS], n, n)?;
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    add_traction(&mesh, INNER, &mut f, |_, normal| {
        normal.map(|value| -PRESSURE * value)
    });
    let sliding = [
        (X0, [1.0, 0.0, 0.0]),
        (Y0, [0.0, 1.0, 0.0]),
        (Z0, [0.0, 0.0, 1.0]),
    ];
    let pressure = Load::Pressure {
        faces: mesh.app_ids(INNER),
        p: -PRESSURE,
    };
    let solution = solve(&mesh, &[], &sliding, &f, &[pressure])?;
    let u = &solution.displacement;
    let radial = surface_mean(&mesh, INNER, u, |x, _, u| dot(u, x) / dot(x, x).sqrt());
    // The corner of the 3 blocks is a node of each level, on the true inner surface.
    let direction = unit([1.0; 3]);
    let point = direction.map(|value| INNER_RADIUS * value);
    let sigma = stress(&sample(&mesh, u, point)?);
    let trace = sigma[0][0] + sigma[1][1] + sigma[2][2];
    let normal: f64 = (0..3)
        .map(|i| direction[i] * dot(sigma[i], direction))
        .sum();
    Ok(level(
        &mesh,
        n,
        &solution,
        vec![radial, (trace - normal) / 2.0],
    ))
}
