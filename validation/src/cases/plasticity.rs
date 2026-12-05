use super::linear::{AREA, BAR_LENGTH, BEAM_LENGTH, INNER_RADIUS, OUTER_RADIUS, SHEAR, SIDE};
use super::{
    Case, Level, Nonlinear, POISSON, Quantity, YIELD, YOUNG, add_traction, at_load, level,
    solve_nonlinear, surface_mean,
};
use crate::meshes::{Family, INNER, X0, X1, Y0, Z0, bar, dot, sphere};

/// Hardening of the bar. Under a force load the bar needs it to go past the yield load.
const BAR_HARDENING: f64 = YOUNG / 10.0;
const BAR_STRESS: f64 = 1.5 * YIELD;
/// Load point of the bar on the hardening branch.
const BAR_POINT: f64 = 1.25 * YIELD;
/// The total load of the collapse cases is above the limit load. The solve stops at the highest
/// load that converges.
const OVERLOAD: f64 = 1.2;
/// Load point of the sphere below the limit, as a fraction of `p_lim`.
const SPHERE_POINT: f64 = 0.9;
/// The second load step of the solver ends at 0.7 of the total load. With this total load, it ends
/// on the load point of the sphere.
const SPHERE_OVERLOAD: f64 = SPHERE_POINT / 0.7;

fn bar_displacement(stress: f64) -> f64 {
    BAR_LENGTH * (stress / YOUNG + (stress - YIELD).max(0.0) / BAR_HARDENING)
}

/// Bernoulli tip deflection of the elastic-perfectly plastic cantilever, with the elastic shear
/// term. The curvature is `M/(EI)` below `M_y` and `κ_y / √(3 − 2M/M_y)` above it. The
/// substitution `s = L(1 − t²)` removes the singular curvature at the clamp at the limit load.
fn beam_deflection(force: f64) -> f64 {
    let inertia = SIDE.powi(4) / 12.0;
    let yield_moment = YIELD * SIDE.powi(3) / 6.0;
    let curvature = |moment: f64| {
        if moment <= yield_moment {
            moment / (YOUNG * inertia)
        } else {
            yield_moment / (YOUNG * inertia) / (3.0 - 2.0 * moment / yield_moment).max(0.0).sqrt()
        }
    };
    let count = 4000;
    let bending: f64 = (0..count)
        .map(|i| {
            let t = (i as f64 + 0.5) / count as f64;
            let s = BEAM_LENGTH * (1.0 - t * t);
            curvature(force * s) * s * 2.0 * BEAM_LENGTH * t / count as f64
        })
        .sum();
    bending + force * BEAM_LENGTH / (5.0 / 6.0 * SHEAR * AREA)
}

/// Hill: the pressure and the inner displacement of the sphere with the plastic front at `c`.
/// The plastic flow keeps the volume, so the volume strain is elastic in the plastic zone.
fn sphere_state(c: f64) -> [f64; 2] {
    let (a, b) = (INNER_RADIUS, OUTER_RADIUS);
    let front = 2.0 * YIELD / 3.0 * (1.0 - (c / b).powi(3));
    let pressure = 2.0 * YIELD * (c / a).ln() + front;
    let at_front = ((1.0 - 2.0 * POISSON) * 2.0 * YIELD / 3.0 * c.powi(4) / b.powi(3)
        + (1.0 + POISSON) * YIELD / 3.0 * c)
        / YOUNG;
    let inner = (c * c * at_front
        - (1.0 - 2.0 * POISSON) / YOUNG * (a.powi(3) * pressure - c.powi(3) * front))
        / (a * a);
    [pressure, inner]
}

/// The inner displacement of the sphere at the plastic pressure `pressure`.
fn sphere_displacement(pressure: f64) -> f64 {
    let (mut low, mut high) = (INNER_RADIUS, OUTER_RADIUS);
    for _ in 0..200 {
        let c = 0.5 * (low + high);
        if sphere_state(c)[0] > pressure {
            high = c;
        } else {
            low = c;
        }
    }
    sphere_state(0.5 * (low + high))[1]
}

pub fn cases() -> Vec<Case> {
    let beam_limit = YIELD * SIDE.powi(3) / 4.0 / BEAM_LENGTH;
    let sphere_limit = 2.0 * YIELD * (OUTER_RADIUS / INNER_RADIUS).ln();
    let yield_force = YIELD * SIDE.powi(3) / 6.0 / BEAM_LENGTH;
    vec![
        Case {
            id: "PL-1",
            physics: "plasticity",
            title: "Bar in tension past yield",
            parameters: vec![
                ("E", YOUNG),
                ("nu", POISSON),
                ("sigma_y", YIELD),
                ("H", BAR_HARDENING),
                ("a", SIDE),
                ("L", BAR_LENGTH),
                ("P", BAR_STRESS * AREA),
            ],
            quantities: vec![
                Quantity {
                    name: "end_displacement",
                    reference: bar_displacement(BAR_STRESS),
                    expected_rate: None,
                },
                Quantity {
                    name: "end_displacement_at_50_mpa",
                    reference: bar_displacement(BAR_POINT),
                    expected_rate: None,
                },
            ],
            base: 1,
            levels: [4, 3, 2, 3],
            notes: [None; 4],
            curve: &["force", "end_displacement"],
            reference_curve: [0.0, YIELD, BAR_STRESS]
                .map(|stress| vec![stress * AREA, bar_displacement(stress)])
                .to_vec(),
            run: tension,
        },
        Case {
            id: "PL-2",
            physics: "plasticity",
            title: "Cantilever loaded to collapse",
            parameters: vec![
                ("E", YOUNG),
                ("nu", POISSON),
                ("sigma_y", YIELD),
                ("H", 0.0),
                ("a", SIDE),
                ("L", BEAM_LENGTH),
                ("P", OVERLOAD * beam_limit),
            ],
            quantities: vec![Quantity {
                name: "limit_force",
                reference: beam_limit,
                expected_rate: None,
            }],
            base: 1,
            levels: [3, 2, 1, 2],
            notes: [None; 4],
            curve: &["force", "tip_deflection"],
            reference_curve: (0..=40)
                .map(|i| {
                    let force = if i <= 10 {
                        yield_force * i as f64 / 10.0
                    } else {
                        yield_force + (beam_limit - yield_force) * (i - 10) as f64 / 30.0
                    };
                    vec![force, beam_deflection(force)]
                })
                .collect(),
            run: cantilever,
        },
        Case {
            id: "PL-3",
            physics: "plasticity",
            title: "Thick hollow sphere loaded to collapse",
            parameters: vec![
                ("E", YOUNG),
                ("nu", POISSON),
                ("sigma_y", YIELD),
                ("H", 0.0),
                ("a", INNER_RADIUS),
                ("b", OUTER_RADIUS),
                ("p", SPHERE_OVERLOAD * sphere_limit),
            ],
            quantities: vec![
                Quantity {
                    name: "limit_pressure",
                    reference: sphere_limit,
                    expected_rate: None,
                },
                Quantity {
                    name: "inner_displacement_at_0_9_limit",
                    reference: sphere_displacement(SPHERE_POINT * sphere_limit),
                    expected_rate: None,
                },
            ],
            base: 1,
            levels: [4, 4, 2, 4],
            notes: [None; 4],
            curve: &["pressure", "inner_displacement"],
            reference_curve: [vec![0.0, 0.0]]
                .into_iter()
                .chain((0..=40).map(|i| {
                    sphere_state(INNER_RADIUS + (OUTER_RADIUS - INNER_RADIUS) * i as f64 / 40.0)
                        .to_vec()
                }))
                .collect(),
            run: sphere_pressure,
        },
    ]
}

fn last_load(curve: &[Vec<f64>]) -> f64 {
    curve.last().map_or(0.0, |row| row[0])
}

fn tension(family: Family, n: usize) -> Result<Level, String> {
    let mesh = bar(family, [BAR_LENGTH, SIDE, SIDE], [5 * n, n, n])?;
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    add_traction(&mesh, X1, &mut f, |_, _| [BAR_STRESS, 0.0, 0.0]);
    let sliding = [
        (X0, [1.0, 0.0, 0.0]),
        (Y0, [0.0, 1.0, 0.0]),
        (Z0, [0.0, 0.0, 1.0]),
    ];
    let kind = Nonlinear {
        large_rotation: false,
        large_strain: false,
        hardening: Some(BAR_HARDENING),
    };
    let measure = |u: &[f64]| vec![surface_mean(&mesh, X1, u, |_, _, u| u[0])];
    let solution = solve_nonlinear(
        &mesh,
        &[],
        &sliding,
        &f,
        &[],
        &kind,
        BAR_STRESS * AREA,
        &measure,
    )?;
    let end = measure(&solution.displacement)[0];
    let point = at_load(&solution.curve, BAR_POINT * AREA, 1);
    Ok(level(&mesh, n, &solution, vec![end, point]))
}

fn cantilever(family: Family, n: usize) -> Result<Level, String> {
    let mesh = bar(family, [BEAM_LENGTH, SIDE, SIDE], [10 * n, n, n])?;
    let force = OVERLOAD * YIELD * SIDE.powi(3) / 4.0 / BEAM_LENGTH;
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    add_traction(&mesh, X1, &mut f, |_, _| [0.0, 0.0, force / AREA]);
    let kind = Nonlinear {
        large_rotation: false,
        large_strain: false,
        hardening: Some(0.0),
    };
    let measure = |u: &[f64]| vec![surface_mean(&mesh, X1, u, |_, _, u| u[2])];
    let solution = solve_nonlinear(&mesh, &[X0], &[], &f, &[], &kind, force, &measure)?;
    let limit = last_load(&solution.curve);
    Ok(level(&mesh, n, &solution, vec![limit]))
}

fn sphere_pressure(family: Family, n: usize) -> Result<Level, String> {
    let mesh = sphere(family, [INNER_RADIUS, OUTER_RADIUS], n, n)?;
    let limit = 2.0 * YIELD * (OUTER_RADIUS / INNER_RADIUS).ln();
    let pressure = SPHERE_OVERLOAD * limit;
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    add_traction(&mesh, INNER, &mut f, |_, normal| {
        normal.map(|value| -pressure * value)
    });
    let sliding = [
        (X0, [1.0, 0.0, 0.0]),
        (Y0, [0.0, 1.0, 0.0]),
        (Z0, [0.0, 0.0, 1.0]),
    ];
    let kind = Nonlinear {
        large_rotation: false,
        large_strain: false,
        hardening: Some(0.0),
    };
    let measure = |u: &[f64]| {
        vec![surface_mean(&mesh, INNER, u, |x, _, u| {
            dot(u, x) / dot(x, x).sqrt()
        })]
    };
    let solution = solve_nonlinear(&mesh, &[], &sliding, &f, &[], &kind, pressure, &measure)?;
    let point = at_load(&solution.curve, SPHERE_POINT * limit, 1);
    Ok(level(
        &mesh,
        n,
        &solution,
        vec![last_load(&solution.curve), point],
    ))
}
