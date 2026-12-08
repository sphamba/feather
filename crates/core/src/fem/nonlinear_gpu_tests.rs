use super::*;
use crate::fem::elastic::{INFILL_MODULUS_N, INFILL_STRENGTH_N};

const MATERIAL: [f64; 7] = [
    2000.0,
    0.3,
    0.0,
    20.0,
    100.0,
    INFILL_STRENGTH_N,
    INFILL_MODULUS_N,
];
const INFILL: f64 = 0.6;
const DEFORMATION: [[f64; 3]; 3] = [
    [1.025, -0.018, 0.012],
    [0.025, 0.985, -0.014],
    [-0.009, 0.022, 1.03],
];
/// Large rotation, large strain and plasticity.
const PHYSICS: [(&str, [bool; 3]); 5] = [
    ("elastic", [true, false, false]),
    ("neo-Hookean", [false, true, false]),
    ("small-strain plastic", [false, false, true]),
    ("Green-Lagrange plastic", [true, false, true]),
    ("multiplicative plastic", [false, true, true]),
];

fn gpu() -> bool {
    match pollster::block_on(crate::gpu::init()) {
        Ok(adapter) => {
            eprintln!("GPU adapter: {adapter}");
            true
        }
        Err(error) => {
            eprintln!("Test skipped. There is no GPU adapter: {error}");
            false
        }
    }
}

#[derive(Default)]
struct Mesh {
    nodes: Vec<Point>,
    tets: Vec<[u32; 10]>,
    prisms: Vec<[u32; 15]>,
    pyramids: Vec<[u32; 13]>,
}

impl Mesh {
    fn pattern(&self) -> Pattern {
        Pattern {
            matrix: BsrMatrix::mixed_pattern(
                self.nodes.len(),
                &self.tets,
                &self.prisms,
                &self.pyramids,
            ),
            colors: [
                color_elements(&self.tets),
                color_elements(&self.prisms),
                color_elements(&self.pyramids),
            ],
        }
    }

    fn device(&self, physics: [bool; 3], device: TangentDevice) -> GpuTangent {
        let [large_rotation, large_strain, plasticity] = physics;
        GpuTangent::new(
            &self.nodes,
            &self.tets,
            &self.prisms,
            &self.pyramids,
            &vec![false; self.tets.len()],
            &gpu_params(
                MATERIAL,
                INFILL,
                None,
                large_rotation,
                large_strain,
                plasticity,
            ),
            plasticity,
            device == TangentDevice::GpuMixed,
        )
        .unwrap()
    }

    fn assemble(
        &self,
        physics: [bool; 3],
        committed: Option<&NonlinearAssembly>,
        displacement: &[f64],
        gpu: Option<&mut GpuTangent>,
    ) -> NonlinearAssembly {
        let [large_rotation, large_strain, plasticity] = physics;
        let tet_history = committed.map_or_else(
            || vec![[MaterialHistory::default(); 4]; self.tets.len()],
            |assembly| assembly.tet_history.clone(),
        );
        let prism_history = committed.map_or_else(
            || vec![[MaterialHistory::default(); 9]; self.prisms.len()],
            |assembly| assembly.prism_history.clone(),
        );
        let pyramid_history = committed.map_or_else(
            || vec![[MaterialHistory::default(); 36]; self.pyramids.len()],
            |assembly| assembly.pyramid_history.clone(),
        );
        if let Some(gpu) = &gpu {
            gpu.upload_history(&tet_history, &prism_history, &pyramid_history);
        }
        crate::par::block_on(assemble_nonlinear(
            &self.nodes,
            &self.tets,
            &self.prisms,
            &self.pyramids,
            &vec![false; self.tets.len()],
            &[],
            &[],
            INFILL,
            MATERIAL,
            None,
            large_rotation,
            large_strain,
            plasticity,
            &tet_history,
            &prism_history,
            &pyramid_history,
            &[],
            1.0,
            displacement,
            &self.pattern(),
            gpu,
            false,
        ))
        .unwrap()
    }
}

fn tet() -> Vec<Point> {
    vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.1, 0.0],
        [0.1, 1.2, 0.0],
        [0.0, 0.2, 0.9],
        [0.5, 0.05, 0.0],
        [0.55, 0.65, 0.0],
        [0.05, 0.6, 0.0],
        [0.0, 0.1, 0.45],
        [0.5, 0.15, 0.45],
        [0.05, 0.7, 0.45],
    ]
}

fn prism() -> Vec<Point> {
    let outer = [[0.1, -0.2, 0.3], [0.0, 1.4, 0.5], [1.7, 0.1, 0.0]];
    let inner = outer.map(|point| [point[0] + 0.08, point[1] - 0.04, point[2] + 0.35]);
    let mut positions = vec![[0.0; 3]; 15];
    for (face, corners) in [outer, inner].into_iter().enumerate() {
        for i in 0..3 {
            positions[i + 3 * face] = corners[i];
            positions[i + 6 + 3 * face] = std::array::from_fn(|component| {
                0.5 * (corners[i][component] + corners[(i + 1) % 3][component])
            });
        }
    }
    for i in 0..3 {
        positions[i + 12] =
            std::array::from_fn(|component| 0.5 * (outer[i][component] + inner[i][component]));
    }
    positions
}

fn pyramid() -> Vec<Point> {
    let base = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
    let mut positions: Vec<Point> = base.iter().map(|&[x, y]| [x, y, 0.0]).collect();
    positions.push([0.1, -0.1, 1.2]);
    for i in 0..4 {
        let [x, y] = base[i];
        let [u, v] = base[(i + 1) % 4];
        positions.push([0.5 * (x + u), 0.5 * (y + v), 0.0]);
    }
    for corner in 0..4 {
        positions.push(std::array::from_fn(|component| {
            0.5 * (positions[corner][component] + positions[4][component])
        }));
    }
    positions
}

fn single(kind: usize) -> Mesh {
    let nodes = [tet, prism, pyramid][kind]();
    let cell = |count: usize| (0..count as u32).collect::<Vec<_>>();
    let mut mesh = Mesh::default();
    match kind {
        0 => mesh.tets.push(cell(10).try_into().unwrap()),
        1 => mesh.prisms.push(cell(15).try_into().unwrap()),
        _ => mesh.pyramids.push(cell(13).try_into().unwrap()),
    }
    mesh.nodes = nodes;
    mesh
}

fn deformed(nodes: &[Point], scale: f64) -> Vec<f64> {
    (0..3 * nodes.len())
        .map(|index| {
            let (node, component) = (index / 3, index % 3);
            let affine = (0..3)
                .map(|j| DEFORMATION[component][j] * nodes[node][j])
                .sum::<f64>()
                - nodes[node][component];
            scale * (affine + 0.002 * ((17 * index + 3) % 11) as f64)
        })
        .collect()
}

fn relative_difference(actual: &BsrMatrix, expected: &BsrMatrix) -> f64 {
    let values = |matrix: &BsrMatrix| matrix.values.as_flattened().as_flattened().to_vec();
    let (actual, expected) = (values(actual), values(expected));
    let scale = expected
        .iter()
        .fold(0.0_f64, |scale, value| scale.max(value.abs()));
    actual
        .iter()
        .zip(&expected)
        .map(|(actual, expected)| (actual - expected).abs() / scale)
        .fold(0.0, f64::max)
}

#[test]
fn gpu_element_matrices_match_the_cpu_for_each_element_and_physics() {
    if !gpu() {
        return;
    }
    for kind in 0..3 {
        let mesh = single(kind);
        let displacement = deformed(&mesh.nodes, 1.0);
        for (name, physics) in PHYSICS {
            let committed =
                physics[2].then(|| mesh.assemble(physics, None, &deformed(&mesh.nodes, 0.5), None));
            let cpu = mesh.assemble(physics, committed.as_ref(), &displacement, None);
            if physics[2] {
                let plastic = (cpu.tet_history.iter().flatten())
                    .chain(cpu.prism_history.iter().flatten())
                    .chain(cpu.pyramid_history.iter().flatten())
                    .any(|history| history.equivalent_plastic_strain > 0.0);
                assert!(plastic, "{name}: the case does not yield");
            }
            for (device, tolerance) in [
                (TangentDevice::GpuF32, 1e-4),
                (TangentDevice::GpuMixed, 1e-5),
            ] {
                let mut gpu = mesh.device(physics, device);
                let result =
                    mesh.assemble(physics, committed.as_ref(), &displacement, Some(&mut gpu));
                assert_eq!(result.internal_force, cpu.internal_force);
                let difference = relative_difference(&result.matrix, &cpu.matrix);
                eprintln!("element {kind}, {name}, {device:?}: {difference:e}");
                assert!(
                    difference < tolerance,
                    "element {kind}, {name}, {device:?}: relative difference {difference:e}"
                );
            }
        }
    }
}

const HEX_TETS: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 3, 2, 7],
    [0, 2, 6, 7],
    [0, 6, 4, 7],
    [0, 4, 5, 7],
    [0, 5, 1, 7],
];
const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

/// A 12 x 3 x 3 bar of TET10 elements with four cubes along x.
fn bar() -> Mesh {
    let corner = |i: usize, j: usize, k: usize| (i + 5 * (j + 2 * k)) as u32;
    let mut nodes = Vec::new();
    for k in 0..2 {
        for j in 0..2 {
            for i in 0..5 {
                nodes.push([3.0 * i as f64, 3.0 * j as f64, 3.0 * k as f64]);
            }
        }
    }
    let mut edges = std::collections::BTreeMap::new();
    let mut tets = Vec::new();
    for i in 0..4 {
        let hex: [u32; 8] =
            std::array::from_fn(|n| corner(i + (n & 1), (n >> 1) & 1, (n >> 2) & 1));
        for tet in HEX_TETS {
            let tet = tet.map(|node| hex[node]);
            let mut cell = [0; 10];
            cell[..4].copy_from_slice(&tet);
            for (local, [a, b]) in EDGES.into_iter().enumerate() {
                let (a, b) = (tet[a], tet[b]);
                cell[local + 4] = *edges.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    nodes.push(std::array::from_fn(|c| {
                        0.5 * (nodes[a as usize][c] + nodes[b as usize][c])
                    }));
                    nodes.len() as u32 - 1
                });
            }
            tets.push(cell);
        }
    }
    Mesh {
        nodes,
        tets,
        ..Mesh::default()
    }
}

#[test]
fn gpu_nonlinear_solve_matches_the_cpu_solve() {
    if !gpu() {
        return;
    }
    let mesh = bar();
    let supports = Supports {
        fixed_nodes: (0..mesh.nodes.len() as u32)
            .filter(|&node| mesh.nodes[node as usize][0] == 0.0)
            .collect(),
        ..Supports::default()
    };
    let tip: Vec<usize> = (0..mesh.nodes.len())
        .filter(|&node| mesh.nodes[node][0] == 12.0)
        .collect();
    let mut external = vec![0.0; 3 * mesh.nodes.len()];
    for &node in &tip {
        external[3 * node + 2] = -9.0 / tip.len() as f64;
    }
    for (name, physics) in [PHYSICS[3], PHYSICS[1]] {
        let [large_rotation, large_strain, plasticity] = physics;
        let solve = |device| {
            crate::par::block_on(solve_nonlinear_device(
                &mesh.nodes,
                &mesh.tets,
                &[],
                &[],
                &vec![true; mesh.tets.len()],
                &[],
                &[],
                &vec![Lock::Free; mesh.nodes.len()],
                None,
                1.0,
                MATERIAL,
                None,
                [0.0; 3],
                &supports,
                &[],
                &external,
                large_rotation,
                large_strain,
                plasticity,
                &mut |_, _, _, _| false,
                &mut |_, _, _| {},
                device,
            ))
            .unwrap()
        };
        let cpu = solve(TangentDevice::Cpu);
        let scale = cpu
            .contact
            .displacement
            .iter()
            .fold(0.0_f64, |scale, value| scale.max(value.abs()));
        for (device, solver, f32_solver) in [
            (TangentDevice::GpuF32, false, false),
            (TangentDevice::GpuMixed, false, false),
            (TangentDevice::GpuF32, true, false),
            (TangentDevice::GpuF32, true, true),
        ] {
            crate::gpu::set_solver(solver);
            crate::gpu::set_f32_solver(f32_solver);
            let gpu = solve(device);
            crate::gpu::set_solver(false);
            crate::gpu::set_f32_solver(false);
            let difference = (gpu.contact.displacement.iter())
                .zip(&cpu.contact.displacement)
                .map(|(gpu, cpu)| (gpu - cpu).abs())
                .fold(0.0, f64::max)
                / scale;
            eprintln!(
                "{name}, {device:?}, GPU solver {solver}, f32 solver {f32_solver}: {} and {} Newton iterations, relative difference {difference:e}",
                gpu.iterations, cpu.iterations
            );
            assert!(gpu.iterations.abs_diff(cpu.iterations) <= 2);
            assert!(
                difference < 1e-4,
                "{name}, {device:?}, {solver}, {f32_solver}: {difference:e}"
            );
        }
    }
}
