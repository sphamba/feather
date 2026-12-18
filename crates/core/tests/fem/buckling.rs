use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::sync::OnceLock;

use feather_core::fem::analysis::buckling::{self, Buckling};
use feather_core::fem::analysis::contact::ContactSolution;
use feather_core::fem::analysis::elastic::{INFILL_MODULUS_N, isotropic_d};
use feather_core::fem::analysis::modal::{self, Modal, RIGID_BODY_ERROR};
use feather_core::fem::assembly::BsrMatrix;
use feather_core::fem::model::loads::{Load, load_vector};
use feather_core::fem::model::supports::Supports;
use feather_core::fem::{Faces, solve_linear_contact};
use feather_core::mesh::{Lock, boundary_triangles};
use feather_core::solver::pcg;
use feather_core::solver::pmg::Multigrid;

const L: f64 = 40.0;
const B: f64 = 1.0;
const E: f64 = 2000.0;
const NU: f64 = 0.3;
const FORCE: f64 = 1.0;
const MATERIAL: [f64; 3] = [E, NU, 0.0];
const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
const HEX_TETS: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 3, 2, 7],
    [0, 2, 6, 7],
    [0, 6, 4, 7],
    [0, 4, 5, 7],
    [0, 5, 1, 7],
];

struct Mesh {
    nodes: Vec<[f64; 3]>,
    tets: Vec<[u32; 10]>,
    faces: Vec<[u32; 6]>,
    face_ids: Vec<u32>,
}

fn structured_column() -> Mesh {
    let [nx, ny, nz] = [12, 2, 2];
    let corner = |i, j, k| (i + (nx + 1) * (j + (ny + 1) * k)) as u32;
    let mut nodes = Vec::new();
    for k in 0..=nz {
        for j in 0..=ny {
            for i in 0..=nx {
                nodes.push([
                    L * i as f64 / nx as f64,
                    B * j as f64 / ny as f64,
                    B * k as f64 / nz as f64,
                ]);
            }
        }
    }

    let mut tets4 = Vec::new();
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let hex = [
                    corner(i, j, k),
                    corner(i + 1, j, k),
                    corner(i, j + 1, k),
                    corner(i + 1, j + 1, k),
                    corner(i, j, k + 1),
                    corner(i + 1, j, k + 1),
                    corner(i, j + 1, k + 1),
                    corner(i + 1, j + 1, k + 1),
                ];
                tets4.extend(HEX_TETS.iter().map(|tet| tet.map(|node| hex[node])));
            }
        }
    }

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
            } else if (center[0] - L).abs() < 1e-10 {
                1
            } else if center[1].abs() < 1e-10 {
                2
            } else if (center[1] - B).abs() < 1e-10 {
                3
            } else if center[2].abs() < 1e-10 {
                4
            } else {
                assert!((center[2] - B).abs() < 1e-10);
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
    Mesh {
        nodes,
        tets,
        faces,
        face_ids,
    }
}

fn mesh() -> &'static Mesh {
    static MESH: OnceLock<Mesh> = OnceLock::new();
    MESH.get_or_init(structured_column)
}

fn compression_load() -> [Load; 1] {
    [Load::Force {
        faces: vec![1],
        f: [-FORCE, 0.0, 0.0],
    }]
}

fn solve(mesh: &Mesh, supports: &Supports) -> ContactSolution {
    solve_linear_contact(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        MATERIAL,
        None,
        [0.0; 3],
        supports,
        &compression_load(),
        &mut |_, _, _, _| {},
    )
    .expect("linear column solve")
}

fn check(
    mesh: &Mesh,
    displacement: &[f64],
    matrix: &BsrMatrix,
    projectors: &[[[f64; 3]; 3]],
    mode_count: usize,
) -> Buckling {
    let result = buckling::check(
        &mesh.nodes,
        &mesh.tets,
        &[],
        &[],
        &vec![true; mesh.tets.len()],
        1.0,
        [E, NU, 0.0, INFILL_MODULUS_N],
        None,
        matrix,
        displacement,
        projectors,
        mode_count,
        &mut |stage, iteration, residual, _| {
            if stage != "Assembly" && (iteration == 0 || iteration % 25 == 0) {
                eprintln!("{stage} iteration {iteration}: residual {residual:e}");
            }
        },
    )
    .expect("buckling check");
    assert_eq!(result.factors.len(), result.modes.len());
    assert!(
        result
            .modes
            .iter()
            .all(|mode| mode.len() == displacement.len())
    );
    result
}

fn fixed_solution() -> &'static ContactSolution {
    static SOLUTION: OnceLock<ContactSolution> = OnceLock::new();
    SOLUTION.get_or_init(|| {
        solve(
            mesh(),
            &Supports {
                fixed_faces: vec![0],
                ..Supports::default()
            },
        )
    })
}

fn fixed_buckling() -> &'static Buckling {
    static RESULT: OnceLock<Buckling> = OnceLock::new();
    RESULT.get_or_init(|| {
        let solution = fixed_solution();
        check(
            mesh(),
            &solution.displacement,
            &solution.matrix,
            &solution.projectors,
            2,
        )
    })
}

fn analytic_fixed() -> f64 {
    PI.powi(2) * E * B.powi(4) / 12.0 / (4.0 * L.powi(2))
}

fn analytic_pinned() -> f64 {
    PI.powi(2) * E * B.powi(4) / 12.0 / L.powi(2)
}

fn node_at(mesh: &Mesh, point: [f64; 3]) -> usize {
    mesh.nodes
        .iter()
        .position(|candidate| {
            candidate
                .iter()
                .zip(point)
                .all(|(actual, expected)| (actual - expected).abs() < 1e-10)
        })
        .unwrap_or_else(|| panic!("no node at {point:?}"))
}

fn constrain_component(projectors: &mut [[[f64; 3]; 3]], node: usize, component: usize) {
    for row in 0..3 {
        projectors[node][row][component] = 0.0;
        projectors[node][component][row] = 0.0;
    }
}

fn pinned_buckling() -> &'static Buckling {
    static RESULT: OnceLock<Buckling> = OnceLock::new();
    RESULT.get_or_init(|| {
        let mesh = mesh();
        let matrix = BsrMatrix::assemble(&mesh.nodes, &mesh.tets, &isotropic_d(E, NU));
        let locks = vec![Lock::Free; mesh.nodes.len()];
        let load = load_vector(
            &mesh.nodes,
            &mesh.tets,
            Faces::tri6(&mesh.faces),
            &mesh.face_ids,
            &locks,
            None,
            1.0,
            0.0,
            [0.0; 3],
            &compression_load(),
        );
        let mut projectors =
            vec![[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]; mesh.nodes.len()];
        let bottom_center = node_at(mesh, [0.0, B / 2.0, B / 2.0]);
        let top_center = node_at(mesh, [L, B / 2.0, B / 2.0]);
        let bottom_off_axis = node_at(mesh, [0.0, 0.0, 0.0]);
        // A loaded pin must remain free in the axial direction. Resting the entire
        // top face axially would project away the applied compression instead.
        constrain_component(&mut projectors, bottom_center, 0);
        for component in [1, 2] {
            constrain_component(&mut projectors, bottom_center, component);
            constrain_component(&mut projectors, top_center, component);
        }
        // One additional transverse constraint removes rotation about the column axis.
        constrain_component(&mut projectors, bottom_off_axis, 2);

        let mut preconditioner =
            Multigrid::new(&matrix, &mesh.tets, &projectors).expect("pinned multigrid setup");
        let displacement = pcg::solve(
            &matrix,
            &load,
            &projectors,
            &mut preconditioner,
            &mut |_, _, _| {},
        )
        .expect("pinned linear solve");
        check(mesh, &displacement, &matrix, &projectors, 4)
    })
}

struct ContactBuckling {
    active: Buckling,
    bilateral: Buckling,
}

fn contact_buckling() -> &'static ContactBuckling {
    static RESULT: OnceLock<ContactBuckling> = OnceLock::new();
    RESULT.get_or_init(|| {
        let mesh = mesh();
        let fixed_side = Supports {
            fixed_faces: vec![2],
            ..Supports::default()
        };
        let active = solve(
            mesh,
            &Supports {
                lift_faces: vec![0],
                ..fixed_side.clone()
            },
        );
        let bottom_active = mesh
            .face_ids
            .iter()
            .zip(&active.active)
            .filter(|(id, _)| **id == 0)
            .map(|(_, active)| *active)
            .collect::<Vec<_>>();
        eprintln!(
            "bottom contact: {}/{} active faces",
            bottom_active.iter().filter(|active| **active).count(),
            bottom_active.len(),
        );
        assert!(
            bottom_active.iter().any(|active| *active),
            "the compressed bottom contact must have an active frozen set"
        );
        let bilateral = solve(
            mesh,
            &Supports {
                rests_on_faces: vec![0],
                ..fixed_side
            },
        );
        let active_buckling = check(
            mesh,
            &active.displacement,
            &active.matrix,
            &active.projectors,
            1,
        );
        let bilateral_buckling = check(
            mesh,
            &bilateral.displacement,
            &bilateral.matrix,
            &bilateral.projectors,
            1,
        );
        ContactBuckling {
            active: active_buckling,
            bilateral: bilateral_buckling,
        }
    })
}

#[test]
fn fixed_euler_column_matches_theory_and_has_degenerate_modes() {
    let result = fixed_buckling();
    assert!(
        result.factors.len() >= 2,
        "expected two positive fixed-column modes, got {:?}",
        result.factors
    );
    let computed = FORCE * result.factors[0];
    let analytic = analytic_fixed();
    let ratio = computed / analytic;
    eprintln!(
        "fixed Euler column: computed={computed:.9}, analytic={analytic:.9}, ratio={ratio:.6}, factors={:?}",
        result.factors
    );
    assert!(
        (ratio - 1.0).abs() <= 0.03,
        "fixed critical load {computed} differs from Euler load {analytic} by more than 3%"
    );
    let mode_difference = (result.factors[1] - result.factors[0]).abs() / result.factors[0];
    assert!(
        mode_difference <= 0.01,
        "first two fixed-column factors differ by {:.3}%: {:?}",
        100.0 * mode_difference,
        result.factors
    );
}

#[test]
fn pinned_euler_column_matches_theory() {
    let result = pinned_buckling();
    assert!(
        !result.factors.is_empty(),
        "expected a positive pinned-column mode"
    );
    let computed = FORCE * result.factors[0];
    let analytic = analytic_pinned();
    let ratio = computed / analytic;
    eprintln!(
        "pinned Euler column: computed={computed:.9}, analytic={analytic:.9}, ratio={ratio:.6}, factors={:?}",
        result.factors
    );
    assert!(
        (ratio - 1.0).abs() <= 0.03,
        "pinned critical load {computed} differs from Euler load {analytic} by more than 3%"
    );
}

#[test]
fn tension_has_no_positive_buckling_factor() {
    let solution = fixed_solution();
    let axial_strain = FORCE / (E * B * B);
    let tension: Vec<f64> = mesh()
        .nodes
        .iter()
        .flat_map(|point| {
            [
                axial_strain * point[0],
                -NU * axial_strain * point[1],
                -NU * axial_strain * point[2],
            ]
        })
        .collect();
    let result = check(mesh(), &tension, &solution.matrix, &solution.projectors, 3);
    eprintln!("tension mode factors={:?}", result.factors);
    assert!(
        result.factors.iter().all(|factor| *factor <= 0.0),
        "tension returned positive mode factors {:?}",
        result.factors
    );
    assert!(
        result.factors.is_empty(),
        "the public API should omit nonpositive mode factors {:?}",
        result.factors
    );
}

#[test]
fn twice_the_load_halves_the_buckling_factor() {
    let solution = fixed_solution();
    let doubled: Vec<f64> = solution
        .displacement
        .iter()
        .map(|value| 2.0 * value)
        .collect();
    let result = check(mesh(), &doubled, &solution.matrix, &solution.projectors, 2);
    assert_eq!(result.factors.len(), 2);
    for (doubled, baseline) in result.factors.iter().zip(&fixed_buckling().factors) {
        let ratio = doubled / baseline;
        assert!(
            (ratio - 0.5).abs() <= 0.01 * 0.5,
            "doubling the load gave factor ratio {ratio}, expected 0.5"
        );
    }
    let baseline = fixed_buckling().factors[0];
    let ratio = result.factors[0] / baseline;
    eprintln!(
        "twice-load first-factor ratio={ratio:.9}, factors={:?}",
        result.factors
    );
}

#[test]
fn active_contact_matches_bilateral_resting_support() {
    let result = contact_buckling();
    assert_eq!(result.active.factors.len(), 1);
    assert_eq!(result.bilateral.factors.len(), 1);
    let active = result.active.factors[0];
    let bilateral = result.bilateral.factors[0];
    let difference = (active - bilateral).abs() / bilateral;
    eprintln!(
        "contact/bilateral factors: active={active:.9}, bilateral={bilateral:.9}, ratio={:.9}",
        active / bilateral
    );
    assert!(
        difference <= 0.01,
        "active-contact factor {active} differs from bilateral factor {bilateral} by {:.3}%",
        100.0 * difference
    );
}

#[test]
fn more_than_three_buckling_modes_come_in_order() {
    let solution = fixed_solution();
    let result = check(
        mesh(),
        &solution.displacement,
        &solution.matrix,
        &solution.projectors,
        5,
    );
    eprintln!("five fixed-column factors={:?}", result.factors);
    assert_eq!(result.factors.len(), 5);
    assert!(result.factors.windows(2).all(|pair| pair[0] <= pair[1]));
    let ratio = result.factors[0] / fixed_buckling().factors[0];
    assert!((ratio - 1.0).abs() <= 0.01, "first factor ratio {ratio}");
}

const DENSITY: f64 = 1.2e-9;

fn vibration(supports: &Supports, mode_count: usize) -> Result<Modal, String> {
    let mesh = mesh();
    modal::check(
        &mesh.nodes,
        &mesh.tets,
        &[],
        &[],
        &vec![true; mesh.tets.len()],
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &vec![Lock::Free; mesh.nodes.len()],
        None,
        supports,
        1.0,
        [E, NU, DENSITY, INFILL_MODULUS_N],
        None,
        mode_count,
        &mut |_, _, _, _| {},
    )
}

#[test]
fn cantilever_frequencies_match_euler_bernoulli() {
    let result = vibration(
        &Supports {
            fixed_faces: vec![0],
            ..Supports::default()
        },
        3,
    )
    .expect("vibration check");
    let analytic = 1.875_104_f64.powi(2) / (2.0 * PI)
        * (E * B.powi(4) / 12.0 / (DENSITY * B * B * L.powi(4))).sqrt();
    eprintln!(
        "cantilever frequencies={:?} Hz, Euler-Bernoulli={analytic:.6} Hz",
        result.frequencies
    );
    assert_eq!(result.frequencies.len(), 3);
    assert_eq!(result.modes.len(), 3);
    for frequency in &result.frequencies[..2] {
        let ratio = frequency / analytic;
        assert!((ratio - 1.0).abs() <= 0.03, "frequency ratio {ratio}");
    }
    assert!(result.frequencies[2] > 1.5 * result.frequencies[1]);
}

#[test]
fn a_free_part_reports_rigid_body_modes() {
    for supports in [
        Supports::default(),
        Supports {
            rests_on_faces: vec![0],
            ..Supports::default()
        },
    ] {
        let error = vibration(&supports, 1)
            .err()
            .expect("a free part has no result");
        assert_eq!(error, RIGID_BODY_ERROR);
    }
}
