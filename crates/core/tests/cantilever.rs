use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use feather_core::fem::{
    assembly::BsrMatrix,
    elastic::isotropic_d,
    loads::{Load, load_vector},
    post::{Post, post_process},
    solve_linear,
    supports::{Supports, projectors},
};
use feather_core::mesh::{Lock, boundary_triangles};
use feather_core::solver::pcg::{self, BlockJacobi, Preconditioner};
use feather_core::solver::pmg::Multigrid;

const L: f64 = 100.0;
const B: f64 = 10.0;
const H: f64 = 10.0;
const E: f64 = 2000.0;
const NU: f64 = 0.3;
const FORCE: [f64; 3] = [0.0, 0.0, -10.0];
const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

struct Mesh {
    nodes: Vec<[f64; 3]>,
    tets: Vec<[u32; 10]>,
    faces: Vec<[u32; 6]>,
    face_ids: Vec<u32>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn volume(nodes: &[[f64; 3]], tet: [u32; 4]) -> f64 {
    let [a, b, c, d] = tet.map(|i| nodes[i as usize]);
    dot(sub(b, a), cross(sub(c, a), sub(d, a))) / 6.0
}

fn edge_key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

fn face_id(nodes: &[[f64; 3]], face: &[u32; 3]) -> (u32, [f64; 3]) {
    let p = face.map(|i| nodes[i as usize]);
    let center = [0, 1, 2].map(|k| p.iter().map(|p| p[k]).sum::<f64>() / 3.0);
    let tolerance = 1e-10;
    let candidates = [
        (center[0].abs() < tolerance, 0, [-1.0, 0.0, 0.0]),
        ((center[0] - L).abs() < tolerance, 1, [1.0, 0.0, 0.0]),
        (center[1].abs() < tolerance, 2, [0.0, -1.0, 0.0]),
        ((center[1] - B).abs() < tolerance, 3, [0.0, 1.0, 0.0]),
        (center[2].abs() < tolerance, 4, [0.0, 0.0, -1.0]),
        ((center[2] - H).abs() < tolerance, 5, [0.0, 0.0, 1.0]),
    ];
    let (id, normal) = candidates
        .iter()
        .find_map(|&(on_face, id, normal)| on_face.then_some((id, normal)))
        .unwrap();
    let (axis, coordinate) = match id {
        0 | 1 => (0, if id == 0 { 0.0 } else { L }),
        2 | 3 => (1, if id == 2 { 0.0 } else { B }),
        _ => (2, if id == 4 { 0.0 } else { H }),
    };
    assert!(p.iter().all(|p| (p[axis] - coordinate).abs() < tolerance));
    assert!(dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), normal) > 0.0);
    (id, normal)
}

fn structured_box(nz: usize) -> Mesh {
    let ny = nz;
    let nx = 10 * nz;
    let corner = |i, j, k| (i + (nx + 1) * (j + (ny + 1) * k)) as u32;
    let mut nodes = Vec::with_capacity((nx + 1) * (ny + 1) * (nz + 1));
    for k in 0..=nz {
        for j in 0..=ny {
            for i in 0..=nx {
                nodes.push([
                    L * i as f64 / nx as f64,
                    B * j as f64 / ny as f64,
                    H * k as f64 / nz as f64,
                ]);
            }
        }
    }

    let hex_tets = [
        [0, 1, 3, 7],
        [0, 3, 2, 7],
        [0, 2, 6, 7],
        [0, 6, 4, 7],
        [0, 4, 5, 7],
        [0, 5, 1, 7],
    ];
    let mut tets4 = Vec::with_capacity(6 * nx * ny * nz);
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
                tets4.extend(hex_tets.iter().map(|tet| tet.map(|i| hex[i])));
            }
        }
    }
    assert!(tets4.iter().all(|&tet| volume(&nodes, tet) > 0.0));
    let mesh_volume = tets4.iter().map(|&tet| volume(&nodes, tet)).sum::<f64>();
    assert!((mesh_volume - L * B * H).abs() < 1e-9 * L * B * H);

    let boundary = boundary_triangles(&tets4);
    let (face_ids, normals): (Vec<_>, Vec<_>) =
        boundary.iter().map(|face| face_id(&nodes, face)).unzip();
    assert_eq!(face_ids.len(), 4 * (nx * ny + ny * nz + nz * nx));
    for id in 0..=5 {
        assert!(face_ids.contains(&id));
    }

    let mut edge_nodes = BTreeMap::new();
    let tets = tets4
        .iter()
        .map(|tet| {
            let mut tet10 = [0; 10];
            tet10[..4].copy_from_slice(tet);
            for (local, edge) in EDGES.iter().enumerate() {
                let a = tet[edge[0]];
                let b = tet[edge[1]];
                let mid = *edge_nodes.entry(edge_key(a, b)).or_insert_with(|| {
                    let index = nodes.len() as u32;
                    nodes.push(
                        [0, 1, 2].map(|k| 0.5 * (nodes[a as usize][k] + nodes[b as usize][k])),
                    );
                    index
                });
                tet10[local + 4] = mid;
            }
            tet10
        })
        .collect::<Vec<_>>();

    let faces = boundary
        .iter()
        .map(|face| {
            let mut face6 = [0; 6];
            face6[..3].copy_from_slice(face);
            for local in 0..3 {
                let a = face[local];
                let b = face[(local + 1) % 3];
                face6[local + 3] = edge_nodes[&edge_key(a, b)];
            }
            let p = face6.map(|i| nodes[i as usize]);
            for local in 0..3 {
                let expected = [0, 1, 2].map(|k| 0.5 * (p[local][k] + p[(local + 1) % 3][k]));
                assert_eq!(p[local + 3], expected);
            }
            face6
        })
        .collect::<Vec<_>>();
    for (face, normal) in faces.iter().zip(normals) {
        let p = face.map(|i| nodes[i as usize]);
        assert!(dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), normal) > 0.0);
    }

    Mesh {
        nodes,
        tets,
        faces,
        face_ids,
    }
}

struct SolveTiming {
    setup: Duration,
    solve: Duration,
    coarse: Duration,
    iterations: usize,
}

fn benchmark_solve(mesh: &Mesh, multigrid: bool) -> (Vec<f64>, SolveTiming) {
    let material = [E, NU, 0.0];
    let loads = [Load::Force {
        faces: vec![1],
        f: FORCE,
    }];
    let supports = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    let setup_started = Instant::now();
    let matrix = BsrMatrix::assemble(&mesh.nodes, &mesh.tets, &isotropic_d(E, NU));
    let f = load_vector(
        &mesh.nodes,
        &mesh.tets,
        &mesh.faces,
        &mesh.face_ids,
        material[2],
        [0.0; 3],
        &loads,
    );
    let projectors = projectors(
        &mesh.nodes,
        &mesh.faces,
        &mesh.face_ids,
        &[],
        None,
        &supports,
    );
    let mut multigrid_preconditioner = None;
    let mut jacobi_preconditioner = None;
    let preconditioner: &mut dyn Preconditioner = if multigrid {
        multigrid_preconditioner
            .insert(Multigrid::new(&matrix, &mesh.tets, &projectors).expect("multigrid setup"))
    } else {
        jacobi_preconditioner
            .insert(BlockJacobi::new(&matrix, &projectors).expect("block Jacobi setup"))
    };
    let setup = setup_started.elapsed();
    let mut iterations = 0;
    let solve_started = Instant::now();
    let u = pcg::solve(
        &matrix,
        &f,
        &projectors,
        preconditioner,
        &mut |iteration, _| iterations = iteration,
    )
    .expect("benchmark solve");
    let solve = solve_started.elapsed();
    let coarse = multigrid_preconditioner
        .map(|preconditioner| preconditioner.coarse_time())
        .unwrap_or_default();
    (
        u,
        SolveTiming {
            setup,
            solve,
            coarse,
            iterations,
        },
    )
}

fn report_benchmark(nz: usize, mesh: &Mesh, name: &str, u: &[f64], timing: &SolveTiming) -> Post {
    let result = post_process(&mesh.nodes, &mesh.tets, u, [E, NU, 0.0]);
    let milliseconds = |duration: Duration| 1000.0 * duration.as_secs_f64();
    eprintln!(
        "nz={nz} preconditioner={name} dofs={} iterations={} setup_ms={:.2} solve_ms={:.2} coarse_ms={:.2} coarse_share={:.1}% max_u={:.12} max_mises={:.12}",
        u.len(),
        timing.iterations,
        milliseconds(timing.setup),
        milliseconds(timing.solve),
        milliseconds(timing.coarse),
        100.0 * timing.coarse.as_secs_f64() / timing.solve.as_secs_f64(),
        result.max_deformation,
        result.max_von_mises,
    );
    result
}

#[test]
#[ignore = "release benchmark"]
fn release_benchmark() {
    let cases = std::env::var("CANTILEVER_NZ")
        .map(|nz| vec![nz.parse::<usize>().unwrap()])
        .unwrap_or_else(|_| vec![1, 2, 4, 9]);
    let selected = std::env::var("CANTILEVER_PRECONDITIONER").unwrap_or_default();
    for nz in cases {
        let mesh = structured_box(nz);
        let mut reference = None;
        if selected != "multigrid" {
            let (u, timing) = benchmark_solve(&mesh, false);
            let result = report_benchmark(nz, &mesh, "block-jacobi", &u, &timing);
            reference = Some(result);
        }
        if selected != "block-jacobi" {
            let (u, timing) = benchmark_solve(&mesh, true);
            let result = report_benchmark(nz, &mesh, "multigrid", &u, &timing);
            if let Some(reference) = reference {
                assert!(
                    (result.max_deformation - reference.max_deformation).abs()
                        <= 0.005 * reference.max_deformation
                );
                assert!(
                    (result.max_von_mises - reference.max_von_mises).abs()
                        <= 0.005 * reference.max_von_mises
                );
            }
        }
    }
}

#[test]
fn timoshenko_cantilever_convergence_and_reactions() {
    let material = [E, NU, 0.0];
    let loads = [Load::Force {
        faces: vec![1],
        f: FORCE,
    }];
    let supports = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    let inertia = B * H.powi(3) / 12.0;
    let shear = E / (2.0 * (1.0 + NU));
    let reference =
        10.0 * L.powi(3) / (3.0 * E * inertia) + 10.0 * L / ((5.0 / 6.0) * shear * B * H);
    let mut errors = Vec::new();
    let started = Instant::now();

    for (
        nz,
        block_jacobi_iterations,
        expected_iterations,
        block_jacobi_max_deformation,
        block_jacobi_max_von_mises,
    ) in [
        (1, 324, 15, 1.9722600182735306, 4.121305688801805),
        (2, 626, 18, 1.9988949128111637, 5.170433399411985),
        (4, 1241, 42, 2.005036238449227, 5.7533070389616325),
    ] {
        let mesh = structured_box(nz);
        let locks = vec![Lock::Free; mesh.nodes.len()];
        let mut iterations = 0;
        let u = solve_linear(
            &mesh.nodes,
            &mesh.tets,
            &mesh.faces,
            &mesh.face_ids,
            &locks,
            None,
            material,
            [0.0; 3],
            &supports,
            &loads,
            &mut |iteration, _| iterations = iteration,
        )
        .unwrap();
        assert!(5 * iterations < block_jacobi_iterations);
        assert!(
            50 * iterations.abs_diff(expected_iterations) <= expected_iterations,
            "nz={nz}: iterations {iterations} differ from {expected_iterations} by more than 2%"
        );
        assert_eq!(u.len(), 3 * mesh.nodes.len());
        assert!(u.iter().all(|u| u.is_finite()));
        let result = post_process(&mesh.nodes, &mesh.tets, &u, material);
        assert!(
            (result.max_deformation - block_jacobi_max_deformation).abs()
                <= 0.005 * block_jacobi_max_deformation
        );
        assert!(
            (result.max_von_mises - block_jacobi_max_von_mises).abs()
                <= 0.005 * block_jacobi_max_von_mises
        );

        let tip_nodes = mesh
            .faces
            .iter()
            .zip(&mesh.face_ids)
            .filter(|(_, id)| **id == 1)
            .flat_map(|(face, _)| face.iter().copied())
            .collect::<BTreeSet<_>>();
        let tip = -tip_nodes
            .iter()
            .map(|&node| u[3 * node as usize + 2])
            .sum::<f64>()
            / tip_nodes.len() as f64;
        let error = (tip - reference).abs() / reference;
        assert!(
            errors.last().is_none_or(|&previous| error < previous),
            "nz={nz}: error {error} did not decrease from {:?}",
            errors.last()
        );
        errors.push(error);

        let fixed_nodes = mesh
            .faces
            .iter()
            .zip(&mesh.face_ids)
            .filter(|(_, id)| **id == 0)
            .flat_map(|(face, _)| face.iter().copied())
            .collect::<BTreeSet<_>>();
        let stiffness = BsrMatrix::assemble(&mesh.nodes, &mesh.tets, &isotropic_d(E, NU));
        let reaction = stiffness.mat_vec(&u);
        let external = load_vector(
            &mesh.nodes,
            &mesh.tets,
            &mesh.faces,
            &mesh.face_ids,
            material[2],
            [0.0; 3],
            &loads,
        );
        let reaction = fixed_nodes.iter().fold([0.0; 3], |mut sum, &node| {
            for (component, sum) in sum.iter_mut().enumerate() {
                let index = 3 * node as usize + component;
                *sum += reaction[index] - external[index];
            }
            sum
        });
        let reaction_error = (0..3)
            .map(|component| (reaction[component] + FORCE[component]).powi(2))
            .sum::<f64>()
            .sqrt()
            / 10.0;
        assert!(
            reaction_error < 1e-3,
            "nz={nz}: reaction {reaction:?}, relative error {reaction_error}"
        );
        eprintln!(
            "nz={nz}: {} nodes, {} tets, iterations={iterations}, tip={tip:.9} mm, reference={reference:.9} mm, max |u|={} mm, max Mises={} MPa, error={:.4}%, reaction error={reaction_error:.3e}",
            mesh.nodes.len(),
            mesh.tets.len(),
            result.max_deformation,
            result.max_von_mises,
            100.0 * error
        );
    }

    assert!(
        errors[2] < 0.02,
        "finest error {} is not below 2%",
        errors[2]
    );
    eprintln!("cantilever runtime: {:?}", started.elapsed());
}
