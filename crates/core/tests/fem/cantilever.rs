use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use feather_core::fem::Faces;
use feather_core::fem::{
    analysis::elastic::{Layered, isotropic_d},
    assembly::BsrMatrix,
    element::quadrature::{TRI6_POINTS, TRI6_WEIGHTS},
    element::shape::{tri6_derivatives, tri6_values},
    model::loads::{Load, load_vector},
    model::supports::{Supports, projectors},
    post::{Post, post_process},
    solve_linear, solve_linear_contact,
};
use feather_core::geometry::{Edge, Geometry, Vertex};
use feather_core::io::stl::Mesh as StlMesh;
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
    locks: Vec<Lock>,
    tets: Vec<[u32; 10]>,
    faces: Vec<[u32; 6]>,
    face_ids: Vec<u32>,
    geometry: Geometry,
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

fn box_geometry() -> Geometry {
    let vertices = (0..8)
        .map(|index| {
            [
                if index & 1 == 0 { 0.0 } else { L },
                if index & 2 == 0 { 0.0 } else { B },
                if index & 4 == 0 { 0.0 } else { H },
            ]
        })
        .collect::<Vec<_>>();
    let face = |axis: usize, value: f64| 2 * axis as u32 + u32::from(value != 0.0);
    let mut edges = Vec::new();
    for a in 0..vertices.len() {
        for b in a + 1..vertices.len() {
            let changed = (0..3)
                .filter(|&axis| vertices[a][axis] != vertices[b][axis])
                .collect::<Vec<_>>();
            if changed.len() != 1 {
                continue;
            }
            let axis = changed[0];
            let faces = (0..3)
                .filter(|&other| other != axis)
                .map(|other| face(other, vertices[a][other]))
                .collect();
            edges.push(Edge {
                points: vec![a as u32, b as u32],
                faces,
            });
        }
    }
    Geometry {
        mesh: StlMesh {
            vertices,
            triangles: vec![],
        },
        triangle_face: vec![],
        faces: vec![],
        edges,
        vertices: (0..8).map(|point| Vertex { point }).collect(),
        smoothed_edges: BTreeSet::new(),
    }
}

fn box_locks(nodes: &[[f64; 3]], geometry: &Geometry) -> Vec<Lock> {
    let tolerance = 1e-10;
    nodes
        .iter()
        .map(|point| {
            let bounds = [
                (point[0].abs() < tolerance).then_some(0.0),
                (point[1].abs() < tolerance).then_some(0.0),
                (point[2].abs() < tolerance).then_some(0.0),
            ];
            let upper = [
                ((point[0] - L).abs() < tolerance).then_some(L),
                ((point[1] - B).abs() < tolerance).then_some(B),
                ((point[2] - H).abs() < tolerance).then_some(H),
            ];
            let fixed = (0..3)
                .filter_map(|axis| bounds[axis].or(upper[axis]).map(|value| (axis, value)))
                .collect::<Vec<_>>();
            match fixed.as_slice() {
                [(_, x), (_, y), (_, z)] => {
                    let vertex = usize::from(*x != 0.0)
                        + 2 * usize::from(*y != 0.0)
                        + 4 * usize::from(*z != 0.0);
                    Lock::Corner(vertex as u32)
                }
                [_, _] => {
                    let edge = geometry
                        .edges
                        .iter()
                        .position(|edge| {
                            fixed.iter().all(|&(axis, value)| {
                                edge.points.iter().all(|&end| {
                                    (geometry.mesh.vertices[end as usize][axis] - value).abs()
                                        < tolerance
                                })
                            })
                        })
                        .unwrap();
                    Lock::Edge(edge as u32)
                }
                &[(axis, value)] => Lock::Face(2 * axis as u32 + u32::from(value != 0.0)),
                [] => Lock::Free,
                _ => unreachable!(),
            }
        })
        .collect()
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

    let geometry = box_geometry();
    let locks = box_locks(&nodes, &geometry);
    Mesh {
        nodes,
        locks,
        tets,
        faces,
        face_ids,
        geometry,
    }
}

fn mesh_load_vector(mesh: &Mesh, loads: &[Load]) -> Vec<f64> {
    load_vector(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &mesh.locks,
        Some(&mesh.geometry),
        1.0,
        0.0,
        [0.0; 3],
        loads,
    )
}

fn resultant(force: &[f64]) -> [f64; 3] {
    std::array::from_fn(|component| {
        force
            .as_chunks::<3>()
            .0
            .iter()
            .map(|node| node[component])
            .sum()
    })
}

fn reference_segment_distance(point: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let direction = sub(b, a);
    let length = dot(direction, direction);
    let fraction = if length == 0.0 {
        0.0
    } else {
        (dot(sub(point, a), direction) / length).clamp(0.0, 1.0)
    };
    let closest = std::array::from_fn(|axis| a[axis] + fraction * direction[axis]);
    dot(sub(point, closest), sub(point, closest)).sqrt()
}

fn reference_localized_load(
    mesh: &Mesh,
    polyline: &[[f64; 3]],
    radius: f64,
    fallback_vertex: Option<u32>,
) -> (Vec<f64>, f64) {
    let all_samples = mesh
        .faces
        .iter()
        .map(|face| {
            let positions = face.map(|node| mesh.nodes[node as usize]);
            TRI6_POINTS
                .iter()
                .zip(TRI6_WEIGHTS)
                .map(|(natural, weight)| {
                    let values = tri6_values(natural[0], natural[1]);
                    let point = std::array::from_fn(|axis| {
                        positions
                            .iter()
                            .zip(values)
                            .map(|(position, value)| position[axis] * value)
                            .sum()
                    });
                    let derivatives = tri6_derivatives(natural[0], natural[1]);
                    let mut tangents = [[0.0; 3]; 2];
                    for (position, derivative) in positions.iter().zip(derivatives) {
                        for direction in 0..2 {
                            for axis in 0..3 {
                                tangents[direction][axis] += position[axis] * derivative[direction];
                            }
                        }
                    }
                    let normal = cross(tangents[0], tangents[1]);
                    let distance = if polyline.len() == 1 {
                        reference_segment_distance(point, polyline[0], polyline[0])
                    } else {
                        polyline
                            .windows(2)
                            .map(|segment| {
                                reference_segment_distance(point, segment[0], segment[1])
                            })
                            .fold(f64::INFINITY, f64::min)
                    };
                    (point, distance, values, dot(normal, normal).sqrt() * weight)
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let mut area = 0.0;
    for samples in &all_samples {
        for (_, distance, _, sample_area) in samples {
            if *distance <= radius {
                area += sample_area;
            }
        }
    }
    let fallback = area == 0.0;
    let mut coefficients = vec![0.0; 3 * mesh.nodes.len()];
    for (face_index, (face, samples)) in mesh.faces.iter().zip(&all_samples).enumerate() {
        let seed = fallback_vertex.is_some_and(|vertex| {
            face.iter()
                .any(|&node| mesh.locks[node as usize] == Lock::Corner(vertex))
        });
        for (_, distance, values, sample_area) in samples {
            if *distance > radius && !(fallback && seed) {
                continue;
            }
            if fallback && !seed {
                continue;
            }
            area += if fallback { *sample_area } else { 0.0 };
            for local in 0..6 {
                coefficients[3 * face[local] as usize + 2] -= values[local] * sample_area;
            }
        }
        assert!(face_index < mesh.faces.len());
    }
    for value in &mut coefficients {
        *value *= 10.0 / area;
    }
    (coefficients, area)
}

fn assert_force_only_on_faces(mesh: &Mesh, force: &[f64], ids: &[u32]) {
    let allowed = mesh
        .faces
        .iter()
        .zip(&mesh.face_ids)
        .filter(|(_, id)| ids.contains(id))
        .flat_map(|(face, _)| face.iter().copied())
        .collect::<BTreeSet<_>>();
    for node in 0..mesh.nodes.len() as u32 {
        if !allowed.contains(&node) {
            assert!(
                force[3 * node as usize..3 * node as usize + 3]
                    .iter()
                    .all(|value| *value == 0.0)
            );
        }
    }
}

struct SolveTiming {
    setup: Duration,
    solve: Duration,
    assembly: Duration,
    coarse_matrix: Duration,
    coarse: Duration,
    kernels: pcg::KernelTiming,
    iterations: usize,
}

fn benchmark_solve(mesh: &Mesh, multigrid: bool) -> (Vec<f64>, SolveTiming) {
    let loads = [Load::Force {
        faces: vec![1],
        f: FORCE,
    }];
    let supports = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    let setup_started = Instant::now();
    let assembly_started = Instant::now();
    let matrix = BsrMatrix::assemble(&mesh.nodes, &mesh.tets, &isotropic_d(E, NU));
    let assembly = assembly_started.elapsed();
    let f = mesh_load_vector(mesh, &loads);
    let projectors = projectors(
        &mesh.nodes,
        Faces::tri6(&mesh.faces),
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
    pcg::reset_kernel_timing();
    let u = pcg::solve(
        &matrix,
        &f,
        &projectors,
        preconditioner,
        &mut |iteration, _, _| iterations = iteration,
    )
    .expect("benchmark solve");
    let kernels = pcg::kernel_timing();
    let solve = solve_started.elapsed();
    let (coarse, coarse_matrix) = multigrid_preconditioner
        .map(|preconditioner| {
            (
                preconditioner.coarse_time(),
                preconditioner.coarse_matrix_time(),
            )
        })
        .unwrap_or_default();
    (
        u,
        SolveTiming {
            setup,
            solve,
            assembly,
            coarse_matrix,
            coarse,
            kernels,
            iterations,
        },
    )
}

fn report_benchmark(nz: usize, mesh: &Mesh, name: &str, u: &[f64], timing: &SolveTiming) -> Post {
    let post_started = Instant::now();
    let result = post_process(&mesh.nodes, &mesh.tets, u, [E, NU, 0.0]);
    let post = post_started.elapsed();
    let milliseconds = |duration: Duration| 1000.0 * duration.as_secs_f64();
    eprintln!(
        "nz={nz} preconditioner={name} dofs={} iterations={} assembly_ms={:.2} setup_ms={:.2} coarse_matrix_ms={:.2} outer_pcg_mat_vec_ms={:.2} chebyshev_ms={:.2} coarse_solve_ms={:.2} vector_ops_ms={:.2} solve_ms={:.2} coarse_share={:.1}% post_ms={:.2} max_u={:.12} max_mises={:.12}",
        u.len(),
        timing.iterations,
        milliseconds(timing.assembly),
        milliseconds(timing.setup),
        milliseconds(timing.coarse_matrix),
        milliseconds(timing.kernels.outer_pcg_mat_vec),
        milliseconds(timing.kernels.chebyshev),
        milliseconds(timing.coarse),
        milliseconds(timing.kernels.vector_ops),
        milliseconds(timing.solve),
        100.0 * timing.coarse.as_secs_f64() / timing.solve.as_secs_f64(),
        milliseconds(post),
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

#[cfg(feature = "threads")]
#[test]
fn solve_and_post_are_identical_with_one_two_four_and_eight_threads() {
    let mesh = structured_box(7);
    let material = [E, NU, 0.0];
    let run = || {
        let (displacement, timing) = benchmark_solve(&mesh, true);
        let post = post_process(&mesh.nodes, &mesh.tets, &displacement, material);
        (displacement, timing.iterations, post)
    };
    let serial_pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let (serial_displacement, serial_iterations, serial) = serial_pool.install(run);
    for threads in [2, 4, 8] {
        let parallel_pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let (parallel_displacement, parallel_iterations, parallel) = parallel_pool.install(run);

        assert_eq!(parallel_displacement, serial_displacement);
        assert_eq!(parallel_iterations, serial_iterations);
        assert_eq!(parallel.deformation, serial.deformation);
        assert_eq!(parallel.stress, serial.stress);
        assert_eq!(parallel.stress_components, serial.stress_components);
        assert_eq!(parallel.regions, serial.regions);
        assert_eq!(parallel.max_deformation, serial.max_deformation);
        assert_eq!(parallel.max_deformation_at, serial.max_deformation_at);
        assert_eq!(parallel.max_von_mises, serial.max_von_mises);
        assert_eq!(parallel.max_von_mises_at, serial.max_von_mises_at);
        assert_eq!(parallel.deformation_gradients, serial.deformation_gradients);
    }
}

#[cfg(feature = "threads")]
#[test]
#[ignore = "release benchmark"]
fn release_thread_scaling_benchmark() {
    let nz = std::env::var("CANTILEVER_NZ")
        .map(|nz| nz.parse::<usize>().unwrap())
        .unwrap_or(17);
    assert!(nz > 0);
    let mesh = structured_box(nz);
    let milliseconds = |duration: Duration| 1000.0 * duration.as_secs_f64();
    for threads in [1, 2, 4, 8] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let (dofs, timing, post_time, max_u, max_mises) = pool.install(|| {
            let (u, timing) = benchmark_solve(&mesh, true);
            let post_started = Instant::now();
            let result = post_process(&mesh.nodes, &mesh.tets, &u, [E, NU, 0.0]);
            (
                u.len(),
                timing,
                post_started.elapsed(),
                result.max_deformation,
                result.max_von_mises,
            )
        });
        eprintln!(
            "solve_benchmark case=cantilever threads={threads} nz={nz} tets={} dofs={dofs} iterations={} setup_ms={:.3} solve_ms={:.3} assembly_solve_total_ms={:.3} post_ms={:.3} max_u={max_u:.12} max_mises={max_mises:.12}",
            mesh.tets.len(),
            timing.iterations,
            milliseconds(timing.setup),
            milliseconds(timing.solve),
            milliseconds(timing.setup + timing.solve),
            milliseconds(post_time),
        );
    }
}

#[cfg(feature = "threads")]
#[test]
#[ignore = "release benchmark"]
fn release_stage_timing_benchmark() {
    const NZ: usize = 17;
    let mesh = structured_box(NZ);
    assert_eq!(mesh.tets.len(), 294_780);
    let milliseconds = |duration: Duration| 1000.0 * duration.as_secs_f64();
    for threads in [1, 8] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let (dofs, timing, post, max_u, max_mises) = pool.install(|| {
            let (u, timing) = benchmark_solve(&mesh, true);
            let post_started = Instant::now();
            let result = post_process(&mesh.nodes, &mesh.tets, &u, [E, NU, 0.0]);
            (
                u.len(),
                timing,
                post_started.elapsed(),
                result.max_deformation,
                result.max_von_mises,
            )
        });
        eprintln!(
            "stage_timing_benchmark case=cantilever threads={threads} nz={NZ} tets={} dofs={dofs} iterations={} max_u={max_u:.12} max_mises={max_mises:.12} (ms)",
            mesh.tets.len(),
            timing.iterations,
        );
        eprintln!(
            "{:>10} {:>14} {:>12} {:>11} {:>12} {:>10} {:>8} {:>10}",
            "Assembly",
            "Coarse matrix",
            "PCG mat-vec",
            "Chebyshev",
            "Coarse solve",
            "Vector ops",
            "Post",
            "Total",
        );
        eprintln!(
            "{:>10.3} {:>14.3} {:>12.3} {:>11.3} {:>12.3} {:>10.3} {:>8.3} {:>10.3}",
            milliseconds(timing.assembly),
            milliseconds(timing.coarse_matrix),
            milliseconds(timing.kernels.outer_pcg_mat_vec),
            milliseconds(timing.kernels.chebyshev),
            milliseconds(timing.coarse),
            milliseconds(timing.kernels.vector_ops),
            milliseconds(post),
            milliseconds(timing.setup + timing.solve + post),
        );
    }
}

fn edge_between(mesh: &Mesh, a: u32, b: u32) -> u32 {
    mesh.geometry
        .edges
        .iter()
        .position(|edge| edge.points == [a, b] || edge.points == [b, a])
        .unwrap() as u32
}

fn assert_nodal_close(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert!(
            (actual - expected).abs() < 1e-10,
            "coefficient {index}: {actual} != {expected}"
        );
    }
}

#[test]
fn edge_force_nodal_sum_is_applied_force() {
    let mesh = structured_box(1);
    let loads = [Load::EdgeForce {
        edges: vec![edge_between(&mesh, 0, 1)],
        f: [3.0, -4.0, 12.0],
        radius: 4.0,
    }];
    let nodal = mesh_load_vector(&mesh, &loads);
    let actual = resultant(&nodal);
    for (actual, expected) in actual.into_iter().zip([3.0, -4.0, 12.0]) {
        assert!((actual - expected).abs() < 1e-10);
    }
}

#[test]
fn vertex_force_nodal_sum_is_applied_force() {
    let mesh = structured_box(1);
    let loads = [Load::VertexForce {
        vertices: vec![0],
        f: [3.0, -4.0, 12.0],
        radius: 4.0,
    }];
    let nodal = mesh_load_vector(&mesh, &loads);
    let actual = resultant(&nodal);
    for (actual, expected) in actual.into_iter().zip([3.0, -4.0, 12.0]) {
        assert!((actual - expected).abs() < 1e-10);
    }
}

#[test]
fn box_vertex_sphere_loads_only_corner_connected_faces() {
    let mesh = structured_box(1);
    let loads = [Load::VertexForce {
        vertices: vec![0],
        f: FORCE,
        radius: 4.0,
    }];
    let nodal = mesh_load_vector(&mesh, &loads);
    assert_force_only_on_faces(&mesh, &nodal, &[0, 2, 4]);
    let (expected, area) = reference_localized_load(&mesh, &[[0.0; 3]], 4.0, Some(0));
    assert_nodal_close(&nodal, &expected);
    assert!(area < 0.5 * (B * H + L * H + L * B));
}

#[test]
fn point_force_matches_vertex_force_at_the_same_position() {
    let mesh = structured_box(1);
    let vertex = mesh_load_vector(
        &mesh,
        &[Load::VertexForce {
            vertices: vec![0],
            f: FORCE,
            radius: 4.0,
        }],
    );
    let point = mesh_load_vector(
        &mesh,
        &[Load::PointForce {
            point: [0.0; 3],
            f: FORCE,
            radius: 4.0,
        }],
    );
    assert_nodal_close(&point, &vertex);
}

#[test]
fn straight_box_edge_loads_radius_strip_on_both_adjacent_faces() {
    let mesh = structured_box(1);
    let loads = [Load::EdgeForce {
        edges: vec![edge_between(&mesh, 0, 1)],
        f: FORCE,
        radius: 4.0,
    }];
    let nodal = mesh_load_vector(&mesh, &loads);
    assert_force_only_on_faces(&mesh, &nodal, &[0, 1, 2, 4]);
    let (expected, loaded_area) =
        reference_localized_load(&mesh, &[[0.0, 0.0, 0.0], [L, 0.0, 0.0]], 4.0, None);
    assert_nodal_close(&nodal, &expected);
    assert!(loaded_area > 0.0);
}

#[test]
fn curved_edge_pill_uses_every_polyline_segment() {
    let mut mesh = structured_box(1);
    let edge = edge_between(&mesh, 0, 1);
    let middle = mesh.geometry.mesh.vertices.len() as u32;
    mesh.geometry.mesh.vertices.push([L / 2.0, B, 0.0]);
    mesh.geometry.edges[edge as usize].points = vec![0, middle, 1];
    let polyline = [[0.0, 0.0, 0.0], [L / 2.0, B, 0.0], [L, 0.0, 0.0]];
    let loads = [Load::EdgeForce {
        edges: vec![edge],
        f: FORCE,
        radius: 2.0,
    }];

    let nodal = mesh_load_vector(&mesh, &loads);
    let (expected, area) = reference_localized_load(&mesh, &polyline, 2.0, None);
    let (chord, _) = reference_localized_load(&mesh, &[polyline[0], polyline[2]], 2.0, None);
    assert!(area > 0.0);
    assert_nodal_close(&nodal, &expected);
    assert!(
        nodal
            .iter()
            .zip(chord)
            .any(|(actual, chord)| { (actual - chord).abs() > 1e-10 })
    );
}

#[test]
fn multiple_vertex_force_divides_total_and_preserves_resultant() {
    let mesh = structured_box(1);
    let applied = [3.0, -4.0, 12.0];
    let force = |vertices| {
        mesh_load_vector(
            &mesh,
            &[Load::VertexForce {
                vertices,
                f: applied,
                radius: 4.0,
            }],
        )
    };
    let both = force(vec![0, 7]);
    let first = force(vec![0]);
    let second = force(vec![7]);

    for index in 0..both.len() {
        assert!((both[index] - 0.5 * (first[index] + second[index])).abs() < 1e-10);
    }
    for (actual, expected) in resultant(&both).into_iter().zip(applied) {
        assert!((actual - expected).abs() < 1e-10);
    }
}

fn append_disconnected(mesh: &mut Mesh, other: Mesh, offset: [f64; 3]) {
    let first = mesh.nodes.len() as u32;
    mesh.nodes.extend(
        other
            .nodes
            .into_iter()
            .map(|point| std::array::from_fn(|component| point[component] + offset[component])),
    );
    mesh.locks
        .extend((mesh.locks.len()..mesh.nodes.len()).map(|_| Lock::Free));
    mesh.tets.extend(
        other
            .tets
            .into_iter()
            .map(|tet| tet.map(|node| first + node)),
    );
    mesh.faces.extend(
        other
            .faces
            .into_iter()
            .map(|face| face.map(|node| first + node)),
    );
    mesh.face_ids.extend(other.face_ids);
}

#[test]
fn disconnected_thin_wall_face_gets_no_edge_load() {
    let mut mesh = structured_box(1);
    let other = structured_box(1);
    append_disconnected(&mut mesh, other, [0.0, -B - 0.5, 0.0]);
    let first_nodes = mesh.nodes.len() / 2;
    let loads = [Load::EdgeForce {
        edges: vec![edge_between(&mesh, 0, 1)],
        f: FORCE,
        radius: 4.0,
    }];
    let nodal = mesh_load_vector(&mesh, &loads);
    assert!(
        nodal[..3 * first_nodes]
            .iter()
            .any(|value| value.abs() > 1e-12)
    );
    assert!(nodal[3 * first_nodes..].iter().all(|value| *value == 0.0));
}

#[test]
fn smaller_edge_radius_decreases_loaded_area() {
    let mesh = structured_box(1);
    let edge = edge_between(&mesh, 0, 1);
    let area = |radius| {
        let loads = [Load::EdgeForce {
            edges: vec![edge],
            f: FORCE,
            radius,
        }];
        let nodal = mesh_load_vector(&mesh, &loads);
        let (expected, area) =
            reference_localized_load(&mesh, &[[0.0, 0.0, 0.0], [L, 0.0, 0.0]], radius, None);
        assert_nodal_close(&nodal, &expected);
        area
    };
    let larger = area(4.0);
    let smaller = area(2.0);
    assert!(smaller > 0.0);
    assert!(smaller < larger, "smaller={smaller}, larger={larger}");
}

#[test]
fn coarse_target_faces_receive_localized_load_fallback() {
    let mesh = structured_box(1);
    let loads = [Load::VertexForce {
        vertices: vec![0],
        f: FORCE,
        radius: 1e-8,
    }];
    let nodal = mesh_load_vector(&mesh, &loads);
    let (expected, reference_area) = reference_localized_load(&mesh, &[[0.0; 3]], 1e-8, Some(0));
    assert_nodal_close(&nodal, &expected);
    let seed_faces = mesh
        .faces
        .iter()
        .enumerate()
        .filter(|(_, face)| {
            face.iter()
                .any(|&node| mesh.locks[node as usize] == Lock::Corner(0))
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    assert!(!seed_faces.is_empty());
    let full_seed_area = seed_faces
        .into_iter()
        .map(|index| {
            let points: [u32; 3] = mesh.faces[index][..3].try_into().unwrap();
            let points = points.map(|node| mesh.nodes[node as usize]);
            dot(
                cross(sub(points[1], points[0]), sub(points[2], points[0])),
                cross(sub(points[1], points[0]), sub(points[2], points[0])),
            )
            .sqrt()
                / 2.0
        })
        .sum::<f64>();
    assert!((reference_area - full_seed_area).abs() < 1e-9);
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn tip_edge_cantilever_matches_euler_bernoulli_within_five_percent() {
    let mesh = structured_box(4);
    let tip_edge = edge_between(&mesh, 5, 7);
    let loads = [Load::EdgeForce {
        edges: vec![tip_edge],
        f: FORCE,
        radius: H,
    }];
    let supports = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    let displacement = solve_linear(
        &mesh.nodes,
        &mesh.tets,
        Faces::tri6(&mesh.faces),
        &mesh.face_ids,
        &mesh.locks,
        Some(&mesh.geometry),
        [E, NU, 0.0],
        [0.0; 3],
        &supports,
        &loads,
        &mut |_, _, _| {},
    )
    .unwrap();
    let result = post_process(&mesh.nodes, &mesh.tets, &displacement, [E, NU, 0.0]);
    let inertia = B * H.powi(3) / 12.0;
    let reference = 10.0 * L.powi(3) / (3.0 * E * inertia);
    let error = (result.max_deformation - reference).abs() / reference;
    assert!(
        error < 0.05,
        "tip deflection {} differs from {reference} by {:.3}%",
        result.max_deformation,
        100.0 * error
    );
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
        (1, 324, 16, 1.9722600182735306, 4.121305688801805),
        (2, 626, 18, 1.9988949128111637, 5.170433399411985),
        (4, 1241, 42, 2.005036238449227, 5.7533070389616325),
    ] {
        let mesh = structured_box(nz);
        let mut iterations = 0;
        let u = solve_linear(
            &mesh.nodes,
            &mesh.tets,
            Faces::tri6(&mesh.faces),
            &mesh.face_ids,
            &mesh.locks,
            Some(&mesh.geometry),
            material,
            [0.0; 3],
            &supports,
            &loads,
            &mut |iteration, _, _| iterations = iteration,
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
        let external = mesh_load_vector(&mesh, &loads);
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

#[test]
fn layered_cantilever_bends_with_the_modulus_along_the_bar() {
    let [young, poisson, young_z, poisson_z, shear_z] = [1900.0, 0.35, 1600.0, 0.32, 600.0];
    let mesh = structured_box(4);
    let supports = Supports {
        fixed_faces: vec![0],
        ..Supports::default()
    };
    let loads = [Load::Force {
        faces: vec![1],
        f: FORCE,
    }];
    let inertia = B * H.powi(3) / 12.0;
    for (axis, axial) in [([1.0, 0.0, 0.0], young_z), ([0.0, 0.0, 1.0], young)] {
        let u = solve_linear_contact(
            &mesh.nodes,
            &mesh.tets,
            Faces::tri6(&mesh.faces),
            &mesh.face_ids,
            &mesh.locks,
            Some(&mesh.geometry),
            [young, poisson, 0.0],
            Some(Layered {
                young_z,
                poisson_z,
                shear_z,
                axis,
            }),
            [0.0; 3],
            &supports,
            &loads,
            &mut |_, _, _, _| {},
        )
        .unwrap()
        .displacement;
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
        let reference =
            10.0 * L.powi(3) / (3.0 * axial * inertia) + 10.0 * L / ((5.0 / 6.0) * shear_z * B * H);
        let error = (tip - reference).abs() / reference;
        assert!(
            error < 0.02,
            "axis {axis:?}: tip {tip} differs from {reference} by {:.3}%",
            100.0 * error
        );
    }
}
