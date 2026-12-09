use super::linear::SHEAR;
use super::{
    Case, Level, Nonlinear, POISSON, Quantity, Solution, YOUNG, add_traction, level,
    solve_nonlinear, surface_mean,
};
use crate::meshes::{Family, X0, X1, Y0, Z0, bar};

const SIDE: f64 = 10.0;
const AREA: f64 = SIDE * SIDE;
const STRETCH: f64 = 2.0;
const GAMMA: f64 = 1.0;
const SHEARS: [f64; 4] = [0.25, 0.5, 0.75, 1.0];
const ELASTIC: Nonlinear = Nonlinear {
    large_rotation: true,
    large_strain: true,
    hardening: None,
    arc_length: false,
};

/// Uniaxial nominal stress of the neo-Hookean law of `docs/design/0017-nonlinear-material.md`,
/// `S = a C⁻¹ + q I` with `q = μ J^(-2/3)` and `a = κ(J² − 1)/2 − q tr C / 3`. The lateral
/// stretch `t` makes the lateral stress zero: `a + q t² = 0`.
fn uniaxial_stress(stretch: f64) -> f64 {
    let bulk = YOUNG / (3.0 * (1.0 - 2.0 * POISSON));
    let terms = |t: f64| {
        let j = stretch * t * t;
        let q = SHEAR * j.powf(-2.0 / 3.0);
        let a = 0.5 * bulk * (j * j - 1.0) - q * (stretch * stretch + 2.0 * t * t) / 3.0;
        (a, q)
    };
    let (mut low, mut high) = (1e-3, 2.0);
    for _ in 0..200 {
        let t = 0.5 * (low + high);
        let (a, q) = terms(t);
        if a + q * t * t > 0.0 {
            high = t;
        } else {
            low = t;
        }
    }
    let (a, q) = terms(0.5 * (low + high));
    a / stretch + q * stretch
}

pub fn cases() -> Vec<Case> {
    vec![
        Case {
            id: "LS-1",
            physics: "large_strain",
            title: "Block in uniaxial stretch",
            parameters: vec![
                ("E", YOUNG),
                ("nu", POISSON),
                ("a", SIDE),
                ("lambda", STRETCH),
                ("P", uniaxial_stress(STRETCH) * AREA),
            ],
            quantities: vec![Quantity {
                name: "stretch",
                reference: STRETCH,
                expected_rate: None,
                limit: 1e-6,
            }],
            base: 1,
            levels: [4, 4, 4, 4, 0],
            notes: [None; 5],
            curve: &["force", "stretch"],
            reference_curve: (0..=20)
                .map(|i| {
                    let stretch = 1.0 + (STRETCH - 1.0) * i as f64 / 20.0;
                    vec![uniaxial_stress(stretch) * AREA, stretch]
                })
                .collect(),
            run: stretch,
        },
        Case {
            id: "LS-2",
            physics: "large_strain",
            title: "Block in simple shear",
            parameters: vec![("E", YOUNG), ("nu", POISSON), ("a", SIDE), ("gamma", GAMMA)],
            quantities: vec![Quantity {
                name: "shear_strain",
                reference: GAMMA,
                expected_rate: None,
                limit: 1e-6,
            }],
            base: 1,
            levels: [4, 4, 4, 4, 0],
            notes: [None; 5],
            curve: &["shear_force", "shear_strain"],
            reference_curve: [0.0, GAMMA]
                .map(|gamma| vec![SHEAR * gamma * AREA, gamma])
                .to_vec(),
            run: shear,
        },
    ]
}

fn stretch(family: Family, n: usize) -> Result<Level, String> {
    let mesh = bar(family, [SIDE; 3], [n; 3])?;
    let force = uniaxial_stress(STRETCH) * AREA;
    let mut f = vec![0.0; 3 * mesh.nodes.len()];
    add_traction(&mesh, X1, &mut f, |_, _| [force / AREA, 0.0, 0.0]);
    let sliding = [
        (X0, [1.0, 0.0, 0.0]),
        (Y0, [0.0, 1.0, 0.0]),
        (Z0, [0.0, 0.0, 1.0]),
    ];
    let measure = |u: &[f64]| vec![1.0 + surface_mean(&mesh, X1, u, |_, _, u| u[0]) / SIDE];
    let solution = solve_nonlinear(&mesh, &[], &sliding, &f, &[], &ELASTIC, force, &measure)?;
    let value = measure(&solution.displacement)[0];
    Ok(level(&mesh, n, &solution, vec![value]))
}

/// The homogeneous shear `x = X + γ Y e₁` with `J = 1` has the nominal stress
/// `P = μ F − μ(1 + γ²/3) F⁻ᵀ`. The face `Y = 0` is clamped. The faces `Y = a` and `Z = 0, a`
/// slide, as `u_y = u_z = 0` in this state, and take the normal stresses. The other components
/// of `P N` are dead tractions. Under dead tractions on all faces the state is not stable. A
/// proportional load is not homogeneous between 0 and `γ`, so each curve point is a solve of its
/// own.
fn shear(family: Family, n: usize) -> Result<Level, String> {
    let mesh = bar(family, [SIDE; 3], [n; 3])?;
    let measure = |u: &[f64]| vec![surface_mean(&mesh, Y0 + 1, u, |_, _, u| u[0]) / SIDE];
    let sliding = [
        (Y0 + 1, [0.0, 1.0, 0.0]),
        (Z0, [0.0, 0.0, 1.0]),
        (Z0 + 1, [0.0, 0.0, 1.0]),
    ];
    let mut total = Solution::default();
    for gamma in SHEARS {
        let normal = -SHEAR * gamma * gamma / 3.0;
        let lateral = SHEAR * gamma * (1.0 + gamma * gamma / 3.0);
        let mut f = vec![0.0; 3 * mesh.nodes.len()];
        for (id, traction) in [
            (X0, [-normal, -lateral, 0.0]),
            (X1, [normal, lateral, 0.0]),
            (Y0 + 1, [SHEAR * gamma, 0.0, 0.0]),
        ] {
            add_traction(&mesh, id, &mut f, |_, _| traction);
        }
        let force = SHEAR * gamma * AREA;
        let solution = solve_nonlinear(&mesh, &[Y0], &sliding, &f, &[], &ELASTIC, 1.0, &|u| {
            [vec![force], measure(u)].concat()
        })?;
        total.iterations += solution.iterations;
        total.newton += solution.newton;
        total.steps += solution.steps;
        total.seconds += solution.seconds;
        let last = solution.curve.last().ok_or("No load step converged.")?;
        if last[0] < 1.0 {
            return Err(format!("The solve stopped at {:.3} of the load.", last[0]));
        }
        total.curve.push(last[1..].to_vec());
        total.displacement = solution.displacement;
    }
    let value = measure(&total.displacement)[0];
    Ok(level(&mesh, n, &total, vec![value]))
}
