use feather_core::fem::material::{
    ElastoPlastic, MaterialHistory, PlasticKinematics, plastic_point, radial_return,
};

fn law() -> ElastoPlastic {
    ElastoPlastic {
        young: 2000.0,
        poisson: 0.3,
        yield_stress: 20.0,
        hardening: 100.0,
    }
}

fn strain_voigt(strain: [[f64; 3]; 3]) -> [f64; 6] {
    [
        strain[0][0],
        strain[1][1],
        strain[2][2],
        2.0 * strain[1][2],
        2.0 * strain[0][2],
        2.0 * strain[0][1],
    ]
}

fn green(deformation: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            0.5 * ((0..3)
                .map(|k| deformation[k][i] * deformation[k][j])
                .sum::<f64>()
                - if i == j { 1.0 } else { 0.0 })
        })
    })
}

#[test]
fn pl_1_small_strain_uniaxial_bar_matches_analytic_hardening() {
    let law = law();
    let axial_strain = 0.02;
    let mut lateral = -law.poisson * axial_strain;
    let mut response = plastic_point(
        [
            [1.0 + axial_strain, 0.0, 0.0],
            [0.0, 1.0 + lateral, 0.0],
            [0.0, 0.0, 1.0 + lateral],
        ],
        PlasticKinematics::SmallStrain,
        law,
        MaterialHistory::default(),
    );
    for _ in 0..20 {
        if response.second_piola[1][1].abs() < 1e-11 {
            break;
        }
        let step = 1e-7;
        let perturbed = plastic_point(
            [
                [1.0 + axial_strain, 0.0, 0.0],
                [0.0, 1.0 + lateral + step, 0.0],
                [0.0, 0.0, 1.0 + lateral + step],
            ],
            PlasticKinematics::SmallStrain,
            law,
            MaterialHistory::default(),
        );
        let derivative = (perturbed.second_piola[1][1] - response.second_piola[1][1]) / step;
        lateral -= response.second_piola[1][1] / derivative;
        response = plastic_point(
            [
                [1.0 + axial_strain, 0.0, 0.0],
                [0.0, 1.0 + lateral, 0.0],
                [0.0, 0.0, 1.0 + lateral],
            ],
            PlasticKinematics::SmallStrain,
            law,
            MaterialHistory::default(),
        );
    }
    let expected = law.yield_stress
        + law.young * law.hardening / (law.young + law.hardening)
            * (axial_strain - law.yield_stress / law.young);
    let actual = response.second_piola[0][0];
    let error = (actual - expected).abs() / expected;
    eprintln!(
        "PL 1: stress {actual:.12} MPa, analytic {expected:.12} MPa, error {error:.6e}, lateral strain {lateral:.12}, eq plastic {:.12}",
        response.history.equivalent_plastic_strain
    );
    assert!(error < 0.005, "relative stress error {error}");
    assert!(response.second_piola[1][1].abs() < 1e-7);
}

#[test]
fn pl_2_consistent_material_tangents_and_newton_are_quadratic() {
    let deformation = [
        [1.025, 0.011, -0.007],
        [0.008, 0.997, 0.004],
        [-0.003, 0.006, 1.008],
    ];
    let history = MaterialHistory::default();
    let finite_history = plastic_point(
        [
            [1.02, 0.008, -0.003],
            [0.004, 0.995, 0.002],
            [0.002, -0.003, 1.008],
        ],
        PlasticKinematics::Multiplicative,
        law(),
        history,
    )
    .history;
    let step = 1e-7;
    for kinematics in [
        PlasticKinematics::SmallStrain,
        PlasticKinematics::GreenLagrange,
        PlasticKinematics::Multiplicative,
    ] {
        let history = if kinematics == PlasticKinematics::Multiplicative {
            finite_history
        } else {
            history
        };
        let response = plastic_point(deformation, kinematics, law(), history);
        assert!(response.history.equivalent_plastic_strain > 0.0);
        let mut worst = 0.0_f64;
        let scale = response
            .second_piola
            .iter()
            .flatten()
            .fold(0.0_f64, |scale, value| scale.max(value.abs()));
        for row in 0..3 {
            for column in 0..3 {
                let mut plus = deformation;
                let mut minus = deformation;
                plus[row][column] += step;
                minus[row][column] -= step;
                let s_plus = plastic_point(plus, kinematics, law(), history).second_piola;
                let s_minus = plastic_point(minus, kinematics, law(), history).second_piola;
                let strain_plus = if kinematics == PlasticKinematics::SmallStrain {
                    std::array::from_fn(|i| {
                        std::array::from_fn(|j| {
                            0.5 * (plus[i][j] + plus[j][i]) - if i == j { 1.0 } else { 0.0 }
                        })
                    })
                } else {
                    green(plus)
                };
                let strain_minus = if kinematics == PlasticKinematics::SmallStrain {
                    std::array::from_fn(|i| {
                        std::array::from_fn(|j| {
                            0.5 * (minus[i][j] + minus[j][i]) - if i == j { 1.0 } else { 0.0 }
                        })
                    })
                } else {
                    green(minus)
                };
                let strain_rate = strain_voigt(std::array::from_fn(|i| {
                    std::array::from_fn(|j| (strain_plus[i][j] - strain_minus[i][j]) / (2.0 * step))
                }));
                for i in 0..3 {
                    for j in 0..3 {
                        let numerical = (s_plus[i][j] - s_minus[i][j]) / (2.0 * step);
                        let pair = match (i, j) {
                            (0, 0) => 0,
                            (1, 1) => 1,
                            (2, 2) => 2,
                            (1, 2) | (2, 1) => 3,
                            (0, 2) | (2, 0) => 4,
                            (0, 1) | (1, 0) => 5,
                            _ => unreachable!(),
                        };
                        let analytical = (0..6)
                            .map(|k| response.tangent[pair][k] * strain_rate[k])
                            .sum::<f64>();
                        let error = (numerical - analytical).abs() / scale;
                        worst = worst.max(error);
                    }
                }
            }
        }
        eprintln!("PL 2: {kinematics:?} tangent relative error {worst:.6e}");
        assert!(worst < 1e-5, "{kinematics:?} tangent error {worst}");
    }

    let base = deformation;
    let target = plastic_point(
        [[1.04, base[0][1], base[0][2]], base[1], base[2]],
        PlasticKinematics::SmallStrain,
        law(),
        history,
    )
    .second_piola[0][0];
    let mut x = 1.012;
    let mut previous_error = f64::INFINITY;
    let mut ratios = Vec::new();
    for _ in 0..7 {
        let response = plastic_point(
            [[x, base[0][1], base[0][2]], base[1], base[2]],
            PlasticKinematics::SmallStrain,
            law(),
            history,
        );
        let error = (response.second_piola[0][0] - target).abs();
        if previous_error.is_finite() && previous_error > 0.0 {
            ratios.push(error / (previous_error * previous_error));
        }
        if error < 1e-12 {
            break;
        }
        x -= (response.second_piola[0][0] - target) / response.tangent[0][0];
        previous_error = error;
    }
    eprintln!("PL 2: Newton residual/error squared ratios {ratios:?}");
    assert!(ratios.len() >= 2);
    assert!(ratios.iter().all(|ratio| ratio.is_finite() && *ratio < 1.0));
}

#[test]
fn pl_4_large_strain_uniaxial_log_hardening_matches_curve() {
    let law = ElastoPlastic {
        young: 200_000.0,
        poisson: 0.3,
        yield_stress: 200.0,
        hardening: 1_000.0,
    };
    let steps = 50;
    let final_log_stretch = 1.5_f64.ln();
    let mut history = MaterialHistory::default();
    let mut response = plastic_point(
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        PlasticKinematics::Multiplicative,
        law,
        history,
    );
    let mut lateral = 1.0;
    for step in 1..=steps {
        let stretch = (final_log_stretch * step as f64 / steps as f64).exp();
        for _ in 0..30 {
            response = plastic_point(
                [
                    [stretch, 0.0, 0.0],
                    [0.0, lateral, 0.0],
                    [0.0, 0.0, lateral],
                ],
                PlasticKinematics::Multiplicative,
                law,
                history,
            );
            let residual = response.kirchhoff[1][1];
            if residual.abs() < 1e-10 {
                break;
            }
            let delta = 1e-6;
            let perturbed = plastic_point(
                [
                    [stretch, 0.0, 0.0],
                    [0.0, lateral + delta, 0.0],
                    [0.0, 0.0, lateral + delta],
                ],
                PlasticKinematics::Multiplicative,
                law,
                history,
            );
            let derivative = (perturbed.kirchhoff[1][1] - residual) / delta;
            lateral -= residual / derivative;
        }
        response = plastic_point(
            [
                [stretch, 0.0, 0.0],
                [0.0, lateral, 0.0],
                [0.0, 0.0, lateral],
            ],
            PlasticKinematics::Multiplicative,
            law,
            history,
        );
        history = response.history;
    }
    let actual = response.kirchhoff[0][0];
    let expected = law.yield_stress
        + law.young * law.hardening / (law.young + law.hardening)
            * (final_log_stretch - law.yield_stress / law.young);
    let error = (actual - expected).abs() / expected;
    let expected_plastic = final_log_stretch - actual / law.young;
    let plastic_error =
        (history.equivalent_plastic_strain - expected_plastic).abs() / expected_plastic;
    eprintln!(
        "PL 4: Kirchhoff stress {actual:.12} MPa, curve {expected:.12} MPa, stress error {error:.6e}, eq plastic {:.12}, log reference {expected_plastic:.12}, plastic error {plastic_error:.6e}, lateral stretch {lateral:.12}",
        history.equivalent_plastic_strain
    );
    assert!(error < 0.01, "large-strain stress error {error}");
    assert!(
        plastic_error < 0.01,
        "logarithmic plastic strain error {plastic_error}"
    );
}

use std::collections::BTreeMap;

use feather_core::fem::loads::Load;
use feather_core::fem::nonlinear::{NonlinearSolution, solve_nonlinear, tri6_membrane_plastic};
use feather_core::fem::supports::Supports;
use feather_core::fem::{SkinRegions, solve_linear};
use feather_core::mesh::{Lock, boundary_triangles};

const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
const HEX_TETS: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 3, 2, 7],
    [0, 2, 6, 7],
    [0, 6, 4, 7],
    [0, 4, 5, 7],
    [0, 5, 1, 7],
];

struct TestMesh {
    nodes: Vec<[f64; 3]>,
    tets: Vec<[u32; 10]>,
    faces: Vec<[u32; 6]>,
    face_ids: Vec<u32>,
}

fn box_mesh() -> TestMesh {
    let [nx, ny, nz] = [1_usize, 1_usize, 1_usize];
    let dimensions = [12.0, 3.0, 3.0];
    let mut nodes = Vec::new();
    for k in 0..=nz {
        for j in 0..=ny {
            for i in 0..=nx {
                nodes.push([
                    dimensions[0] * i as f64 / nx as f64,
                    dimensions[1] * j as f64 / ny as f64,
                    dimensions[2] * k as f64 / nz as f64,
                ]);
            }
        }
    }
    let hex = (0..8).map(|node| node as u32).collect::<Vec<_>>();
    let tets4 = HEX_TETS
        .iter()
        .map(|tet| tet.map(|node| hex[node]))
        .collect::<Vec<_>>();
    let boundary = boundary_triangles(&tets4);
    let mut edge_nodes = BTreeMap::new();
    let tets = tets4
        .iter()
        .map(|tet| {
            let mut result = [0; 10];
            result[..4].copy_from_slice(tet);
            for (local, &[a, b]) in EDGES.iter().enumerate() {
                let (a, b) = (tet[a], tet[b]);
                let key = (a.min(b), a.max(b));
                result[local + 4] = *edge_nodes.entry(key).or_insert_with(|| {
                    let index = nodes.len() as u32;
                    nodes.push(std::array::from_fn(|component| {
                        0.5 * (nodes[a as usize][component] + nodes[b as usize][component])
                    }));
                    index
                });
            }
            result
        })
        .collect();
    let face_ids = boundary
        .iter()
        .map(|face| {
            let center: [f64; 3] = std::array::from_fn(|component| {
                face.iter()
                    .map(|&node| nodes[node as usize][component])
                    .sum::<f64>()
                    / 3.0
            });
            if center[0].abs() < 1e-10 {
                0
            } else if (center[0] - dimensions[0]).abs() < 1e-10 {
                1
            } else if center[1].abs() < 1e-10 {
                2
            } else if (center[1] - dimensions[1]).abs() < 1e-10 {
                3
            } else if center[2].abs() < 1e-10 {
                4
            } else {
                5
            }
        })
        .collect();
    let faces = boundary
        .iter()
        .map(|face| {
            let mut result = [0; 6];
            result[..3].copy_from_slice(face);
            for local in 0..3 {
                let a = face[local];
                let b = face[(local + 1) % 3];
                result[local + 3] = edge_nodes[&(a.min(b), a.max(b))];
            }
            result
        })
        .collect();
    TestMesh {
        nodes,
        tets,
        faces,
        face_ids,
    }
}

fn solve_force(
    mesh: &TestMesh,
    flags: [bool; 3],
    force: [f64; 3],
    yield_stress: f64,
) -> Result<NonlinearSolution, String> {
    solve_force_with_progress(mesh, flags, force, yield_stress, &mut |_, _, _, _| false)
}

fn solve_force_with_progress(
    mesh: &TestMesh,
    flags: [bool; 3],
    force: [f64; 3],
    yield_stress: f64,
    progress: &mut dyn FnMut(&str, usize, f64, f64) -> bool,
) -> Result<NonlinearSolution, String> {
    solve_nonlinear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        &SkinRegions::solid(),
        1.0,
        [2000.0, 0.3, 0.0, yield_stress, 100.0],
        [0.0; 3],
        &Supports {
            fixed_faces: vec![0],
            ..Supports::default()
        },
        &[Load::Force {
            faces: vec![1],
            f: force,
        }],
        flags[0],
        flags[1],
        flags[2],
        progress,
    )
}

fn solve_options(
    mesh: &TestMesh,
    flags: [bool; 3],
    load: f64,
    yield_stress: f64,
) -> Result<NonlinearSolution, String> {
    solve_force(mesh, flags, [load, 0.0, -0.4 * load], yield_stress)
}

fn difference(actual: &[f64], expected: &[f64]) -> f64 {
    let scale = expected
        .iter()
        .fold(0.0_f64, |scale, value| scale.max(value.abs()))
        .max(f64::MIN_POSITIVE);
    actual
        .iter()
        .zip(expected)
        .fold(0.0_f64, |maximum, (a, b)| maximum.max((a - b).abs()))
        / scale
}

#[test]
fn sw_2_unloaded_bar_keeps_only_plastic_strain() {
    let mesh = box_mesh();
    let average_tip_strain = |displacement: &[f64]| {
        let tip = mesh
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(node, position)| (position[0] == 12.0).then_some(node))
            .collect::<Vec<_>>();
        tip.iter()
            .map(|&node| displacement[3 * node] / 12.0)
            .sum::<f64>()
            / tip.len() as f64
    };
    let load = 0.135;
    let young = 2000.0;
    let result = solve_force(&mesh, [false, false, true], [load, 0.0, 0.0], 0.005).unwrap();
    let permanent = result.permanent_displacement.as_ref().unwrap();
    let expected = average_tip_strain(&result.contact.displacement) - load / 9.0 / young;
    let actual = average_tip_strain(permanent);
    let error = (actual - expected).abs() / expected;
    eprintln!(
        "SW 2: past-yield permanent strain {actual:.12}, eps - sigma/E {expected:.12}, relative error {error:.6e}"
    );
    assert!(expected > 0.0);
    assert!(error < 0.005, "permanent strain relative error {error}");
    let linear = solve_linear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        [young, 0.3, 0.0],
        [0.0; 3],
        &Supports {
            fixed_faces: vec![0],
            ..Supports::default()
        },
        &[Load::Force {
            faces: vec![1],
            f: [load, 0.0, 0.0],
        }],
        &mut |_, _, _| {},
    )
    .unwrap();
    let reference = result
        .contact
        .displacement
        .iter()
        .zip(linear)
        .map(|(loaded, linear)| loaded - linear)
        .collect::<Vec<_>>();
    assert_eq!(permanent, &reference);

    let below = solve_force(&mesh, [false, false, true], [0.02, 0.0, 0.0], 0.005).unwrap();
    let permanent = below.permanent_displacement.as_ref().unwrap();
    let maximum = permanent
        .iter()
        .fold(0.0_f64, |maximum, value| maximum.max(value.abs()));
    eprintln!("SW 2: below-yield maximum permanent displacement {maximum:.6e}");
    assert!(maximum < 1e-10, "permanent displacement {maximum}");
}

#[test]
fn sw_4_follower_load_has_one_bounded_permanent_deformation_solve_and_keeps_loaded_results() {
    let mesh = box_mesh();
    let mut permanent_newton_callbacks = 0_usize;
    let mut permanent_started = false;
    let result = solve_nonlinear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        &SkinRegions::solid(),
        1.0,
        [2000.0, 0.3, 0.0, 0.005, 100.0],
        [0.0; 3],
        &Supports {
            fixed_faces: vec![0],
            ..Supports::default()
        },
        &[Load::Pressure {
            faces: vec![1],
            p: 0.02,
        }],
        true,
        false,
        true,
        &mut |stage, _iteration, _, _| {
            if stage == "Permanent deformation" {
                permanent_started = true;
            } else if permanent_started && stage.starts_with("Newton") {
                permanent_newton_callbacks += 1;
            }
            false
        },
    )
    .unwrap();
    let loaded_stress = result
        .tet_quadrature
        .iter()
        .flatten()
        .flat_map(|state| state.cauchy.iter().flatten())
        .fold(0.0_f64, |maximum, value| maximum.max(value.abs()));
    let loaded_displacement = result
        .contact
        .displacement
        .iter()
        .fold(0.0_f64, |maximum, value| maximum.max(value.abs()));
    assert!(loaded_stress > 0.0);
    assert!(loaded_displacement > 0.0);
    assert!(result.load_fraction == 1.0);
    assert!(permanent_started);
    assert!(permanent_newton_callbacks <= 21);
    eprintln!(
        "permanent Newton callbacks {permanent_newton_callbacks}, permanent available {}",
        result.permanent_displacement.is_some()
    );
    if result.permanent_displacement.is_none() {
        assert_eq!(
            result.note.as_deref(),
            Some("The permanent deformation is not available.")
        );
    }
}

#[test]
fn sw_4_permanent_deformation_failure_keeps_loaded_results_and_progress_never_decreases() {
    let mesh = box_mesh();
    let mut progress = Vec::new();
    let mut stages = Vec::new();
    let completed = solve_force_with_progress(
        &mesh,
        [false, false, true],
        [0.135, 0.0, 0.0],
        0.005,
        &mut |stage, _, _, p| {
            stages.push(stage.to_string());
            progress.push(p);
            false
        },
    )
    .unwrap();
    let loaded = solve_force_with_progress(
        &mesh,
        [false, false, true],
        [0.135, 0.0, 0.0],
        0.005,
        &mut |stage, _, _, _| stage == "Permanent deformation",
    )
    .unwrap();
    assert!(loaded.permanent_displacement.is_none());
    assert_eq!(
        loaded.note.as_deref(),
        Some("The permanent deformation is not available.")
    );
    assert!(completed.permanent_displacement.is_some());
    assert!(stages.iter().any(|stage| stage == "Permanent deformation"));
    assert!(!stages.iter().any(|stage| stage.starts_with("Unload")));
    assert_eq!(completed.load_fraction, 1.0);
    assert_eq!(completed.contact.displacement, loaded.contact.displacement);
    assert_eq!(completed.tet_history, loaded.tet_history);
    assert_eq!(completed.skin_history, loaded.skin_history);
    for (actual, expected) in completed
        .tet_quadrature
        .iter()
        .flatten()
        .chain(completed.skin_quadrature.iter().flatten())
        .zip(
            loaded
                .tet_quadrature
                .iter()
                .flatten()
                .chain(loaded.skin_quadrature.iter().flatten()),
        )
    {
        assert_eq!(actual.deformation_gradient, expected.deformation_gradient);
        assert_eq!(actual.second_piola, expected.second_piola);
        assert_eq!(actual.cauchy, expected.cauchy);
        assert_eq!(
            actual.equivalent_plastic_strain,
            expected.equivalent_plastic_strain
        );
    }
    let decrease = progress
        .windows(2)
        .find(|pair| pair[1] < pair[0])
        .map(|pair| (pair[0], pair[1]));
    assert_eq!(decrease, None, "progress went backward: {progress:?}");
}

#[test]
fn pl_3_very_high_yield_matches_elasticity_for_each_kinematics() {
    let mesh = box_mesh();
    let load = 0.02;
    for (index, flags) in [[false, false], [true, false], [true, true]]
        .into_iter()
        .enumerate()
    {
        let plastic = solve_options(&mesh, [flags[0], flags[1], true], load, 1.0e300).unwrap();
        let (elastic, name) = if index == 0 {
            (
                solve_linear(
                    &mesh.nodes,
                    &mesh.tets,
                    &mesh.faces,
                    &mesh.face_ids,
                    &vec![Lock::Free; mesh.nodes.len()],
                    None,
                    [2000.0, 0.3, 0.0],
                    [0.0; 3],
                    &Supports {
                        fixed_faces: vec![0],
                        ..Supports::default()
                    },
                    &[Load::Force {
                        faces: vec![1],
                        f: [load, 0.0, -0.4 * load],
                    }],
                    &mut |_, _, _| {},
                )
                .unwrap(),
                "small",
            )
        } else {
            (
                solve_options(&mesh, [flags[0], flags[1], false], load, 1.0e300)
                    .unwrap()
                    .contact
                    .displacement,
                if flags[1] { "finite" } else { "Green-Lagrange" },
            )
        };
        let error = difference(&plastic.contact.displacement, &elastic);
        let equivalent = plastic
            .tet_history
            .iter()
            .flatten()
            .map(|history| history.equivalent_plastic_strain)
            .fold(0.0_f64, f64::max);
        eprintln!(
            "PL 3: {name} displacement relative difference {error:.6e}, equivalent plastic strain {equivalent:.3e}"
        );
        assert!(error < 1e-5, "{name} elastic difference {error}");
        assert_eq!(equivalent, 0.0);
    }
}

fn multiply(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn transpose(a: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| a[j][i]))
}

fn stress_invariants(stress: [[f64; 3]; 3]) -> [f64; 2] {
    let trace = stress[0][0] + stress[1][1] + stress[2][2];
    let deviatoric: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| stress[i][j] - trace / 3.0 * if i == j { 1.0 } else { 0.0 })
    });
    let q = (1.5
        * (0..3)
            .flat_map(|i| (0..3).map(move |j| (i, j)))
            .map(|(i, j): (usize, usize)| deviatoric[i][j] * deviatoric[i][j])
            .sum::<f64>())
    .sqrt();
    [trace, q]
}

#[test]
fn pl_5_rigid_rotation_after_yield_preserves_history_and_invariants() {
    let yielded_deformation = [
        [1.028, 0.012, -0.004],
        [0.006, 0.995, 0.005],
        [0.002, -0.003, 1.008],
    ];
    let rotation = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    for kinematics in [
        PlasticKinematics::GreenLagrange,
        PlasticKinematics::Multiplicative,
    ] {
        let yielded = plastic_point(
            yielded_deformation,
            kinematics,
            law(),
            MaterialHistory::default(),
        );
        let rotated = plastic_point(
            multiply(rotation, yielded_deformation),
            kinematics,
            law(),
            yielded.history,
        );
        let history_difference = (rotated.history.equivalent_plastic_strain
            - yielded.history.equivalent_plastic_strain)
            .abs();
        let unrotated =
            plastic_point(yielded_deformation, kinematics, law(), yielded.history).kirchhoff;
        let return_stress_error = (0..3)
            .flat_map(|i| (0..3).map(move |j| (i, j)))
            .map(|(i, j)| (unrotated[i][j] - yielded.kirchhoff[i][j]).abs())
            .fold(0.0_f64, f64::max);
        let expected = stress_invariants(unrotated);
        let stress = multiply(multiply(rotation, unrotated), transpose(rotation));
        let expected_rotated = stress_invariants(stress);
        let actual = stress_invariants(rotated.kirchhoff);
        let invariant_error = actual
            .iter()
            .zip(expected_rotated)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        eprintln!(
            "PL 5: {kinematics:?} equivalent strain difference {history_difference:.3e}, subsequent return stress error {return_stress_error:.3e}, invariants {expected:?}, rotated invariant error {invariant_error:.3e}"
        );
        assert!(yielded.history.equivalent_plastic_strain > 0.0);
        assert!(
            history_difference < 1e-12,
            "equivalent plastic strain difference {history_difference}"
        );
        assert!(
            return_stress_error < 1e-9,
            "subsequent stress error {return_stress_error}"
        );
        assert!(invariant_error < 1e-9, "invariant error {invariant_error}");
    }
}

#[test]
fn pl_6_cantilever_converges_for_all_eight_switch_combinations() {
    let mesh = box_mesh();
    for bits in 0..8 {
        let flags = [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0];
        let (load_fraction, equivalent, iterations) = if !flags[0] && !flags[1] && !flags[2] {
            let displacement = solve_linear(
                &mesh.nodes,
                &mesh.tets,
                &mesh.faces,
                &mesh.face_ids,
                &vec![Lock::Free; mesh.nodes.len()],
                None,
                [2000.0, 0.3, 0.0],
                [0.0; 3],
                &Supports {
                    fixed_faces: vec![0],
                    ..Supports::default()
                },
                &[Load::Force {
                    faces: vec![1],
                    f: [0.04, 0.0, -0.016],
                }],
                &mut |_, _, _| {},
            )
            .unwrap();
            assert!(displacement.iter().all(|value| value.is_finite()));
            (1.0, 0.0, 0)
        } else {
            let result = solve_options(&mesh, flags, 0.04, 0.005).unwrap();
            let equivalent = result
                .tet_history
                .iter()
                .flatten()
                .map(|history| history.equivalent_plastic_strain)
                .fold(0.0_f64, f64::max);
            (result.load_fraction, equivalent, result.iterations)
        };
        eprintln!(
            "PL 6: large rotation={} large strain={} plasticity={}, load fraction {load_fraction}, max equivalent plastic strain {equivalent:.6e}, final Newton iterations {iterations}",
            flags[0], flags[1], flags[2]
        );
        assert_eq!(load_fraction, 1.0, "switches {flags:?}");
    }
}

fn solve_with_stop_at(mesh: &TestMesh, stop_fraction: f64) -> Result<NonlinearSolution, String> {
    solve_nonlinear(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        &SkinRegions::solid(),
        1.0,
        [2000.0, 0.3, 0.0, 5.0, 100.0],
        [0.0; 3],
        &Supports {
            fixed_faces: vec![0],
            ..Supports::default()
        },
        &[Load::Force {
            faces: vec![1],
            f: [10_000.0, 0.0, -4_000.0],
        }],
        true,
        true,
        true,
        &mut |stage, _, _, p| {
            stage.starts_with("Load step") && stop_fraction > 0.0 && p == stop_fraction
        },
    )
}

#[test]
fn pl_7_failed_and_halved_steps_restore_committed_history() {
    let mesh = box_mesh();
    let cut = solve_with_stop_at(&mesh, -1.0).unwrap();
    eprintln!(
        "PL 7: cut solve load fraction {}, note {:?}, histories {}",
        cut.load_fraction,
        cut.note,
        cut.tet_history.len()
    );
    assert!(cut.load_fraction > 0.0 && cut.load_fraction < 1.0);
    let restored = solve_with_stop_at(&mesh, cut.load_fraction).unwrap();
    let maximum_equivalent = cut
        .tet_history
        .iter()
        .flatten()
        .map(|history| history.equivalent_plastic_strain)
        .fold(0.0_f64, f64::max);
    eprintln!(
        "PL 7: restored load fraction {}, max committed equivalent plastic strain {maximum_equivalent:.6e}, exact history match {}",
        restored.load_fraction,
        restored.tet_history == cut.tet_history
    );
    assert_eq!(restored.load_fraction, cut.load_fraction);
    assert_eq!(restored.contact.displacement, cut.contact.displacement);
    assert_eq!(restored.tet_history, cut.tet_history);
    assert_eq!(restored.skin_history, cut.skin_history);
}

#[cfg(feature = "threads")]
#[test]
fn pl_8_plastic_solve_is_identical_with_one_two_four_and_eight_threads() {
    let mesh = box_mesh();
    let faces = mesh
        .face_ids
        .iter()
        .enumerate()
        .filter_map(|(index, &id)| (id >= 2).then_some(index))
        .collect::<Vec<_>>();
    let regions = SkinRegions {
        thickness: vec![0.2; faces.len()],
        faces,
    };
    let run = || {
        solve_nonlinear(
            &mesh.nodes,
            &mesh.tets,
            &mesh.faces,
            &mesh.face_ids,
            &vec![Lock::Free; mesh.nodes.len()],
            None,
            &regions,
            0.5,
            [2000.0, 0.3, 0.0, 0.005, 100.0],
            [0.0; 3],
            &Supports {
                fixed_faces: vec![0],
                ..Supports::default()
            },
            &[Load::Force {
                faces: vec![1],
                f: [0.04, 0.0, -0.016],
            }],
            true,
            true,
            true,
            &mut |_, _, _, _| false,
        )
        .unwrap()
    };
    fn fingerprint(solution: &NonlinearSolution) -> u64 {
        let mut values = solution.contact.displacement.clone();
        for history in solution
            .tet_history
            .iter()
            .flatten()
            .chain(solution.skin_history.iter().flatten())
        {
            values.extend(history.plastic_strain.concat());
            values.extend(history.plastic_inverse_c.concat());
            values.push(history.equivalent_plastic_strain);
        }
        for state in solution
            .tet_quadrature
            .iter()
            .flatten()
            .chain(solution.skin_quadrature.iter().flatten())
        {
            values.extend(state.cauchy.concat());
            values.push(state.equivalent_plastic_strain);
        }
        values.iter().fold(0xcbf29ce484222325, |hash, value| {
            (hash ^ value.to_bits()).wrapping_mul(0x100000001b3)
        })
    }
    let serial = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(run);
    let expected = fingerprint(&serial);
    let equivalent = serial
        .tet_history
        .iter()
        .flatten()
        .chain(serial.skin_history.iter().flatten())
        .map(|history| history.equivalent_plastic_strain)
        .fold(0.0_f64, f64::max);
    eprintln!(
        "PL 8: 1 thread fingerprint {expected:016x}, max equivalent plastic strain {equivalent:.6e}"
    );
    assert!(equivalent > 0.0);
    for threads in [2, 4, 8] {
        let actual = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(run);
        let hash = fingerprint(&actual);
        eprintln!("PL 8: {threads} threads fingerprint {hash:016x}");
        assert_eq!(actual.contact.displacement, serial.contact.displacement);
        assert_eq!(actual.tet_history, serial.tet_history);
        assert_eq!(actual.skin_history, serial.skin_history);
        assert_eq!(hash, expected);
    }
}

#[test]
fn multiplicative_elastic_trial_with_nonidentity_history_and_zero_deviator_is_finite() {
    let history = MaterialHistory {
        plastic_strain: [[0.0; 3]; 3],
        plastic_inverse_c: [[4.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.25]],
        equivalent_plastic_strain: 0.04,
    };
    let response = plastic_point(
        [[0.5, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 2.0]],
        PlasticKinematics::Multiplicative,
        law(),
        history,
    );
    let tangent_scale = response
        .tangent
        .iter()
        .flatten()
        .fold(0.0_f64, |maximum, value| maximum.max(value.abs()));
    assert!(
        response
            .second_piola
            .iter()
            .flatten()
            .all(|v| v.is_finite())
    );
    assert!(response.kirchhoff.iter().flatten().all(|v| v.is_finite()));
    assert!(response.tangent.iter().flatten().all(|v| v.is_finite()));
    assert!(tangent_scale > 0.0);
    let stress_scale = response
        .second_piola
        .iter()
        .flatten()
        .fold(0.0_f64, |maximum, value| maximum.max(value.abs()));
    eprintln!(
        "zero-deviator review: max |S| {stress_scale:.6e}, max |tangent| {tangent_scale:.6e}, equivalent plastic strain {}",
        response.history.equivalent_plastic_strain
    );
    assert!(stress_scale < 1e-10);
    assert_eq!(response.history, history);
}

#[test]
fn multiplicative_history_obeys_isochoric_correction_under_rescaling() {
    let history = MaterialHistory {
        plastic_strain: [[0.0; 3]; 3],
        plastic_inverse_c: [[1.2, 0.0, 0.0], [0.0, 0.9, 0.0], [0.0, 0.0, 1.05]],
        equivalent_plastic_strain: 0.01,
    };
    let deformation = [[1.1, 0.0, 0.0], [0.0, 0.97, 0.0], [0.0, 0.0, 1.03]];
    let initial = plastic_point(
        deformation,
        PlasticKinematics::Multiplicative,
        law(),
        history,
    );
    let j: f64 = 1.1 * 0.97 * 1.03;
    let inverse_stretches = [
        1.0 / 1.1_f64.powi(2),
        1.0 / 0.97_f64.powi(2),
        1.0 / 1.03_f64.powi(2),
    ];
    let diagonal_a = [1.2, 0.9, 1.05];
    let elastic_b = [
        1.2 * 1.1_f64.powi(2),
        0.9 * 0.97_f64.powi(2),
        1.05 * 1.03_f64.powi(2),
    ];
    let b_trace = elastic_b.iter().sum::<f64>();
    let shear = law().young / (2.0 * (1.0 + law().poisson));
    let trial_deviatoric: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|column| {
            shear
                * j.powf(-2.0 / 3.0)
                * if i == column {
                    elastic_b[i] - b_trace / 3.0
                } else {
                    0.0
                }
        })
    });
    let returned = radial_return(
        trial_deviatoric,
        shear,
        law().yield_stress,
        law().hardening,
        history.equivalent_plastic_strain,
    );
    let analytic_error = (0..3)
        .map(|i| {
            let expected = returned.scale * diagonal_a[i]
                + j.powf(-2.0 / 3.0) * (1.0 - returned.scale) * b_trace / 3.0
                    * inverse_stretches[i];
            (initial.history.plastic_inverse_c[i][i] - expected).abs()
        })
        .fold(0.0_f64, f64::max);
    let volume_scale = 1.7;
    let scaled = plastic_point(
        deformation.map(|row| row.map(|value| volume_scale * value)),
        PlasticKinematics::Multiplicative,
        law(),
        history,
    );
    assert!(initial.history.equivalent_plastic_strain > history.equivalent_plastic_strain);
    let maximum_error = (0..3)
        .flat_map(|i| (0..3).map(move |j| (i, j)))
        .map(|(i, j)| {
            let correction = initial.history.plastic_inverse_c[i][j]
                - returned.scale * history.plastic_inverse_c[i][j];
            let expected = returned.scale * history.plastic_inverse_c[i][j]
                + correction / volume_scale.powi(2);
            (scaled.history.plastic_inverse_c[i][j] - expected).abs()
        })
        .fold(0.0_f64, f64::max);
    eprintln!(
        "isochoric history: analytic update error {analytic_error:.6e}, volumetric scale {volume_scale}, correction-split error {maximum_error:.6e}"
    );
    assert!(
        analytic_error < 1e-12,
        "analytic metric error {analytic_error}"
    );
    assert!(
        maximum_error < 1e-12,
        "maximum metric error {maximum_error}"
    );
}

#[test]
fn elastic_nonunit_jacobian_preserves_nonidentity_plastic_history() {
    let history = MaterialHistory {
        plastic_strain: [[0.0; 3]; 3],
        plastic_inverse_c: [[4.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.25]],
        equivalent_plastic_strain: 0.04,
    };
    let response = plastic_point(
        [[0.65, 0.0, 0.0], [0.0, 1.3, 0.0], [0.0, 0.0, 2.6]],
        PlasticKinematics::Multiplicative,
        law(),
        history,
    );
    let j = 0.65_f64 * 1.3 * 2.6;
    eprintln!(
        "elastic history preservation: J {j:.6}, Cpinv matrix {:?}",
        response.history.plastic_inverse_c
    );
    assert!(j > 1.0);
    assert_eq!(response.history, history);
    assert!(response.tangent.iter().flatten().all(|v| v.is_finite()));
}

fn oriented_wall() -> [[f64; 3]; 6] {
    let corners = [[0.1, -0.2, 0.3], [1.4, 0.3, 0.5], [-0.2, 1.1, 0.9]];
    std::array::from_fn(|node| {
        if node < 3 {
            corners[node]
        } else {
            let a = corners[node - 3];
            let b = corners[(node - 2) % 3];
            std::array::from_fn(|component| 0.5 * (a[component] + b[component]))
        }
    })
}

fn maximum_tensor_component(values: &[[[f64; 3]; 3]]) -> f64 {
    values
        .iter()
        .flatten()
        .flatten()
        .fold(0.0_f64, |maximum, value| maximum.max(value.abs()))
}

#[test]
fn small_strain_plastic_oriented_wall_has_no_reference_prestress() {
    let result = tri6_membrane_plastic(
        &oriented_wall(),
        &[0.0; 18],
        law(),
        PlasticKinematics::SmallStrain,
        0.3,
        [MaterialHistory::default(); 6],
    )
    .unwrap();
    let force = result
        .internal_force
        .iter()
        .fold(0.0_f64, |maximum, value| maximum.max(value.abs()));
    let stress = maximum_tensor_component(
        &result
            .quadrature
            .iter()
            .map(|state| state.cauchy)
            .collect::<Vec<_>>(),
    );
    eprintln!(
        "oriented wall: maximum internal force {force:.6e}, maximum Cauchy component {stress:.6e}, max strain {:.6e}",
        result.max_principal_strain
    );
    assert!(force < 1e-10, "maximum internal force {force}");
    assert!(stress < 1e-10, "maximum Cauchy component {stress}");
    assert!(result.max_principal_strain < 1e-12);
}

#[test]
fn small_strain_plastic_out_of_plane_rigid_motion_has_no_linear_prestress() {
    let wall = oriented_wall();
    let angle = 1e-8_f64;
    let edge: [f64; 3] = std::array::from_fn(|component| wall[1][component] - wall[0][component]);
    let norm = edge.iter().map(|value| value * value).sum::<f64>().sqrt();
    let axis = edge.map(|value| value / norm);
    let (sine, cosine) = angle.sin_cos();
    let outer: [[f64; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| axis[i] * axis[j]));
    let cross = [
        [0.0, -axis[2], axis[1]],
        [axis[2], 0.0, -axis[0]],
        [-axis[1], axis[0], 0.0],
    ];
    let rotation: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            (1.0 - cosine) * outer[i][j] + sine * cross[i][j] + if i == j { cosine } else { 0.0 }
        })
    });
    let translation = [0.2, -0.1, 0.3];
    let displacement: [f64; 18] = std::array::from_fn(|index| {
        let node = index / 3;
        let component = index % 3;
        translation[component] - wall[node][component]
            + (0..3)
                .map(|j| rotation[component][j] * wall[node][j])
                .sum::<f64>()
    });
    let result = tri6_membrane_plastic(
        &wall,
        &displacement,
        law(),
        PlasticKinematics::SmallStrain,
        0.3,
        [MaterialHistory::default(); 6],
    )
    .unwrap();
    let force = result
        .internal_force
        .iter()
        .fold(0.0_f64, |maximum, value| maximum.max(value.abs()));
    let second_edge: [f64; 3] =
        std::array::from_fn(|component| wall[2][component] - wall[0][component]);
    let reference_normal = [
        edge[1] * second_edge[2] - edge[2] * second_edge[1],
        edge[2] * second_edge[0] - edge[0] * second_edge[2],
        edge[0] * second_edge[1] - edge[1] * second_edge[0],
    ];
    let normal_norm = reference_normal
        .iter()
        .map(|value| value * value)
        .sum::<f64>()
        .sqrt();
    let normal = reference_normal.map(|value| value / normal_norm);
    let e2 = [
        normal[1] * axis[2] - normal[2] * axis[1],
        normal[2] * axis[0] - normal[0] * axis[2],
        normal[0] * axis[1] - normal[1] * axis[0],
    ];
    let frame = [axis, e2, normal];
    let mut maximum_in_plane = 0.0_f64;
    let mut maximum_transverse_shear = 0.0_f64;
    for state in result.quadrature {
        let local: [[f64; 3]; 3] = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                (0..3)
                    .flat_map(|a| (0..3).map(move |b| (a, b)))
                    .map(|(a, b)| frame[a][i] * state.cauchy[a][b] * frame[b][j])
                    .sum()
            })
        });
        for (i, j) in [(0, 0), (1, 1), (0, 1), (1, 0)] {
            maximum_in_plane = maximum_in_plane.max(local[i][j].abs());
        }
        maximum_transverse_shear = maximum_transverse_shear
            .max(local[1][2].abs())
            .max(local[2][1].abs());
    }
    eprintln!(
        "out-of-plane rigid motion: angle {angle:.1e}, maximum internal force {force:.6e}, maximum in-plane Cauchy component {maximum_in_plane:.6e}, transverse shear {maximum_transverse_shear:.6e}"
    );
    assert!(force < 1e-8, "maximum internal force {force}");
    assert!(
        maximum_in_plane < 1e-8,
        "in-plane stress {maximum_in_plane}"
    );
    assert!(
        maximum_transverse_shear < 1e-8,
        "transverse shear must vanish to first order, got {maximum_transverse_shear}"
    );
}
