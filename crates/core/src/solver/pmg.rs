use std::future::Future;
use std::pin::Pin;

use crate::fem::assembly::BsrMatrix;
use crate::par::{map_reduce, phase};
use crate::solver::chebyshev::{Chebyshev, lambda_max};
use crate::solver::pcg::{
    BlockJacobi, ColumnJacobi, DOF_CHUNK, IDENTITY_BLOCK, MOVEMENT_ERROR, Preconditioner,
    VECTOR_CHUNK, dot, for_chunks_mut, for_chunks_mut2, project_in_place, timed_duration,
};

const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
const PRISM_EDGES: [[usize; 2]; 9] = [
    [0, 1],
    [1, 2],
    [2, 0],
    [3, 4],
    [4, 5],
    [5, 3],
    [0, 3],
    [1, 4],
    [2, 5],
];
const PYRAMID_EDGES: [[usize; 2]; 8] = [
    [0, 1],
    [1, 2],
    [2, 3],
    [3, 0],
    [0, 4],
    [1, 4],
    [2, 4],
    [3, 4],
];
const COARSE_LIMIT: usize = 150;
const COARSE_TOLERANCE: f64 = 1e-2;
const CHEBYSHEV_DEGREE: usize = 2;
const SMOOTHING_STEPS: usize = 2;
const SPECTRUM_LOWER: f64 = 0.3;
const SPECTRUM_UPPER: f64 = 1.1;

type Block = [[f64; 3]; 3];

pub struct Transfer {
    n_corners: usize,
    projectors: Vec<Block>,
    edges: Vec<[u32; 2]>,
    mid_offsets: Vec<usize>,
    mid_nodes: Vec<u32>,
    coarse_tets: Vec<[u32; 4]>,
    coarse_prisms: Vec<[u32; 6]>,
    coarse_pyramids: Vec<[u32; 5]>,
}

fn apply_block(block: &Block, x: [f64; 3]) -> [f64; 3] {
    if *block == IDENTITY_BLOCK {
        return x;
    }
    let mut y = [0.0; 3];
    for row in 0..3 {
        for column in 0..3 {
            y[row] += block[row][column] * x[column];
        }
    }
    y
}

fn multiply(a: &Block, b: &Block) -> Block {
    if *a == IDENTITY_BLOCK {
        return *b;
    }
    if *b == IDENTITY_BLOCK {
        return *a;
    }
    let mut product = [[0.0; 3]; 3];
    for row in 0..3 {
        for column in 0..3 {
            for k in 0..3 {
                product[row][column] += a[row][k] * b[k][column];
            }
        }
    }
    product
}

impl Transfer {
    pub fn new(n_nodes: usize, tets: &[[u32; 10]], projectors: &[Block]) -> Self {
        Self::new_mixed(n_nodes, tets, &[], &[], projectors)
    }

    pub fn new_mixed(
        n_nodes: usize,
        tets: &[[u32; 10]],
        prisms: &[[u32; 15]],
        pyramids: &[[u32; 13]],
        projectors: &[Block],
    ) -> Self {
        assert!(n_nodes <= projectors.len());
        let mut edges = vec![[u32::MAX; 2]; projectors.len() - n_nodes];
        let mut set_edge = |corners: &[u32], mid: u32, a: usize, b: usize| {
            assert!((mid as usize) >= n_nodes && (mid as usize) < projectors.len());
            let edge = [corners[a].min(corners[b]), corners[a].max(corners[b])];
            let stored = &mut edges[mid as usize - n_nodes];
            assert!(*stored == [u32::MAX; 2] || *stored == edge);
            *stored = edge;
        };
        for tet in tets {
            for &corner in &tet[..4] {
                assert!((corner as usize) < n_nodes);
            }
            for (local, &[a, b]) in EDGES.iter().enumerate() {
                set_edge(&tet[..4], tet[local + 4], a, b);
            }
        }
        for prism in prisms {
            for &corner in &prism[..6] {
                assert!((corner as usize) < n_nodes);
            }
            for (local, &[a, b]) in PRISM_EDGES.iter().enumerate() {
                set_edge(&prism[..6], prism[local + 6], a, b);
            }
        }
        for pyramid in pyramids {
            for &corner in &pyramid[..5] {
                assert!((corner as usize) < n_nodes);
            }
            for (local, &[a, b]) in PYRAMID_EDGES.iter().enumerate() {
                set_edge(&pyramid[..5], pyramid[local + 5], a, b);
            }
        }
        assert!(edges.iter().all(|edge| *edge != [u32::MAX; 2]));

        let mut mid_offsets = vec![0; n_nodes + 1];
        for edge in &edges {
            for &corner in edge {
                mid_offsets[corner as usize + 1] += 1;
            }
        }
        for corner in 0..n_nodes {
            mid_offsets[corner + 1] += mid_offsets[corner];
        }
        let mut cursors = mid_offsets[..n_nodes].to_vec();
        let mut mid_nodes = vec![0; 2 * edges.len()];
        for (local, edge) in edges.iter().enumerate() {
            for &corner in edge {
                let corner = corner as usize;
                mid_nodes[cursors[corner]] = (n_nodes + local) as u32;
                cursors[corner] += 1;
            }
        }
        let coarse_tets = tets
            .iter()
            .map(|tet| [tet[0], tet[1], tet[2], tet[3]])
            .collect();
        let coarse_prisms = prisms
            .iter()
            .map(|prism| prism[..6].try_into().unwrap())
            .collect();
        let coarse_pyramids = pyramids
            .iter()
            .map(|pyramid| pyramid[..5].try_into().unwrap())
            .collect();
        Self {
            n_corners: n_nodes,
            projectors: projectors.to_vec(),
            edges,
            mid_offsets,
            mid_nodes,
            coarse_tets,
            coarse_prisms,
            coarse_pyramids,
        }
    }

    pub fn prolong(&self, z_c: &[f64], z_f: &mut [f64]) {
        assert_eq!(z_c.len(), 3 * self.n_corners);
        assert_eq!(z_f.len(), 3 * self.projectors.len());
        for_chunks_mut(z_f, DOF_CHUNK, |range, z_f| {
            for node in range.start / 3..range.end / 3 {
                let value = if node < self.n_corners {
                    let coarse = apply_block(
                        &self.projectors[node],
                        [z_c[3 * node], z_c[3 * node + 1], z_c[3 * node + 2]],
                    );
                    apply_block(&self.projectors[node], coarse)
                } else {
                    let [a, b] = self.edges[node - self.n_corners].map(|node| node as usize);
                    let mut coarse = apply_block(
                        &self.projectors[a],
                        [z_c[3 * a], z_c[3 * a + 1], z_c[3 * a + 2]],
                    );
                    let other = apply_block(
                        &self.projectors[b],
                        [z_c[3 * b], z_c[3 * b + 1], z_c[3 * b + 2]],
                    );
                    for component in 0..3 {
                        coarse[component] = 0.5 * (coarse[component] + other[component]);
                    }
                    apply_block(&self.projectors[node], coarse)
                };
                let local = 3 * (node - range.start / 3);
                z_f[local..local + 3].copy_from_slice(&value);
            }
        });
    }

    pub fn restrict(&self, r_f: &[f64], r_c: &mut [f64]) {
        assert_eq!(r_f.len(), 3 * self.projectors.len());
        assert_eq!(r_c.len(), 3 * self.n_corners);
        for_chunks_mut(r_c, DOF_CHUNK, |range, r_c| {
            for corner in range.start / 3..range.end / 3 {
                let mut value = apply_block(
                    &self.projectors[corner],
                    [r_f[3 * corner], r_f[3 * corner + 1], r_f[3 * corner + 2]],
                );
                for &mid in &self.mid_nodes[self.mid_offsets[corner]..self.mid_offsets[corner + 1]]
                {
                    let mid = mid as usize;
                    let contribution = apply_block(
                        &self.projectors[mid],
                        [r_f[3 * mid], r_f[3 * mid + 1], r_f[3 * mid + 2]],
                    );
                    for component in 0..3 {
                        value[component] += 0.5 * contribution[component];
                    }
                }
                let value = apply_block(&self.projectors[corner], value);
                let local = 3 * (corner - range.start / 3);
                r_c[local..local + 3].copy_from_slice(&value);
            }
        });
    }

    pub fn coarse_matrix(&self, fine: &BsrMatrix) -> BsrMatrix {
        assert_eq!(fine.n_nodes(), self.projectors.len());
        let mut coarse = BsrMatrix::mixed_pattern(
            self.n_corners,
            &self.coarse_tets,
            &self.coarse_prisms,
            &self.coarse_pyramids,
        );
        coarse.values = map_reduce(
            self.n_corners,
            64,
            |range| {
                let base = coarse.row_offsets[range.start];
                let mut values = vec![[[0.0; 3]; 3]; coarse.row_offsets[range.end] - base];
                for i in range {
                    let left_corner = &self.projectors[i];
                    let fine_nodes = std::iter::once((i, 1.0)).chain(
                        self.mid_nodes[self.mid_offsets[i]..self.mid_offsets[i + 1]]
                            .iter()
                            .map(|&node| (node as usize, 0.5)),
                    );
                    for (a, w_ia) in fine_nodes {
                        let left = multiply(left_corner, &self.projectors[a]);
                        for block in fine.row_offsets[a]..fine.row_offsets[a + 1] {
                            let b = fine.columns[block];
                            if b < self.n_corners {
                                let right = multiply(&self.projectors[b], &self.projectors[b]);
                                add_block(
                                    &coarse,
                                    &mut values,
                                    base,
                                    i,
                                    b,
                                    w_ia,
                                    &left,
                                    &fine.values[block],
                                    &right,
                                );
                            } else {
                                for &j in &self.edges[b - self.n_corners] {
                                    let j = j as usize;
                                    let right = multiply(&self.projectors[b], &self.projectors[j]);
                                    add_block(
                                        &coarse,
                                        &mut values,
                                        base,
                                        i,
                                        j,
                                        0.5 * w_ia,
                                        &left,
                                        &fine.values[block],
                                        &right,
                                    );
                                }
                            }
                        }
                    }
                    let start = coarse.row_offsets[i];
                    let end = coarse.row_offsets[i + 1];
                    let diagonal =
                        start + coarse.columns[start..end].binary_search(&i).unwrap() - base;
                    for row in 0..3 {
                        for column in 0..3 {
                            values[diagonal][row][column] +=
                                f64::from(row == column) - self.projectors[i][row][column];
                        }
                    }
                }
                values
            },
            |mut a, mut b| {
                a.append(&mut b);
                a
            },
        )
        .unwrap_or_default();
        coarse
    }
}

#[allow(clippy::too_many_arguments)]
fn add_block(
    coarse: &BsrMatrix,
    values: &mut [Block],
    base: usize,
    row: usize,
    column: usize,
    weight: f64,
    left: &Block,
    fine: &Block,
    right: &Block,
) {
    let start = coarse.row_offsets[row];
    let end = coarse.row_offsets[row + 1];
    let offset = start + coarse.columns[start..end].binary_search(&column).unwrap() - base;
    let contribution = multiply(&multiply(left, fine), right);
    for i in 0..3 {
        for j in 0..3 {
            values[offset][i][j] += weight * contribution[i][j];
        }
    }
}

pub struct Multigrid<'a> {
    matrix: &'a BsrMatrix,
    transfer: Transfer,
    coarse: BsrMatrix,
    coarse_jacobi: Box<dyn Preconditioner>,
    smoother: Chebyshev,
    projectors: Vec<Block>,
    fine_residual: Vec<f64>,
    coarse_rhs: Vec<f64>,
    coarse_solution: Vec<f64>,
    coarse_residual: Vec<f64>,
    coarse_preconditioned: Vec<f64>,
    coarse_direction: Vec<f64>,
    coarse_matrix_direction: Vec<f64>,
    #[cfg(not(target_arch = "wasm32"))]
    coarse_time: std::time::Duration,
    #[cfg(not(target_arch = "wasm32"))]
    coarse_matrix_time: std::time::Duration,
    #[cfg(feature = "gpu")]
    gpu: Option<crate::gpu::GpuLevel>,
}

/// True if the linear solves of the calling thread use the f32 V-cycle on the GPU.
pub fn gpu_solver() -> bool {
    #[cfg(feature = "gpu")]
    return crate::gpu::solver();
    #[cfg(not(feature = "gpu"))]
    false
}

impl<'a> Multigrid<'a> {
    pub fn new(
        matrix: &'a BsrMatrix,
        tets: &[[u32; 10]],
        projectors: &[Block],
    ) -> Result<Self, String> {
        Self::new_mixed(matrix, tets, &[], &[], projectors)
    }

    pub fn new_mixed(
        matrix: &'a BsrMatrix,
        tets: &[[u32; 10]],
        prisms: &[[u32; 15]],
        pyramids: &[[u32; 13]],
        projectors: &[Block],
    ) -> Result<Self, String> {
        crate::par::block_on(Self::new_async(
            matrix, tets, prisms, pyramids, projectors, false,
        ))
    }

    /// With `gpu`, `lambda_max` and the V-cycle except the coarse solve run on the GPU in f32.
    pub async fn new_async(
        matrix: &'a BsrMatrix,
        tets: &[[u32; 10]],
        prisms: &[[u32; 15]],
        pyramids: &[[u32; 13]],
        projectors: &[Block],
        gpu: bool,
    ) -> Result<Self, String> {
        let n_corners = tets
            .iter()
            .flat_map(|tet| &tet[..4])
            .chain(prisms.iter().flat_map(|prism| &prism[..6]))
            .chain(pyramids.iter().flat_map(|pyramid| &pyramid[..5]))
            .max()
            .map(|&node| node as usize + 1)
            .unwrap_or(0);
        let transfer = phase("mg transfer", || {
            Transfer::new_mixed(n_corners, tets, prisms, pyramids, projectors)
        });
        #[cfg(not(target_arch = "wasm32"))]
        let coarse_matrix_started = std::time::Instant::now();
        let coarse = phase("mg coarse matrix", || transfer.coarse_matrix(matrix));
        #[cfg(not(target_arch = "wasm32"))]
        let coarse_matrix_time = coarse_matrix_started.elapsed();
        let (coarse_jacobi, mut fine_jacobi, _blocks) = phase("mg jacobi", || {
            let coarse_jacobi: Box<dyn Preconditioner> = if prisms.is_empty() && pyramids.is_empty()
            {
                Box::new(BlockJacobi::new(&coarse, &projectors[..n_corners])?)
            } else {
                Box::new(ColumnJacobi::new(
                    &coarse,
                    &projectors[..n_corners],
                    prisms,
                    pyramids,
                    false,
                )?)
            };
            let (fine_jacobi, blocks): (Box<dyn Preconditioner>, _) =
                if prisms.is_empty() && pyramids.is_empty() {
                    let jacobi = BlockJacobi::new(matrix, projectors)?;
                    #[cfg(feature = "gpu")]
                    let blocks = gpu.then(|| jacobi.gpu_blocks());
                    #[cfg(not(feature = "gpu"))]
                    let blocks = ();
                    (Box::new(jacobi), blocks)
                } else {
                    let jacobi = ColumnJacobi::new(matrix, projectors, prisms, pyramids, true)?;
                    #[cfg(feature = "gpu")]
                    let blocks = gpu.then(|| jacobi.gpu_blocks());
                    #[cfg(not(feature = "gpu"))]
                    let blocks = ();
                    (Box::new(jacobi), blocks)
                };
            Ok::<_, String>((coarse_jacobi, fine_jacobi, blocks))
        })?;
        #[cfg(feature = "gpu")]
        let mut level = match &_blocks {
            Some((index, inverses)) => Some(phase("gpu upload", || {
                crate::gpu::GpuLevel::new(
                    matrix,
                    projectors,
                    (index, inverses),
                    &transfer.mid_offsets,
                    &transfer.mid_nodes,
                    &transfer.edges,
                )
            })?),
            None => None,
        };
        #[cfg(not(feature = "gpu"))]
        let _ = gpu;
        #[cfg(feature = "gpu")]
        let lambda = match &level {
            Some(level) => {
                let start = super::chebyshev::lanczos_start(projectors);
                let (diagonal, off_diagonal) =
                    crate::par::phase_async("mg lambda", level.lanczos(&start)).await?;
                super::chebyshev::largest_tridiagonal_eigenvalue(&diagonal, &off_diagonal)
            }
            None => phase("mg lambda", || {
                lambda_max(matrix, fine_jacobi.as_mut(), projectors)
            }),
        };
        #[cfg(not(feature = "gpu"))]
        let lambda = phase("mg lambda", || {
            lambda_max(matrix, fine_jacobi.as_mut(), projectors)
        });
        if lambda <= 0.0 || !lambda.is_finite() {
            return Err(MOVEMENT_ERROR.to_string());
        }
        let smoother = Chebyshev::new(
            matrix,
            projectors,
            fine_jacobi,
            CHEBYSHEV_DEGREE,
            SPECTRUM_LOWER * lambda,
            SPECTRUM_UPPER * lambda,
        );
        #[cfg(feature = "gpu")]
        if let Some(level) = &mut level {
            level.smoother(&smoother.coefficients(), SMOOTHING_STEPS)?;
        }
        let n_fine = 3 * matrix.n_nodes();
        let n_coarse = 3 * n_corners;
        Ok(Self {
            matrix,
            transfer,
            coarse,
            coarse_jacobi,
            smoother,
            projectors: projectors.to_vec(),
            fine_residual: vec![0.0; n_fine],
            coarse_rhs: vec![0.0; n_coarse],
            coarse_solution: vec![0.0; n_coarse],
            coarse_residual: vec![0.0; n_coarse],
            coarse_preconditioned: vec![0.0; n_coarse],
            coarse_direction: vec![0.0; n_coarse],
            coarse_matrix_direction: vec![0.0; n_coarse],
            #[cfg(not(target_arch = "wasm32"))]
            coarse_time: std::time::Duration::ZERO,
            #[cfg(not(target_arch = "wasm32"))]
            coarse_matrix_time,
            #[cfg(feature = "gpu")]
            gpu: level,
        })
    }

    fn coarse_solve(&mut self) {
        for_chunks_mut2(
            &mut self.coarse_solution,
            &mut self.coarse_residual,
            VECTOR_CHUNK,
            |range, solution, residual| {
                solution.fill(0.0);
                residual.copy_from_slice(&self.coarse_rhs[range]);
            },
        );
        let rhs_norm = dot(&self.coarse_rhs, &self.coarse_rhs).sqrt();
        if rhs_norm == 0.0 {
            return;
        }
        self.coarse_jacobi
            .apply(&self.coarse_residual, &mut self.coarse_preconditioned);
        self.coarse_direction
            .copy_from_slice(&self.coarse_preconditioned);
        let mut rz = dot(&self.coarse_residual, &self.coarse_preconditioned);

        for iteration in 0..COARSE_LIMIT {
            crate::par::count("coarse iterations", 1);
            self.coarse
                .mat_vec_into(&self.coarse_direction, &mut self.coarse_matrix_direction);
            let curvature = dot(&self.coarse_direction, &self.coarse_matrix_direction);
            if rz <= 0.0 || curvature <= 0.0 || !rz.is_finite() || !curvature.is_finite() {
                break;
            }
            let alpha = rz / curvature;
            for_chunks_mut2(
                &mut self.coarse_solution,
                &mut self.coarse_residual,
                VECTOR_CHUNK,
                |range, solution, residual| {
                    for i in 0..solution.len() {
                        let index = range.start + i;
                        solution[i] += alpha * self.coarse_direction[index];
                        residual[i] -= alpha * self.coarse_matrix_direction[index];
                    }
                },
            );
            project_in_place(
                &mut self.coarse_residual,
                &self.transfer.projectors[..self.transfer.n_corners],
            );
            let relative_residual =
                dot(&self.coarse_residual, &self.coarse_residual).sqrt() / rhs_norm;
            if relative_residual < COARSE_TOLERANCE
                || iteration + 1 == COARSE_LIMIT
                || !relative_residual.is_finite()
            {
                break;
            }
            self.coarse_jacobi
                .apply(&self.coarse_residual, &mut self.coarse_preconditioned);
            let next_rz = dot(&self.coarse_residual, &self.coarse_preconditioned);
            let beta = next_rz / rz;
            for_chunks_mut(
                &mut self.coarse_direction,
                VECTOR_CHUNK,
                |range, direction| {
                    for (direction, &preconditioned) in
                        direction.iter_mut().zip(&self.coarse_preconditioned[range])
                    {
                        *direction = preconditioned + beta * *direction;
                    }
                },
            );
            rz = next_rz;
        }
    }
}

impl Multigrid<'_> {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn coarse_time(&self) -> std::time::Duration {
        self.coarse_time
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn coarse_matrix_time(&self) -> std::time::Duration {
        self.coarse_matrix_time
    }
}

impl Multigrid<'_> {
    fn timed_coarse_solve(&mut self) {
        let ((), _coarse_elapsed) = phase("mg coarse", || timed_duration(|| self.coarse_solve()));
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.coarse_time += _coarse_elapsed;
        }
    }

    #[cfg(feature = "gpu")]
    async fn apply_gpu(&mut self, r: &[f64], z: &mut [f64]) -> Result<(), String> {
        let Some(level) = &self.gpu else {
            unreachable!()
        };
        crate::par::phase_async("mg gpu pre", level.restrict(r, &mut self.coarse_rhs)).await?;
        self.timed_coarse_solve();
        let Some(level) = &self.gpu else {
            unreachable!()
        };
        crate::par::phase_async("mg gpu post", level.prolong(&self.coarse_solution, z)).await
    }

    fn apply_cpu(&mut self, r: &[f64], z: &mut [f64]) {
        for_chunks_mut(z, VECTOR_CHUNK, |_, z| z.fill(0.0));
        self.smoother.smooth_from_zero(self.matrix, r, z);
        for _ in 1..SMOOTHING_STEPS {
            self.smoother.smooth(self.matrix, r, z);
        }
        phase("mg residual", || {
            self.matrix.mat_vec_into(z, &mut self.fine_residual);
            for_chunks_mut(&mut self.fine_residual, VECTOR_CHUNK, |range, residual| {
                for (i, residual) in residual.iter_mut().enumerate() {
                    *residual = r[range.start + i] - *residual;
                }
            });
        });
        phase("mg restrict", || {
            self.transfer
                .restrict(&self.fine_residual, &mut self.coarse_rhs)
        });
        self.timed_coarse_solve();
        phase("mg prolong", || {
            self.transfer
                .prolong(&self.coarse_solution, &mut self.fine_residual);
            for_chunks_mut(z, VECTOR_CHUNK, |range, z| {
                for (value, &correction) in z.iter_mut().zip(&self.fine_residual[range]) {
                    *value += correction;
                }
            });
        });
        for _ in 0..SMOOTHING_STEPS {
            self.smoother.smooth(self.matrix, r, z);
        }
        project_in_place(z, &self.projectors);
    }
}

impl Preconditioner for Multigrid<'_> {
    fn apply(&mut self, r: &[f64], z: &mut [f64]) {
        crate::par::block_on(self.apply_async(r, z));
    }

    fn apply_async<'b>(
        &'b mut self,
        r: &'b [f64],
        z: &'b mut [f64],
    ) -> Pin<Box<dyn Future<Output = ()> + 'b>> {
        #[cfg(feature = "gpu")]
        if self.gpu.is_some() {
            return Box::pin(async move {
                if self.apply_gpu(r, z).await.is_err() {
                    z.fill(f64::NAN);
                }
            });
        }
        self.apply_cpu(r, z);
        Box::pin(std::future::ready(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fem::assembly::assemble;
    use crate::fem::elastic::isotropic_d;
    use crate::mesh::Point;

    const IDENTITY: Block = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn one_tet() -> (Vec<Point>, [[u32; 10]; 1]) {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.5, 0.0, 0.0],
            [0.5, 0.5, 0.0],
            [0.0, 0.5, 0.0],
            [0.0, 0.0, 0.5],
            [0.5, 0.0, 0.5],
            [0.0, 0.5, 0.5],
        ];
        (nodes, [[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]])
    }

    #[test]
    fn restriction_is_the_adjoint_of_prolongation() {
        let (_, tets) = one_tet();
        let mut projectors = [IDENTITY; 10];
        projectors[4] = [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        projectors[7] = [[0.5, 0.0, 0.5], [0.0, 1.0, 0.0], [0.5, 0.0, 0.5]];
        let transfer = Transfer::new(4, &tets, &projectors);
        let x: Vec<f64> = (0..12).map(|i| (i as f64 - 5.0) / 7.0).collect();
        let y: Vec<f64> = (0..30).map(|i| ((13 * i % 17) as f64) / 5.0).collect();
        let mut prolonged = vec![0.0; y.len()];
        let mut restricted = vec![0.0; x.len()];
        transfer.prolong(&x, &mut prolonged);
        transfer.restrict(&y, &mut restricted);
        let left: f64 = y.iter().zip(&prolonged).map(|(a, b)| a * b).sum();
        let right: f64 = restricted.iter().zip(&x).map(|(a, b)| a * b).sum();
        assert!((left - right).abs() < 1e-12, "{left} != {right}");
    }

    #[test]
    fn fixed_mid_edge_node_receives_zero() {
        let (_, tets) = one_tet();
        let mut projectors = [IDENTITY; 10];
        projectors[4] = [[0.0; 3]; 3];
        let transfer = Transfer::new(4, &tets, &projectors);
        let coarse: Vec<f64> = (0..12).map(|i| (i + 1) as f64).collect();
        let mut fine = vec![f64::NAN; 30];
        transfer.prolong(&coarse, &mut fine);
        assert_eq!(&fine[12..15], &[0.0; 3]);
    }

    #[test]
    fn v_cycle_reduces_energy_norm_of_random_error() {
        let (nodes, tets) = one_tet();
        let mut projectors = [IDENTITY; 10];
        projectors[..3].fill([[0.0; 3]; 3]);
        let matrix = assemble(&nodes, &tets, &isotropic_d(2000.0, 0.3));
        let mut solution: Vec<f64> = (0..30)
            .map(|i| ((13 * i + 7) % 17) as f64 / 8.0 - 1.0)
            .collect();
        project_in_place(&mut solution, &projectors);
        let b = matrix.mat_vec(&solution);
        let mut x = vec![0.0; 30];
        let mut multigrid = Multigrid::new(&matrix, &tets, &projectors).unwrap();
        let mut correction = vec![0.0; 30];
        multigrid.apply(&b, &mut correction);
        for (value, correction) in x.iter_mut().zip(correction) {
            *value += correction;
        }
        let error: Vec<f64> = solution.iter().zip(&x).map(|(s, x)| s - x).collect();
        let after = dot(&error, &matrix.mat_vec(&error));
        let before = dot(&solution, &b);
        assert!(after < before, "{after} !< {before}");
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn gpu_v_cycle_matches_the_cpu_v_cycle() {
        if let Err(error) = pollster::block_on(crate::gpu::init()) {
            eprintln!("Test skipped. There is no GPU adapter: {error}");
            return;
        }
        let (nodes, tets) = one_tet();
        let mut projectors = [IDENTITY; 10];
        projectors[..3].fill([[0.0; 3]; 3]);
        projectors[7] = [[0.5, 0.0, 0.5], [0.0, 1.0, 0.0], [0.5, 0.0, 0.5]];
        let matrix = assemble(&nodes, &tets, &isotropic_d(2000.0, 0.3));
        let mut r: Vec<f64> = (0..30).map(|i| ((7 * i + 3) % 11) as f64 - 5.0).collect();
        project_in_place(&mut r, &projectors);
        let v_cycle = |gpu| {
            let mut multigrid = crate::par::block_on(Multigrid::new_async(
                &matrix,
                &tets,
                &[],
                &[],
                &projectors,
                gpu,
            ))
            .unwrap();
            assert_eq!(multigrid.gpu.is_some(), gpu);
            let mut z = vec![0.0; 30];
            multigrid.apply(&r, &mut z);
            z
        };
        let (cpu, gpu) = (v_cycle(false), v_cycle(true));
        crate::gpu::close();
        let scale = cpu
            .iter()
            .fold(0.0_f64, |scale, value| scale.max(value.abs()));
        let difference = (gpu.iter().zip(&cpu))
            .map(|(gpu, cpu)| (gpu - cpu).abs())
            .fold(0.0, f64::max)
            / scale;
        assert!(difference < 1e-5, "{difference:e}");
    }

    #[test]
    fn coarse_matrix_is_symmetric() {
        let (nodes, tets) = one_tet();
        let projectors = [IDENTITY; 10];
        let transfer = Transfer::new(4, &tets, &projectors);
        let fine = assemble(&nodes, &tets, &isotropic_d(2000.0, 0.3));
        let coarse = transfer.coarse_matrix(&fine);
        for row in 0..4 {
            for column in 0..4 {
                let a = coarse.block(row, column).unwrap();
                let b = coarse.block(column, row).unwrap();
                for i in 0..3 {
                    for j in 0..3 {
                        assert!((a[i][j] - b[j][i]).abs() < 1e-10);
                    }
                }
            }
        }
    }

    #[test]
    fn coarse_matrix_preserves_rigid_body_modes() {
        let (nodes, tets) = one_tet();
        let projectors = [IDENTITY; 10];
        let transfer = Transfer::new(4, &tets, &projectors);
        let fine = assemble(&nodes, &tets, &isotropic_d(2000.0, 0.3));
        let coarse = transfer.coarse_matrix(&fine);
        for mode in 0..6 {
            let mut vector = vec![0.0; 12];
            for (node, &[x, y, z]) in nodes[..4].iter().enumerate() {
                let displacement = match mode {
                    0..=2 => std::array::from_fn(|component| f64::from(component == mode)),
                    3 => [0.0, -z, y],
                    4 => [z, 0.0, -x],
                    5 => [-y, x, 0.0],
                    _ => unreachable!(),
                };
                vector[3 * node..3 * node + 3].copy_from_slice(&displacement);
            }
            let result = coarse.mat_vec(&vector);
            assert!(
                result.iter().all(|value| value.abs() < 1e-8),
                "mode {mode}: {result:?}"
            );
        }
    }
}
