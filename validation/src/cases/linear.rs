use std::f64::consts::PI;

use feather_core::fem::elastic::{INFILL_MODULUS_N, Layered, core_modulus};
use feather_core::fem::loads::Load;

use super::{
    Case, Level, Material, POISSON, Quantity, YOUNG, add_traction, level, sample, sliding_root,
    solve, solve_material, stress, surface_mean,
};
use crate::meshes::{Family, INNER, X0, X1, Y0, Z0, bar, dot, production_bar, sphere, unit};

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
/// PLA preset of docs/reference/materials/README.md: E_xy, nu_xy, E_z, nu_z, G_xz.
const PLA: [f64; 5] = [2900.0, 0.36, 2500.0, 0.36, 920.0];
/// Angle in degrees from the bar axis x to the print direction, in the x-z plane. At 30°,
/// cos²θ ≠ sin²θ, thus all the terms of the transformed compliance are in the values.
const OFF_AXIS: f64 = 30.0;
/// The app default walls: 3 walls of 0.4 mm.
const WALL: f64 = 1.2;
const INFILL: f64 = 0.2;
const BEAM_MOMENT: f64 = BEAM_FORCE * BEAM_LENGTH;

/// The PLA preset with the print direction in the x-z plane at `angle` degrees from x.
fn pla(angle: f64) -> Material {
    let [young, poisson, young_z, poisson_z, shear_z] = PLA;
    let (s, c) = angle.to_radians().sin_cos();
    let layered = Layered {
        young_z,
        poisson_z,
        shear_z,
        axis: [c, 0.0, s],
    };
    (young, poisson, Some(layered))
}

fn pla_parameters(angle: f64) -> Vec<(&'static str, f64)> {
    let [young, poisson, young_z, poisson_z, shear_z] = PLA;
    vec![
        ("E_xy", young),
        ("nu_xy", poisson),
        ("E_z", young_z),
        ("nu_z", poisson_z),
        ("G_xz", shear_z),
        ("phi", angle),
    ]
}

pub fn cases() -> Vec<Case> {
    let inertia = SIDE.powi(4) / 12.0;
    let (k1, k2) = torsion_factors(1.0);
    let [young, poisson, young_z, poisson_z, shear_z] = PLA;
    let shear_xy = young / (2.0 * (1.0 + poisson));
    let (or_k1, or_k2) = torsion_factors((shear_xy / shear_z).sqrt());
    let (s, c) = OFF_AXIS.to_radians().sin_cos();
    let bar_stress = BAR_FORCE / AREA;
    let compliance = c.powi(4) / young_z
        + (1.0 / shear_z - 2.0 * poisson_z / young_z) * s * s * c * c
        + s.powi(4) / young;
    let core = SIDE - 2.0 * WALL;
    let young_core = core_modulus(YOUNG, INFILL, INFILL_MODULUS_N);
    let axial = YOUNG * (AREA - core * core) + young_core * core * core;
    let flexural = (YOUNG * (SIDE.powi(4) - core.powi(4)) + young_core * core.powi(4)) / 12.0;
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
                    limit: 1e-6,
                },
                Quantity {
                    name: "stress",
                    reference: BAR_FORCE / AREA,
                    expected_rate: None,
                    limit: 1e-6,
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
                    limit: 0.05,
                },
                Quantity {
                    name: "bending_deflection",
                    reference: {
                        let (span, arm) = (BEND_END - BEND_START, BEAM_LENGTH - BEND_START);
                        BEAM_FORCE / (YOUNG * inertia)
                            * (span * span * arm / 2.0 - span.powi(3) / 6.0)
                    },
                    expected_rate: Some(2.0),
                    limit: 0.01,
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
                    limit: 0.2,
                },
                Quantity {
                    name: "shear_stress",
                    reference: TORQUE / (k2 * SIDE.powi(3)),
                    expected_rate: Some(2.0),
                    limit: 0.5,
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
                    limit: 0.1,
                },
                Quantity {
                    name: "hoop_stress",
                    reference: shell * (1.0 + OUTER_RADIUS.powi(3) / (2.0 * INNER_RADIUS.powi(3))),
                    expected_rate: Some(2.0),
                    limit: 1.0,
                },
            ],
            base: 1,
            levels: [4, 4, 4, 4, 4],
            notes: [None; 5],
            curve: &[],
            reference_curve: Vec::new(),
            run: sphere_pressure,
        },
        Case {
            id: "OR-1",
            physics: "linear",
            title: "Layered bar in off-axis tension",
            parameters: [
                pla_parameters(OFF_AXIS),
                vec![("a", SIDE), ("L", BAR_LENGTH), ("P", BAR_FORCE)],
            ]
            .concat(),
            quantities: vec![
                Quantity {
                    name: "end_displacement",
                    reference: bar_stress * BAR_LENGTH * compliance,
                    expected_rate: None,
                    limit: 1e-6,
                },
                Quantity {
                    name: "coupling_shear_strain",
                    reference: bar_stress
                        * s
                        * c
                        * (2.0 * c * c * (1.0 + poisson_z) / young_z
                            - 2.0 * s * s * (1.0 / young + poisson_z / young_z)
                            - (c * c - s * s) / shear_z),
                    expected_rate: None,
                    limit: 1e-6,
                },
                Quantity {
                    name: "lateral_strain",
                    reference: -bar_stress
                        * (poisson_z * c * c / young_z + poisson * s * s / young),
                    expected_rate: None,
                    limit: 1e-6,
                },
            ],
            base: 1,
            levels: [4, 4, 4, 4, 0],
            notes: [None; 5],
            curve: &[],
            reference_curve: Vec::new(),
            run: off_axis,
        },
        Case {
            id: "OR-2",
            physics: "linear",
            title: "Layered square shaft in torsion",
            parameters: [
                pla_parameters(90.0),
                vec![
                    ("a", SIDE),
                    ("L", SHAFT_LENGTH),
                    ("T", TORQUE),
                    ("k1", or_k1),
                    ("k2", or_k2),
                ],
            ]
            .concat(),
            quantities: vec![
                Quantity {
                    name: "twist",
                    reference: TORQUE * SHAFT_LENGTH / (or_k1 * shear_z * SIDE.powi(4)),
                    expected_rate: Some(2.0),
                    limit: 0.2,
                },
                Quantity {
                    name: "shear_stress",
                    reference: TORQUE / (or_k2 * SIDE.powi(3)),
                    expected_rate: Some(2.0),
                    limit: 0.5,
                },
            ],
            base: 1,
            levels: [4, 4, 4, 4, 4],
            notes: [None; 5],
            curve: &[],
            reference_curve: Vec::new(),
            run: layered_torsion,
        },
        Case {
            id: "WI-1",
            physics: "linear",
            title: "Bar with walls and infill in tension and bending",
            parameters: vec![
                ("E", YOUNG),
                ("nu", POISSON),
                ("a", SIDE),
                ("L", BEAM_LENGTH),
                ("t", WALL),
                ("r", INFILL),
                ("m", INFILL_MODULUS_N),
                ("P", BAR_FORCE),
                ("M", BEAM_MOMENT),
            ],
            quantities: vec![
                Quantity {
                    name: "axial_strain",
                    reference: BAR_FORCE / axial,
                    expected_rate: None,
                    limit: 1e-3,
                },
                Quantity {
                    name: "curvature",
                    reference: BEAM_MOMENT / flexural,
                    expected_rate: None,
                    limit: 1e-3,
                },
            ],
            base: 1,
            levels: [0, 0, 0, 0, 4],
            notes: [None; 5],
            curve: &[],
            reference_curve: Vec::new(),
            run: walls_infill,
        },
    ]
}

/// Saint-Venant factors of the square section with the shaft axis x and the shear moduli `G_xy`
/// and `G_xz`, with `r = √(G_xy / G_xz)`: `T = k1 G_xz a⁴ θ'` and `τ_xz = T / (k2 a³)` at the
/// middle of the sides `y = 0` and `y = a`. The scale `z' = r z` makes the stress function
/// equation isotropic with `G_xz` on the rectangle `a × ra`.
fn torsion_factors(r: f64) -> (f64, f64) {
    let odd = (1..200).step_by(2).map(|n| n as f64);
    let k1 = (1.0
        - 192.0 / (PI.powi(5) * r)
            * odd
                .clone()
                .map(|n| (n * PI * r / 2.0).tanh() / n.powi(5))
                .sum::<f64>())
        / 3.0;
    let stress = 1.0
        - 8.0 / (PI * PI)
            * odd
                .map(|n| 1.0 / ((n * PI * r / 2.0).cosh() * n * n))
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

/// A homogeneous state: the uniaxial stress P/A with the strains of the compliance rotated by θ.
/// The supports of `sliding_root` hold no strain, thus the free ends let the bar shear.
fn off_axis(family: Family, n: usize) -> Result<Level, String> {
    let mut mesh = bar(family, [BAR_LENGTH, SIDE, SIDE], [5 * n, n, n])?;
    let sliding = sliding_root(&mut mesh, SIDE);
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    add_traction(&mesh, X1, &mut f, |_, _| [BAR_FORCE / AREA, 0.0, 0.0]);
    let force = Load::Force {
        faces: mesh.app_ids(X1),
        f: [BAR_FORCE, 0.0, 0.0],
    };
    let solution = solve_material(&mesh, &[], &sliding, &f, &[force], pla(OFF_AXIS))?;
    let u = &solution.displacement;
    let end = surface_mean(&mesh, X1, u, |_, _, u| u[0]);
    // Off the hex centres, which are the singular apexes of the pyramids.
    let h = sample(&mesh, u, [0.45 * BAR_LENGTH, 0.35 * SIDE, 0.3 * SIDE])?.gradient;
    Ok(level(
        &mesh,
        n,
        &solution,
        vec![end, h[0][2] + h[2][0], h[1][1]],
    ))
}

fn torsion(family: Family, n: usize) -> Result<Level, String> {
    shaft(family, n, (YOUNG, POISSON, None), [SHEAR; 2])
}

fn layered_torsion(family: Family, n: usize) -> Result<Level, String> {
    let [young, poisson, .., shear_z] = PLA;
    let shear_xy = young / (2.0 * (1.0 + poisson));
    shaft(family, n, pla(90.0), [shear_xy, shear_z])
}

/// The twist is the rate of the section rotation on the band from 3L/8 to 5L/8, times L. The
/// shear moduli `G_xy` and `G_xz` give the shear stress on the side `y = a`.
fn shaft(
    family: Family,
    n: usize,
    material: Material,
    [shear_xy, shear_xz]: [f64; 2],
) -> Result<Level, String> {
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
    let solution = solve_material(&mesh, &[X0], &[], &f, &[moment], material)?;
    let u = &solution.displacement;
    let rotation = |x: f64| -> Result<f64, String> {
        let at = |y, z| sample(&mesh, u, [x, y, z]).map(|sample| sample.displacement);
        let about_z = (at(SIDE, middle)?[2] - at(0.0, middle)?[2]) / SIDE;
        let about_y = (at(middle, 0.0)?[1] - at(middle, SIDE)?[1]) / SIDE;
        Ok((about_z + about_y) / 2.0)
    };
    let (start, end) = (3.0 * SHAFT_LENGTH / 8.0, 5.0 * SHAFT_LENGTH / 8.0);
    let twist = (rotation(end)? - rotation(start)?) / (end - start) * SHAFT_LENGTH;
    let h = sample(&mesh, u, [SHAFT_LENGTH / 2.0, SIDE, middle])?.gradient;
    let shear = (shear_xy * (h[0][1] + h[1][0])).hypot(shear_xz * (h[0][2] + h[2][0]));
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

/// One solve with the force `P` and the moment `M` on the end face. On the centroid line, the
/// tension gives `u_x` and the bending gives `u_z`. The band from 3L/8 to 5L/8 is far from the end
/// walls, so the state there is the composite section solution.
fn walls_infill(_: Family, n: usize) -> Result<Level, String> {
    let size = [BEAM_LENGTH, SIDE, SIDE];
    let mut mesh = production_bar(size, n, Some((WALL, INFILL)))?;
    let sliding = sliding_root(&mut mesh, SIDE);
    let faces = mesh.app_ids(X1);
    let loads = [
        Load::Force {
            faces: faces.clone(),
            f: [BAR_FORCE, 0.0, 0.0],
        },
        Load::Moment {
            faces,
            m: [0.0, BEAM_MOMENT, 0.0],
        },
    ];
    let solution = solve_material(&mesh, &[], &sliding, &[], &loads, (YOUNG, POISSON, None))?;
    let u = &solution.displacement;
    let (start, end) = (3.0 * BEAM_LENGTH / 8.0, 5.0 * BEAM_LENGTH / 8.0);
    let start = (start, sample(&mesh, u, [start, SIDE / 2.0, SIDE / 2.0])?);
    let end = (end, sample(&mesh, u, [end, SIDE / 2.0, SIDE / 2.0])?);
    let span = end.0 - start.0;
    let strain = (end.1.displacement[0] - start.1.displacement[0]) / span;
    let bending = end.1.displacement[2] - start.1.displacement[2] - start.1.gradient[2][0] * span;
    Ok(level(
        &mesh,
        n,
        &solution,
        vec![strain, 2.0 * bending.abs() / (span * span)],
    ))
}
