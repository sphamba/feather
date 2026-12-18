use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;

use crate::fem::assembly::BsrMatrix;
use crate::fem::element::inv3;
use crate::util::par::{ColoredPtr, map_reduce};

use super::log_progress;

pub(crate) const MOVEMENT_ERROR: &str = "The part can move. Add a support.";
pub(crate) const CONVERGENCE_ERROR: &str = "The linear solve did not converge.";
pub(crate) const VECTOR_CHUNK: usize = 4096;
pub(crate) const DOF_CHUNK: usize = 3 * VECTOR_CHUNK;
pub(crate) const IDENTITY_BLOCK: [[f64; 3]; 3] =
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, Default)]
pub struct KernelTiming {
    pub outer_pcg_mat_vec: std::time::Duration,
    pub chebyshev: std::time::Duration,
    pub vector_ops: std::time::Duration,
}

pub(crate) enum TimingKernel {
    OuterPcgMatVec,
    Chebyshev,
    VectorOps,
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    static KERNEL_TIMING: std::cell::Cell<KernelTiming> =
        std::cell::Cell::new(KernelTiming::default());
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn timed_duration<T>(f: impl FnOnce() -> T) -> (T, std::time::Duration) {
    fn total(timing: KernelTiming) -> std::time::Duration {
        timing.outer_pcg_mat_vec + timing.chebyshev + timing.vector_ops
    }

    let before = KERNEL_TIMING.with(|timing| total(timing.get()));
    let started = std::time::Instant::now();
    let result = f();
    let elapsed = started.elapsed();
    let nested = KERNEL_TIMING
        .with(|timing| total(timing.get()))
        .saturating_sub(before);
    (result, elapsed.saturating_sub(nested))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn timed<T>(kernel: TimingKernel, f: impl FnOnce() -> T) -> T {
    let (result, elapsed) = timed_duration(f);
    KERNEL_TIMING.with(|timing| {
        let mut summary = timing.get();
        match kernel {
            TimingKernel::OuterPcgMatVec => summary.outer_pcg_mat_vec += elapsed,
            TimingKernel::Chebyshev => summary.chebyshev += elapsed,
            TimingKernel::VectorOps => summary.vector_ops += elapsed,
        }
        timing.set(summary);
    });
    result
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn timed_duration<T>(f: impl FnOnce() -> T) -> (T, std::time::Duration) {
    (f(), std::time::Duration::ZERO)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn timed<T>(_: TimingKernel, f: impl FnOnce() -> T) -> T {
    f()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn reset_kernel_timing() {
    KERNEL_TIMING.with(|timing| timing.set(KernelTiming::default()));
}

#[cfg(not(target_arch = "wasm32"))]
pub fn kernel_timing() -> KernelTiming {
    KERNEL_TIMING.with(std::cell::Cell::get)
}

pub(crate) fn for_chunks_mut(
    values: &mut [f64],
    chunk: usize,
    f: impl Fn(Range<usize>, &mut [f64]) + Send + Sync,
) {
    timed(TimingKernel::VectorOps, || {
        crate::util::par::for_chunks_mut(values, chunk, |start, values| {
            f(start..start + values.len(), values);
        });
    });
}

pub(crate) fn for_chunks_mut2(
    first: &mut [f64],
    second: &mut [f64],
    chunk: usize,
    f: impl Fn(Range<usize>, &mut [f64], &mut [f64]) + Send + Sync,
) {
    timed(TimingKernel::VectorOps, || {
        crate::util::par::for_chunks_mut2(first, second, chunk, |start, first, second| {
            f(start..start + first.len(), first, second);
        });
    });
}

fn project(x: &[f64], projectors: &[[[f64; 3]; 3]]) -> Vec<f64> {
    let mut result = vec![0.0; x.len()];
    for_chunks_mut(&mut result, DOF_CHUNK, |range, result| {
        let first_node = range.start / 3;
        for (local, projector) in projectors[first_node..range.end / 3].iter().enumerate() {
            if *projector == IDENTITY_BLOCK {
                let node = first_node + local;
                result[3 * local..3 * local + 3].copy_from_slice(&x[3 * node..3 * node + 3]);
                continue;
            }
            for row in 0..3 {
                for column in 0..3 {
                    result[3 * local + row] +=
                        projector[row][column] * x[3 * (first_node + local) + column];
                }
            }
        }
    });
    result
}

pub(crate) fn project_in_place(x: &mut [f64], projectors: &[[[f64; 3]; 3]]) {
    for_chunks_mut(x, DOF_CHUNK, |range, x| {
        for (local, projector) in projectors[range.start / 3..range.end / 3]
            .iter()
            .enumerate()
        {
            if *projector == IDENTITY_BLOCK {
                continue;
            }
            let input = [x[3 * local], x[3 * local + 1], x[3 * local + 2]];
            for row in 0..3 {
                let mut value = 0.0;
                for column in 0..3 {
                    value += projector[row][column] * input[column];
                }
                x[3 * local + row] = value;
            }
        }
    });
}

/// Ties of a node to the nodes of a face: each row `ĉ` of `Ĉ` holds `ĉ · u + offset = 0`. The
/// rows are on the free directions of the node projectors, so the projection on the ties is
/// `x - Ĉᵀ (Ĉ Ĉᵀ)⁻¹ Ĉ x` on the independent rows. For the multipliers, a small value on the
/// diagonal of `Ĉ Ĉᵀ` gives equal multipliers to rows that are the same.
#[derive(Clone, Default)]
pub struct Couplings {
    rows: Vec<Vec<(usize, [f64; 3])>>,
    offsets: Vec<f64>,
    factor: Vec<f64>,
    regularized: Vec<f64>,
}

impl Couplings {
    // Dense Cholesky factor of all rows: good up to about 2000 ties. For more, factor each
    // connected contact patch alone or use a sparse factor.
    pub fn new(
        rows: Vec<Vec<(u32, [f64; 3])>>,
        offsets: Vec<f64>,
        projectors: &[[[f64; 3]; 3]],
    ) -> Self {
        let rows: Vec<Vec<(usize, [f64; 3])>> = rows
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|(node, c)| {
                        let p = projectors[node as usize];
                        (
                            node as usize,
                            std::array::from_fn(|i| (0..3).map(|j| p[i][j] * c[j]).sum()),
                        )
                    })
                    .collect()
            })
            .collect();
        let count = rows.len();
        let mut by_node = BTreeMap::<usize, Vec<(usize, [f64; 3])>>::new();
        for (index, row) in rows.iter().enumerate() {
            for &(node, c) in row {
                by_node.entry(node).or_default().push((index, c));
            }
        }
        let mut factor = vec![0.0; count * count];
        for entries in by_node.values() {
            for &(i, a) in entries {
                for &(j, b) in entries {
                    factor[i * count + j] += a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                }
            }
        }
        let mut regularized = factor.clone();
        cholesky(&mut factor, count, 0.0);
        cholesky(&mut regularized, count, 1e-12);
        Self {
            rows,
            offsets,
            factor,
            regularized,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    fn apply(&self, x: &[f64]) -> Vec<f64> {
        self.rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|&(node, c)| (0..3).map(|i| c[i] * x[3 * node + i]).sum::<f64>())
                    .sum()
            })
            .collect()
    }

    fn solve(&self, values: Vec<f64>) -> Vec<f64> {
        cholesky_solve(&self.factor, values)
    }

    fn subtract(&self, weights: &[f64], x: &mut [f64]) {
        for (row, weight) in self.rows.iter().zip(weights) {
            for &(node, c) in row {
                for i in 0..3 {
                    x[3 * node + i] -= weight * c[i];
                }
            }
        }
    }

    pub fn project_in_place(&self, x: &mut [f64]) {
        if !self.is_empty() {
            let weights = self.solve(self.apply(x));
            self.subtract(&weights, x);
        }
    }

    /// Moves `x`, on the free directions of the node projectors, to the nearest point that
    /// holds all ties with their offsets.
    pub fn enforce(&self, x: &mut [f64]) {
        if !self.is_empty() {
            let mut values = self.apply(x);
            for (value, offset) in values.iter_mut().zip(&self.offsets) {
                *value += offset;
            }
            let weights = self.solve(values);
            self.subtract(&weights, x);
        }
    }

    /// Multiplier `λ` of each row in a reaction `r` that holds `r = -Σ λ ĉ` on the ties.
    pub fn multipliers(&self, reaction: &[f64]) -> Vec<f64> {
        cholesky_solve(&self.regularized, self.apply(reaction))
            .into_iter()
            .map(|value| -value)
            .collect()
    }

    /// Removes the tie forces `-Σ λ ĉ` from a reaction.
    pub fn remove(&self, multipliers: &[f64], reaction: &mut [f64]) {
        let weights: Vec<f64> = multipliers.iter().map(|value| -value).collect();
        self.subtract(&weights, reaction);
    }
}

/// In-place dense Cholesky factor of a symmetric `count × count` matrix with `shift` added to
/// the diagonal. Without a shift, a row that depends on the rows before it gets an infinite pivot,
/// so [`cholesky_solve`] gives it a zero value.
fn cholesky(factor: &mut [f64], count: usize, shift: f64) {
    for j in 0..count {
        factor[j * count + j] += shift;
        let diagonal = factor[j * count + j];
        let square = diagonal - (0..j).map(|m| factor[j * count + m].powi(2)).sum::<f64>();
        if shift == 0.0 && square <= 1e-10 * diagonal {
            factor[j * count + j] = f64::INFINITY;
            for m in 0..j {
                factor[j * count + m] = 0.0;
            }
            for i in j + 1..count {
                factor[i * count + j] = 0.0;
            }
            continue;
        }
        let pivot = square.sqrt();
        factor[j * count + j] = pivot;
        for i in j + 1..count {
            let value = factor[i * count + j]
                - (0..j)
                    .map(|m| factor[i * count + m] * factor[j * count + m])
                    .sum::<f64>();
            factor[i * count + j] = value / pivot;
        }
    }
}

fn cholesky_solve(factor: &[f64], mut values: Vec<f64>) -> Vec<f64> {
    let count = values.len();
    for i in 0..count {
        for m in 0..i {
            values[i] -= factor[i * count + m] * values[m];
        }
        values[i] /= factor[i * count + i];
    }
    for i in (0..count).rev() {
        for m in i + 1..count {
            values[i] -= factor[m * count + i] * values[m];
        }
        values[i] /= factor[i * count + i];
    }
    values
}

/// The preconditioner `M⁻¹` on the ties: `z = M⁻¹ r - W S⁻¹ Ĉ M⁻¹ r` with `W = M⁻¹ Ĉᵀ` and
/// `S = Ĉ W`, so `Ĉ z = 0` and the ties do not slow the iterations.
struct Tied<'a> {
    inner: &'a mut dyn Preconditioner,
    couplings: &'a Couplings,
    columns: Vec<Vec<f64>>,
    factor: Vec<f64>,
}

impl<'a> Tied<'a> {
    // `W` is dense: it is used up to 10⁷ values. For more ties, only the projection is applied
    // and the iterations are slower. A sparse `W` from the contact patches removes this limit.
    async fn new(
        couplings: &'a Couplings,
        inner: &'a mut dyn Preconditioner,
        n_dof: usize,
    ) -> Self {
        let count = couplings.rows.len();
        let mut columns = Vec::new();
        let mut factor = Vec::new();
        if count > 0 && count * n_dof <= 10_000_000 {
            for row in &couplings.rows {
                let mut column = vec![0.0; n_dof];
                for &(node, c) in row {
                    for i in 0..3 {
                        column[3 * node + i] += c[i];
                    }
                }
                let mut z = vec![0.0; n_dof];
                inner.apply_async(&column, &mut z).await;
                columns.push(z);
            }
            factor = vec![0.0; count * count];
            for (j, column) in columns.iter().enumerate() {
                for (i, value) in couplings.apply(column).into_iter().enumerate() {
                    factor[i * count + j] += 0.5 * value;
                    factor[j * count + i] += 0.5 * value;
                }
            }
            cholesky(&mut factor, count, 0.0);
            if factor.iter().any(|value| value.is_nan()) {
                columns.clear();
            }
        }
        Self {
            inner,
            couplings,
            columns,
            factor,
        }
    }
}

impl Tied<'_> {
    fn finish(&self, r: &[f64], z: &mut [f64]) {
        if !self.columns.is_empty() {
            let plain = z.to_vec();
            let weights = cholesky_solve(&self.factor, self.couplings.apply(z));
            for (column, weight) in self.columns.iter().zip(weights) {
                for (value, entry) in z.iter_mut().zip(column) {
                    *value -= weight * entry;
                }
            }
            if dot(r, z) <= 0.0 {
                z.copy_from_slice(&plain);
            }
        }
        self.couplings.project_in_place(z);
    }
}

impl Preconditioner for Tied<'_> {
    fn apply(&mut self, r: &[f64], z: &mut [f64]) {
        self.inner.apply(r, z);
        self.finish(r, z);
    }

    fn apply_async<'b>(
        &'b mut self,
        r: &'b [f64],
        z: &'b mut [f64],
    ) -> Pin<Box<dyn Future<Output = ()> + 'b>> {
        Box::pin(async move {
            self.inner.apply_async(r, z).await;
            self.finish(r, z);
        })
    }
}

pub(crate) fn dot(x: &[f64], y: &[f64]) -> f64 {
    timed(TimingKernel::VectorOps, || {
        map_reduce(
            x.len().min(y.len()),
            VECTOR_CHUNK,
            |range| range.map(|i| x[i] * y[i]).sum(),
            |a, b| a + b,
        )
        .unwrap_or(0.0)
    })
}

pub trait Preconditioner {
    fn apply(&mut self, r: &[f64], z: &mut [f64]);

    /// [`Self::apply`] for a preconditioner that waits for the GPU.
    fn apply_async<'a>(
        &'a mut self,
        r: &'a [f64],
        z: &'a mut [f64],
    ) -> Pin<Box<dyn Future<Output = ()> + 'a>> {
        self.apply(r, z);
        Box::pin(std::future::ready(()))
    }
}

impl<T: Preconditioner + ?Sized> Preconditioner for Box<T> {
    fn apply(&mut self, r: &[f64], z: &mut [f64]) {
        self.as_mut().apply(r, z);
    }

    fn apply_async<'a>(
        &'a mut self,
        r: &'a [f64],
        z: &'a mut [f64],
    ) -> Pin<Box<dyn Future<Output = ()> + 'a>> {
        self.as_mut().apply_async(r, z)
    }
}

/// The Jacobi blocks in the layout of the GPU `jacobi` kernel: (block start, block size, row in
/// the block, inverse offset) for each node, then the nodes of the blocks, and the f32 inverses.
#[cfg(feature = "gpu")]
pub(crate) fn gpu_blocks(
    block_offsets: &[usize],
    block_nodes: &[u32],
    inverse_offsets: &[usize],
    inverse_values: &[f64],
) -> (Vec<u32>, Vec<f32>) {
    let mut index = vec![0; 4 * block_nodes.len()];
    for block in 0..block_offsets.len() - 1 {
        let start = block_offsets[block];
        let nodes = &block_nodes[start..block_offsets[block + 1]];
        for (row, &node) in nodes.iter().enumerate() {
            index[4 * node as usize..4 * node as usize + 4].copy_from_slice(&[
                start as u32,
                nodes.len() as u32,
                row as u32,
                inverse_offsets[block] as u32,
            ]);
        }
    }
    index.extend(block_nodes);
    let inverses = inverse_values.iter().map(|&value| value as f32).collect();
    (index, inverses)
}

pub struct BlockJacobi {
    projectors: Vec<[[f64; 3]; 3]>,
    inverses: Vec<[[f64; 3]; 3]>,
}

impl BlockJacobi {
    pub fn new(matrix: &BsrMatrix, projectors: &[[[f64; 3]; 3]]) -> Result<Self, String> {
        if projectors.len() != matrix.n_nodes() {
            return Err("Invalid solver input dimensions.".to_string());
        }
        let identity = IDENTITY_BLOCK;
        let inverses = map_reduce(
            matrix.n_nodes(),
            VECTOR_CHUNK,
            |range| {
                let mut inverses = Vec::with_capacity(range.len());
                for node in range {
                    let p = &projectors[node];
                    let k = matrix
                        .block(node, node)
                        .ok_or_else(|| "The stiffness matrix has no diagonal block.".to_string())?;
                    if *p == identity {
                        let inverse = inv3(*k);
                        if !inverse.iter().flatten().all(|value| value.is_finite()) {
                            return Err(MOVEMENT_ERROR.to_string());
                        }
                        inverses.push(inverse);
                        continue;
                    }
                    let mut m = [[0.0; 3]; 3];
                    for row in 0..3 {
                        for column in 0..3 {
                            for i in 0..3 {
                                for j in 0..3 {
                                    m[row][column] += p[row][i] * k[i][j] * p[column][j];
                                }
                            }
                            m[row][column] += identity[row][column] - p[row][column];
                        }
                    }
                    let inverse = inv3(m);
                    if !inverse.iter().flatten().all(|value| value.is_finite()) {
                        return Err(MOVEMENT_ERROR.to_string());
                    }
                    inverses.push(inverse);
                }
                Ok(inverses)
            },
            |a, b| match (a, b) {
                (Ok(mut a), Ok(mut b)) => {
                    a.append(&mut b);
                    Ok(a)
                }
                (Err(error), _) | (Ok(_), Err(error)) => Err(error),
            },
        )
        .unwrap_or_else(|| Ok(Vec::new()))?;
        Ok(Self {
            projectors: projectors.to_vec(),
            inverses,
        })
    }
}

impl BlockJacobi {
    #[cfg(feature = "gpu")]
    pub(crate) fn gpu_blocks(&self) -> (Vec<u32>, Vec<f32>) {
        let n = self.inverses.len();
        gpu_blocks(
            &(0..=n).collect::<Vec<_>>(),
            &(0..n as u32).collect::<Vec<_>>(),
            &(0..=n).map(|block| 9 * block).collect::<Vec<_>>(),
            self.inverses.as_flattened().as_flattened(),
        )
    }
}

impl Preconditioner for BlockJacobi {
    fn apply(&mut self, r: &[f64], z: &mut [f64]) {
        for_chunks_mut(z, DOF_CHUNK, |range, z| {
            for node in range.start / 3..range.end / 3 {
                let mut local = [0.0; 3];
                for row in 0..3 {
                    for column in 0..3 {
                        local[row] += self.inverses[node][row][column] * r[3 * node + column];
                    }
                }
                let local_z = 3 * (node - range.start / 3);
                if self.projectors[node] == IDENTITY_BLOCK {
                    z[local_z..local_z + 3].copy_from_slice(&local);
                    continue;
                }
                z[local_z..local_z + 3].fill(0.0);
                for row in 0..3 {
                    for column in 0..3 {
                        z[local_z + row] += self.projectors[node][row][column] * local[column];
                    }
                }
            }
        });
    }
}

pub struct ColumnJacobi {
    projectors: Vec<[[f64; 3]; 3]>,
    block_offsets: Vec<usize>,
    block_nodes: Vec<u32>,
    inverse_offsets: Vec<usize>,
    inverse_values: Vec<f64>,
}

fn invert_dense(mut a: Vec<f64>, n: usize) -> Result<Vec<f64>, String> {
    let mut inverse = vec![0.0; n * n];
    for (i, row) in inverse.chunks_mut(n).enumerate() {
        row[i] = 1.0;
    }
    for column in 0..n {
        let pivot = (column..n)
            .max_by(|&row, &other| {
                a[n * row + column]
                    .abs()
                    .total_cmp(&a[n * other + column].abs())
            })
            .expect("the pivot range is not empty");
        if a[n * pivot + column] == 0.0 {
            return Err(MOVEMENT_ERROR.to_string());
        }
        if pivot != column {
            for j in 0..n {
                a.swap(n * column + j, n * pivot + j);
                inverse.swap(n * column + j, n * pivot + j);
            }
        }
        let diagonal = a[n * column + column];
        for row in column + 1..n {
            a[n * row + column] /= diagonal;
            let factor = a[n * row + column];
            for j in column + 1..n {
                a[n * row + j] -= factor * a[n * column + j];
            }
            for j in 0..n {
                inverse[n * row + j] -= factor * inverse[n * column + j];
            }
        }
    }
    for row in (0..n).rev() {
        for column in 0..n {
            let mut value = inverse[n * row + column];
            for k in row + 1..n {
                value -= a[n * row + k] * inverse[n * k + column];
            }
            inverse[n * row + column] = value / a[n * row + row];
        }
    }
    if !inverse.iter().all(|value| value.is_finite()) {
        return Err(MOVEMENT_ERROR.to_string());
    }
    Ok(inverse)
}

/// The nodes of each block of [`ColumnJacobi`]: the block offsets and the nodes.
pub(crate) fn column_blocks(
    n_nodes: usize,
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    quadratic: bool,
) -> (Vec<usize>, Vec<u32>) {
    let mut unique = BTreeSet::new();
    for prism in prisms {
        for i in 0..3 {
            let mut corner = vec![prism[i], prism[i + 3]];
            if quadratic {
                corner.push(prism[i + 12]);
            }
            corner.sort_unstable();
            unique.insert(corner);
            if quadratic {
                let mut middle = vec![prism[i + 6], prism[i + 9]];
                middle.sort_unstable();
                unique.insert(middle);
            }
        }
    }
    for pyramid in pyramids {
        for [a, b, middle] in [[1, 2, 6], [3, 0, 8]] {
            let mut column = vec![pyramid[a], pyramid[b]];
            if quadratic {
                column.push(pyramid[middle]);
            }
            column.sort_unstable();
            unique.insert(column);
        }
        if quadratic {
            let mut middle = vec![pyramid[5], pyramid[7]];
            middle.sort_unstable();
            unique.insert(middle);
        }
    }
    // Merged inner wall nodes join columns into one block. On other meshes the columns can
    // chain through the mesh, so a union stops at MAX_BLOCK_NODES.
    let mut roots: Vec<u32> = (0..n_nodes as u32).collect();
    let mut sizes = vec![1; n_nodes];
    let root = |roots: &[u32], mut node: u32| {
        while roots[node as usize] != node {
            node = roots[node as usize];
        }
        node
    };
    let mut grouped = vec![false; n_nodes];
    for column in &unique {
        for &node in column {
            grouped[node as usize] = true;
            let (a, b) = (root(&roots, column[0]), root(&roots, node));
            let (low, high) = (a.min(b) as usize, a.max(b) as usize);
            if low != high && sizes[low] + sizes[high] <= MAX_BLOCK_NODES {
                roots[high] = low as u32;
                sizes[low] += sizes[high];
            }
        }
    }
    let mut groups: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for node in (0..n_nodes as u32).filter(|&node| grouped[node as usize]) {
        groups.entry(root(&roots, node)).or_default().push(node);
    }
    let blocks: Vec<Vec<u32>> = groups.into_values().collect();
    let mut block_offsets = vec![0];
    let mut block_nodes = Vec::new();
    for block in blocks {
        block_nodes.extend(block);
        block_offsets.push(block_nodes.len());
    }
    for node in (0..n_nodes as u32).filter(|node| !grouped[*node as usize]) {
        block_nodes.push(node);
        block_offsets.push(block_nodes.len());
    }
    (block_offsets, block_nodes)
}

const MAX_BLOCK_NODES: usize = 16;

impl ColumnJacobi {
    pub fn new(
        matrix: &BsrMatrix,
        projectors: &[[[f64; 3]; 3]],
        prisms: &[[u32; 15]],
        pyramids: &[[u32; 13]],
        quadratic: bool,
    ) -> Result<Self, String> {
        if projectors.len() != matrix.n_nodes() {
            return Err("Invalid solver input dimensions.".to_string());
        }
        let (block_offsets, block_nodes) =
            column_blocks(matrix.n_nodes(), prisms, pyramids, quadratic);
        let mut inverse_offsets = vec![0];
        for block in block_offsets.windows(2) {
            inverse_offsets.push(
                inverse_offsets.last().expect("the offsets start with 0")
                    + (3 * (block[1] - block[0])).pow(2),
            );
        }
        let inverse_values = map_reduce(
            block_offsets.len() - 1,
            256,
            |range| {
                let mut values =
                    Vec::with_capacity(inverse_offsets[range.end] - inverse_offsets[range.start]);
                for block_index in range {
                    let block =
                        &block_nodes[block_offsets[block_index]..block_offsets[block_index + 1]];
                    let n = 3 * block.len();
                    let mut dense = vec![0.0; n * n];
                    for (local_row, &row_node) in block.iter().enumerate() {
                        let row_node = row_node as usize;
                        let p = &projectors[row_node];
                        for (local_column, &column_node) in block.iter().enumerate() {
                            let column_node = column_node as usize;
                            let q = &projectors[column_node];
                            let zero = [[0.0; 3]; 3];
                            let k = matrix.block(row_node, column_node).unwrap_or(&zero);
                            for i in 0..3 {
                                for j in 0..3 {
                                    let mut value = 0.0;
                                    for a in 0..3 {
                                        for b in 0..3 {
                                            value += p[i][a] * k[a][b] * q[b][j];
                                        }
                                    }
                                    if local_row == local_column {
                                        value += f64::from(i == j) - p[i][j];
                                    }
                                    dense[n * (3 * local_row + i) + 3 * local_column + j] = value;
                                }
                            }
                        }
                    }
                    values.extend(invert_dense(dense, n)?);
                }
                Ok::<Vec<f64>, String>(values)
            },
            |a, b| match (a, b) {
                (Ok(mut a), Ok(mut b)) => {
                    a.append(&mut b);
                    Ok(a)
                }
                (Err(error), _) | (Ok(_), Err(error)) => Err(error),
            },
        )
        .unwrap_or_else(|| Ok(Vec::new()))?;
        Ok(Self {
            projectors: projectors.to_vec(),
            block_offsets,
            block_nodes,
            inverse_offsets,
            inverse_values,
        })
    }
}

impl ColumnJacobi {
    #[cfg(feature = "gpu")]
    pub(crate) fn gpu_blocks(&self) -> (Vec<u32>, Vec<f32>) {
        gpu_blocks(
            &self.block_offsets,
            &self.block_nodes,
            &self.inverse_offsets,
            &self.inverse_values,
        )
    }
}

impl Preconditioner for ColumnJacobi {
    fn apply(&mut self, r: &[f64], z: &mut [f64]) {
        let output = ColoredPtr::from_slice(z);
        timed(TimingKernel::VectorOps, || {
            crate::util::par::for_chunks(self.block_offsets.len() - 1, 256, |range| {
                for block_index in range {
                    let block = &self.block_nodes
                        [self.block_offsets[block_index]..self.block_offsets[block_index + 1]];
                    let inverse = &self.inverse_values
                        [self.inverse_offsets[block_index]..self.inverse_offsets[block_index + 1]];
                    let n = 3 * block.len();
                    for (local_row, &node) in block.iter().enumerate() {
                        let mut local = [0.0; 3];
                        for i in 0..3 {
                            for local_column in 0..block.len() {
                                for j in 0..3 {
                                    local[i] += inverse
                                        [n * (3 * local_row + i) + 3 * local_column + j]
                                        * r[3 * block[local_column] as usize + j];
                                }
                            }
                        }
                        let node = node as usize;
                        for i in 0..3 {
                            let mut value = local[i];
                            if self.projectors[node] != IDENTITY_BLOCK {
                                value =
                                    (0..3).map(|j| self.projectors[node][i][j] * local[j]).sum();
                            }
                            // SAFETY: `add` checks the bounds. `z` stays borrowed for the
                            // scatter. Groups are disjoint, and each worker writes only the
                            // nodes of its group.
                            unsafe {
                                *output.add(3 * node + i) = value;
                            }
                        }
                    }
                }
            });
        });
    }
}

/// Projected flexible CG, from docs/design/0003-fem-linear.md sections 9 and 17.2.
pub fn solve(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
    preconditioner: &mut dyn Preconditioner,
    progress: &mut dyn FnMut(usize, f64, f64),
) -> Result<Vec<f64>, String> {
    solve_from(matrix, f, projectors, &[], preconditioner, progress)
}

pub fn solve_from(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
    initial: &[f64],
    preconditioner: &mut dyn Preconditioner,
    progress: &mut dyn FnMut(usize, f64, f64),
) -> Result<Vec<f64>, String> {
    solve_from_with_tolerance(
        matrix,
        f,
        projectors,
        &Couplings::default(),
        initial,
        1e-4,
        preconditioner,
        progress,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn solve_from_with_tolerance(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
    couplings: &Couplings,
    initial: &[f64],
    tolerance: f64,
    preconditioner: &mut dyn Preconditioner,
    progress: &mut dyn FnMut(usize, f64, f64),
) -> Result<Vec<f64>, String> {
    crate::util::par::block_on(solve_from_with_tolerance_async(
        matrix,
        f,
        projectors,
        couplings,
        initial,
        tolerance,
        None,
        preconditioner,
        progress,
    ))
}

/// [`solve_from_with_tolerance`] with a preconditioner that waits for the GPU and with the
/// iteration limit `max_iterations` (None: `max(2 DOF, 1000)`).
#[allow(clippy::too_many_arguments)]
pub async fn solve_from_with_tolerance_async(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
    couplings: &Couplings,
    initial: &[f64],
    tolerance: f64,
    max_iterations: Option<usize>,
    preconditioner: &mut dyn Preconditioner,
    progress: &mut dyn FnMut(usize, f64, f64),
) -> Result<Vec<f64>, String> {
    let n_dof = 3 * matrix.n_nodes();
    if f.len() != n_dof
        || projectors.len() != matrix.n_nodes()
        || (!initial.is_empty() && initial.len() != n_dof)
    {
        return Err("Invalid solver input dimensions.".to_string());
    }

    let mut b = project(f, projectors);
    couplings.project_in_place(&mut b);
    let b_norm = dot(&b, &b).sqrt();
    let mut u = if initial.is_empty() {
        vec![0.0; n_dof]
    } else {
        project(initial, projectors)
    };
    if b_norm == 0.0 {
        return Ok(u);
    }

    let mut initial_residual = 1.0;
    let mut residual = b;
    if !initial.is_empty() {
        let matrix_u = matrix.mat_vec(&u);
        for_chunks_mut(&mut residual, VECTOR_CHUNK, |range, residual| {
            for (value, &matrix_u) in residual.iter_mut().zip(&matrix_u[range]) {
                *value -= matrix_u;
            }
        });
        project_in_place(&mut residual, projectors);
        couplings.project_in_place(&mut residual);
        let relative_residual = dot(&residual, &residual).sqrt() / b_norm;
        initial_residual = relative_residual;
        if relative_residual < tolerance {
            progress(
                0,
                relative_residual,
                log_progress(initial_residual, relative_residual, tolerance),
            );
            return Ok(u);
        }
    }
    let mut preconditioner = Tied::new(couplings, preconditioner, n_dof).await;
    let mut old_residual = vec![0.0; n_dof];
    let mut z = vec![0.0; n_dof];
    preconditioner.apply_async(&residual, &mut z).await;
    let mut direction = z.clone();
    let mut matrix_direction = vec![0.0; n_dof];
    let mut rz = dot(&residual, &z);
    let max_iterations = max_iterations.unwrap_or((2 * n_dof).max(1000));

    for iteration in 1..=max_iterations {
        crate::util::par::count("pcg iterations", 1);
        crate::util::par::phase("pcg mat-vec", || {
            timed(TimingKernel::OuterPcgMatVec, || {
                matrix.mat_vec_into(&direction, &mut matrix_direction);
            })
        });
        let curvature = dot(&direction, &matrix_direction);
        if curvature <= 0.0 {
            return Err(MOVEMENT_ERROR.to_string());
        }
        if !curvature.is_finite() || rz <= 0.0 || !rz.is_finite() {
            return Err(CONVERGENCE_ERROR.to_string());
        }

        let alpha = rz / curvature;
        old_residual.copy_from_slice(&residual);
        for_chunks_mut2(&mut u, &mut residual, VECTOR_CHUNK, |range, u, residual| {
            for i in 0..u.len() {
                let index = range.start + i;
                u[i] += alpha * direction[index];
                residual[i] -= alpha * matrix_direction[index];
            }
        });
        project_in_place(&mut residual, projectors);
        couplings.project_in_place(&mut residual);
        let relative_residual = dot(&residual, &residual).sqrt() / b_norm;
        let p = log_progress(initial_residual, relative_residual, tolerance);
        if relative_residual < tolerance {
            progress(iteration, relative_residual, p);
            return Ok(project(&u, projectors));
        }
        if iteration % 10 == 0 {
            progress(iteration, relative_residual, p.min(1.0 - 1e-12));
        }
        if !relative_residual.is_finite() {
            return Err(CONVERGENCE_ERROR.to_string());
        }

        crate::util::par::phase_async(
            "pcg preconditioner",
            preconditioner.apply_async(&residual, &mut z),
        )
        .await;
        let (next_rz, numerator) = timed(TimingKernel::VectorOps, || {
            map_reduce(
                n_dof,
                VECTOR_CHUNK,
                |range| {
                    let mut rz = 0.0;
                    let mut numerator = 0.0;
                    for i in range {
                        rz += residual[i] * z[i];
                        numerator += z[i] * (residual[i] - old_residual[i]);
                    }
                    (rz, numerator)
                },
                |(a_rz, a_numerator), (b_rz, b_numerator)| (a_rz + b_rz, a_numerator + b_numerator),
            )
            .unwrap_or((0.0, 0.0))
        });
        let beta = numerator / rz;
        for_chunks_mut(&mut direction, VECTOR_CHUNK, |range, direction| {
            for (i, direction) in direction.iter_mut().enumerate() {
                *direction = z[range.start + i] + beta * *direction;
            }
        });
        rz = next_rz;
    }
    Err(CONVERGENCE_ERROR.to_string())
}

fn dense_solve(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
) -> Result<Vec<f64>, String> {
    let n = 3 * matrix.n_nodes();
    let mut a = vec![0.0; n * n];
    for row in 0..matrix.n_nodes() {
        for block in matrix.row_offsets[row]..matrix.row_offsets[row + 1] {
            let column = matrix.columns[block];
            let stiffness = matrix.values[block];
            for i in 0..3 {
                for j in 0..3 {
                    let mut value = 0.0;
                    for k in 0..3 {
                        for l in 0..3 {
                            value +=
                                projectors[row][i][k] * stiffness[k][l] * projectors[column][l][j];
                        }
                    }
                    a[n * (3 * row + i) + 3 * column + j] = value;
                }
            }
        }
        for i in 0..3 {
            for j in 0..3 {
                a[n * (3 * row + i) + 3 * row + j] +=
                    usize::from(i == j) as f64 - projectors[row][i][j];
            }
        }
    }
    let mut b = project(f, projectors);
    for column in 0..n {
        let pivot = (column..n)
            .max_by(|&row, &other| {
                a[n * row + column]
                    .abs()
                    .total_cmp(&a[n * other + column].abs())
            })
            .expect("the pivot range is not empty");
        if a[n * pivot + column].abs() <= f64::EPSILON {
            return Err(MOVEMENT_ERROR.to_string());
        }
        if pivot != column {
            for j in 0..n {
                a.swap(n * column + j, n * pivot + j);
            }
            b.swap(column, pivot);
        }
        for row in column + 1..n {
            let factor = a[n * row + column] / a[n * column + column];
            a[n * row + column] = 0.0;
            for j in column + 1..n {
                a[n * row + j] -= factor * a[n * column + j];
            }
            b[row] -= factor * b[column];
        }
    }
    let mut u = vec![0.0; n];
    for row in (0..n).rev() {
        let mut value = b[row];
        for column in row + 1..n {
            value -= a[n * row + column] * u[column];
        }
        u[row] = value / a[n * row + row];
    }
    Ok(project(&u, projectors))
}

/// GMRES, or dense LU for small nonsymmetric follower-pressure systems.
pub fn solve_nonsymmetric_with_tolerance(
    matrix: &BsrMatrix,
    f: &[f64],
    projectors: &[[[f64; 3]; 3]],
    couplings: &Couplings,
    tolerance: f64,
    preconditioner: &mut dyn Preconditioner,
    progress: &mut dyn FnMut(usize, f64, f64),
) -> Result<Vec<f64>, String> {
    const RESTART: usize = 30;
    let n_dof = 3 * matrix.n_nodes();
    if f.len() != n_dof || projectors.len() != matrix.n_nodes() {
        return Err("Invalid solver input dimensions.".to_string());
    }
    if n_dof <= 2500 && couplings.is_empty() {
        return dense_solve(matrix, f, projectors);
    }
    let mut preconditioner =
        crate::util::par::block_on(Tied::new(couplings, preconditioner, n_dof));
    let mut rhs = project(f, projectors);
    couplings.project_in_place(&mut rhs);
    let b_norm = dot(&rhs, &rhs).sqrt();
    let mut u = vec![0.0; n_dof];
    if b_norm == 0.0 {
        return Ok(u);
    }
    let mut basis = vec![0.0; (RESTART + 1) * n_dof];
    let mut directions = vec![0.0; RESTART * n_dof];
    let mut hessenberg = vec![0.0; RESTART * (RESTART + 1)];
    let mut cosines = [0.0; RESTART];
    let mut sines = [0.0; RESTART];
    let mut transformed = [0.0; RESTART + 1];
    let mut coefficients = [0.0; RESTART];
    let mut work = vec![0.0; n_dof];
    let mut preconditioned = vec![0.0; n_dof];
    let max_iterations = (2 * n_dof).max(10_000);
    let mut total_iterations = 0;
    let mut initial_residual = None;
    let mut restart_residual = f64::INFINITY;
    while total_iterations < max_iterations {
        let matrix_u = matrix.mat_vec(&u);
        for_chunks_mut(&mut work, VECTOR_CHUNK, |range, work| {
            for (i, work) in work.iter_mut().enumerate() {
                let index = range.start + i;
                *work = rhs[index] - matrix_u[index];
            }
        });
        project_in_place(&mut work, projectors);
        couplings.project_in_place(&mut work);
        let beta = dot(&work, &work).sqrt();
        let relative_residual = beta / b_norm;
        let initial_residual = *initial_residual.get_or_insert(relative_residual);
        if relative_residual < tolerance {
            progress(
                total_iterations,
                relative_residual,
                log_progress(initial_residual, relative_residual, tolerance),
            );
            return Ok(u);
        }
        // The rate of the last restart does not reach the tolerance in the remaining iterations.
        let cycles = ((max_iterations - total_iterations) / RESTART) as f64;
        if (relative_residual / restart_residual).powf(cycles) > tolerance / relative_residual {
            return Err(CONVERGENCE_ERROR.to_string());
        }
        restart_residual = relative_residual;
        basis[..n_dof].copy_from_slice(&work);
        for_chunks_mut(&mut basis[..n_dof], VECTOR_CHUNK, |_, basis| {
            for value in basis {
                *value /= beta;
            }
        });
        transformed.fill(0.0);
        transformed[0] = beta;
        for column in 0..RESTART {
            if total_iterations == max_iterations {
                break;
            }
            total_iterations += 1;
            crate::util::par::count("pcg iterations", 1);
            let vector = &basis[column * n_dof..(column + 1) * n_dof];
            preconditioner.apply(vector, &mut preconditioned);
            directions[column * n_dof..(column + 1) * n_dof].copy_from_slice(&preconditioned);
            matrix.mat_vec_into(&preconditioned, &mut work);
            project_in_place(&mut work, projectors);
            couplings.project_in_place(&mut work);
            for row in 0..=column {
                let h = dot(&work, &basis[row * n_dof..(row + 1) * n_dof]);
                hessenberg[row * RESTART + column] = h;
                for_chunks_mut(&mut work, VECTOR_CHUNK, |range, work| {
                    for (i, work) in work.iter_mut().enumerate() {
                        *work -= h * basis[row * n_dof + range.start + i];
                    }
                });
            }
            let next = dot(&work, &work).sqrt();
            hessenberg[(column + 1) * RESTART + column] = next;
            if next > 0.0 {
                let next_basis = &mut basis[(column + 1) * n_dof..(column + 2) * n_dof];
                for_chunks_mut(next_basis, VECTOR_CHUNK, |range, next_basis| {
                    for (value, &work) in next_basis.iter_mut().zip(&work[range]) {
                        *value = work / next;
                    }
                });
            }
            for row in 0..column {
                let a = hessenberg[row * RESTART + column];
                let b = hessenberg[(row + 1) * RESTART + column];
                hessenberg[row * RESTART + column] = cosines[row] * a + sines[row] * b;
                hessenberg[(row + 1) * RESTART + column] = -sines[row] * a + cosines[row] * b;
            }
            let diagonal = hessenberg[column * RESTART + column];
            let norm = (diagonal * diagonal + next * next).sqrt();
            if norm == 0.0 || !norm.is_finite() {
                return Err(CONVERGENCE_ERROR.to_string());
            }
            cosines[column] = diagonal / norm;
            sines[column] = next / norm;
            hessenberg[column * RESTART + column] = norm;
            hessenberg[(column + 1) * RESTART + column] = 0.0;
            transformed[column + 1] = -sines[column] * transformed[column];
            transformed[column] *= cosines[column];
            let relative_residual = transformed[column + 1].abs() / b_norm;
            let p = log_progress(initial_residual, relative_residual, tolerance);
            if total_iterations % 10 == 0 {
                progress(total_iterations, relative_residual, p.min(1.0 - 1e-12));
            }
            if !relative_residual.is_finite() {
                return Err(CONVERGENCE_ERROR.to_string());
            }
            if relative_residual < tolerance || column + 1 == RESTART {
                for row in (0..=column).rev() {
                    let mut value = transformed[row];
                    for upper in row + 1..=column {
                        value -= hessenberg[row * RESTART + upper] * coefficients[upper];
                    }
                    coefficients[row] = value / hessenberg[row * RESTART + row];
                }
                for_chunks_mut(&mut u, VECTOR_CHUNK, |range, u| {
                    for row in 0..=column {
                        for i in 0..u.len() {
                            u[i] += coefficients[row] * directions[row * n_dof + range.start + i];
                        }
                    }
                });
                if relative_residual < tolerance {
                    progress(total_iterations, relative_residual, p);
                    return Ok(project(&u, projectors));
                }
                break;
            }
        }
    }
    Err(CONVERGENCE_ERROR.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn test_matrix() -> BsrMatrix {
        BsrMatrix {
            n: 2,
            row_offsets: vec![0, 2, 4],
            columns: vec![0, 1, 0, 1],
            values: vec![
                [[4.0, 1.0, 0.2], [1.0, 3.0, -0.3], [0.2, -0.3, 2.5]],
                [[-0.5, 0.1, 0.0], [0.2, -0.4, 0.0], [0.0, 0.1, -0.2]],
                [[-0.5, 0.2, 0.0], [0.1, -0.4, 0.1], [0.0, 0.0, -0.2]],
                [[3.5, 0.3, 0.1], [0.3, 3.2, -0.6], [0.1, -0.6, 2.8]],
            ],
        }
    }

    fn make_diagonally_dominant(matrix: &mut BsrMatrix) {
        for row in 0..matrix.n_nodes() {
            for block in matrix.row_offsets[row]..matrix.row_offsets[row + 1] {
                let column = matrix.columns[block];
                matrix.values[block] = std::array::from_fn(|i| {
                    std::array::from_fn(|j| {
                        if row == column && i == j {
                            (3 * matrix.n_nodes()) as f64
                        } else {
                            0.01
                        }
                    })
                });
            }
        }
    }

    fn one_prism_matrix() -> (BsrMatrix, [u32; 15]) {
        let prism = std::array::from_fn(|node| node as u32);
        let mut matrix = BsrMatrix::mixed_pattern(16, &[prism], &[[15]], &[] as &[[u32; 13]]);
        make_diagonally_dominant(&mut matrix);
        (matrix, prism)
    }

    fn dense_cholesky(a: [[f64; 6]; 6], b: [f64; 6]) -> [f64; 6] {
        let mut l = [[0.0; 6]; 6];
        for i in 0..6 {
            for j in 0..=i {
                let mut value = a[i][j];
                for k in 0..j {
                    value -= l[i][k] * l[j][k];
                }
                l[i][j] = if i == j {
                    value.sqrt()
                } else {
                    value / l[j][j]
                };
            }
        }

        let mut y = [0.0; 6];
        for i in 0..6 {
            let mut value = b[i];
            for j in 0..i {
                value -= l[i][j] * y[j];
            }
            y[i] = value / l[i][i];
        }
        let mut x = [0.0; 6];
        for i in (0..6).rev() {
            let mut value = y[i];
            for j in i + 1..6 {
                value -= l[j][i] * x[j];
            }
            x[i] = value / l[i][i];
        }
        x
    }

    #[test]
    fn dense_inverse_uses_pivoting() {
        let n = 3;
        let a = vec![0.0, 2.0, 1.0, 1.0, -2.0, -3.0, 2.0, 3.0, 1.0];
        let inverse = invert_dense(a.clone(), n).unwrap();
        for row in 0..n {
            for column in 0..n {
                let value: f64 = (0..n)
                    .map(|k| a[n * row + k] * inverse[n * k + column])
                    .sum();
                assert!((value - f64::from(row == column)).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn column_blocks_cover_one_penta15() {
        let (matrix, prisms) = one_prism_matrix();
        let preconditioner =
            ColumnJacobi::new(&matrix, &[IDENTITY; 16], &[prisms], &[], true).unwrap();
        let mut coverage = [0; 16];
        for &node in &preconditioner.block_nodes {
            coverage[node as usize] += 1;
        }
        assert_eq!(coverage, [1; 16]);
        let dimensions: Vec<_> = preconditioner
            .block_offsets
            .windows(2)
            .map(|offsets| 3 * (offsets[1] - offsets[0]))
            .collect();
        assert_eq!(dimensions, [9, 9, 9, 6, 6, 6, 3]);
        let inverse_dimensions: Vec<_> = preconditioner
            .inverse_offsets
            .windows(2)
            .map(|offsets| offsets[1] - offsets[0])
            .collect();
        assert_eq!(inverse_dimensions, [81, 81, 81, 36, 36, 36, 9]);
    }

    #[test]
    fn chained_prism_columns_give_bounded_blocks() {
        let n = 20;
        let prisms: Vec<[u32; 15]> = (0..n)
            .map(|k| [0, 1, 2, 9, 10, 11, 3, 4, 5, 12, 13, 14, 6, 7, 8].map(|i| 9 * k + i))
            .collect();
        let mut matrix = BsrMatrix::mixed_pattern(
            9 * n as usize + 6,
            &prisms,
            &[[0u32; 0]; 0],
            &[] as &[[u32; 13]],
        );
        make_diagonally_dominant(&mut matrix);
        let preconditioner = ColumnJacobi::new(
            &matrix,
            &vec![IDENTITY; matrix.n_nodes()],
            &prisms,
            &[],
            true,
        )
        .unwrap();
        let mut coverage = vec![0; matrix.n_nodes()];
        for &node in &preconditioner.block_nodes {
            coverage[node as usize] += 1;
        }
        assert!(coverage.iter().all(|&count| count == 1));
        let sizes: Vec<_> = preconditioner
            .block_offsets
            .windows(2)
            .map(|offsets| offsets[1] - offsets[0])
            .collect();
        assert_eq!(sizes.iter().max(), Some(&MAX_BLOCK_NODES));
    }

    #[test]
    fn column_block_apply_matches_a_dense_projected_solve() {
        for mode in 0..3 {
            let (matrix, prism) = one_prism_matrix();
            let mut projectors = [IDENTITY; 16];
            let mut rhs: Vec<f64> = (0..48)
                .map(|i| ((13 * i + 7) % 19) as f64 / 7.0 - 1.0)
                .collect();
            match mode {
                1 => {
                    projectors[0] = [[0.0; 3]; 3];
                    rhs[..3].fill(0.0);
                }
                2 => {
                    projectors[4] = IDENTITY;
                    projectors[4][1].fill(0.0);
                    rhs[13] = 0.0;
                }
                _ => {}
            }
            let mut preconditioner =
                ColumnJacobi::new(&matrix, &projectors, &[prism], &[], true).unwrap();
            let mut owner = [0; 16];
            for (block, nodes) in preconditioner.block_offsets.windows(2).enumerate() {
                for &node in &preconditioner.block_nodes[nodes[0]..nodes[1]] {
                    owner[node as usize] = block;
                }
            }
            let (mut block_matrix, _) = one_prism_matrix();
            for row in 0..16 {
                for entry in block_matrix.row_offsets[row]..block_matrix.row_offsets[row + 1] {
                    if owner[row] != owner[block_matrix.columns[entry]] {
                        block_matrix.values[entry] = [[0.0; 3]; 3];
                    }
                }
            }
            let expected = dense_solve(&block_matrix, &rhs, &projectors).unwrap();
            let mut actual = vec![0.0; 48];
            preconditioner.apply(&rhs, &mut actual);
            for (actual, expected) in actual.iter().zip(expected) {
                assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
            }
        }
    }

    #[cfg(feature = "threads")]
    #[test]
    fn column_jacobi_is_identical_with_one_two_four_and_eight_threads() {
        const PRISM_COUNT: usize = 6667;
        let prisms: Vec<[u32; 15]> = (0..PRISM_COUNT)
            .map(|index| {
                let mut prism = [0; 15];
                for (local, node) in prism[..6].iter_mut().enumerate() {
                    *node = (6 * index + local) as u32;
                }
                prism
            })
            .collect();
        let pairs: Vec<_> = prisms
            .iter()
            .flat_map(|prism| (0..3).map(|i| [prism[i], prism[i + 3]]))
            .collect();
        let mut matrix = BsrMatrix::pattern(6 * PRISM_COUNT, &pairs);
        make_diagonally_dominant(&mut matrix);
        let projectors = vec![IDENTITY; 6 * PRISM_COUNT];
        let input: Vec<_> = (0..3 * matrix.n_nodes())
            .map(|i| (i % 101) as f64 / 17.0 - 2.0)
            .collect();
        let run = |threads| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(|| {
                    let mut preconditioner =
                        ColumnJacobi::new(&matrix, &projectors, &prisms, &[], false).unwrap();
                    let mut output = vec![0.0; input.len()];
                    preconditioner.apply(&input, &mut output);
                    (preconditioner.inverse_values, output)
                })
        };
        let serial = run(1);
        for threads in [2, 4, 8] {
            assert_eq!(run(threads), serial);
        }
    }

    #[test]
    fn deterministic_dot_across_thread_counts() {
        let mut state = 7_u64;
        let x: Vec<_> = (0..1_000_000)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as f64 / u64::MAX as f64 - 0.5
            })
            .collect();
        let y: Vec<_> = x.iter().rev().copied().collect();
        #[cfg(feature = "threads")]
        {
            let one = rayon::ThreadPoolBuilder::new()
                .num_threads(1)
                .build()
                .unwrap();
            let eight = rayon::ThreadPoolBuilder::new()
                .num_threads(8)
                .build()
                .unwrap();
            assert_eq!(one.install(|| dot(&x, &y)), eight.install(|| dot(&x, &y)));
        }
        #[cfg(not(feature = "threads"))]
        {
            let expected = x
                .chunks(4096)
                .zip(y.chunks(4096))
                .map(|(x, y)| x.iter().zip(y).map(|(&a, &b)| a * b).sum())
                .reduce(|a: f64, b| a + b)
                .unwrap();
            assert_eq!(dot(&x, &y), expected);
        }
    }

    #[cfg(feature = "threads")]
    #[test]
    fn projection_and_block_jacobi_are_identical_across_thread_counts() {
        let n = 20_001;
        let matrix = BsrMatrix {
            n,
            row_offsets: (0..=n).collect(),
            columns: (0..n).collect(),
            values: (0..n)
                .map(|_| [[4.0, 0.2, 0.1], [0.2, 3.0, -0.1], [0.1, -0.1, 2.0]])
                .collect(),
        };
        let projectors = vec![[[0.5, 0.0, -0.5], [0.0, 1.0, 0.0], [-0.5, 0.0, 0.5]]; n];
        let input: Vec<_> = (0..3 * n).map(|i| (i % 101) as f64 / 17.0 - 2.0).collect();
        let run = |threads| {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            pool.install(|| {
                let mut jacobi = BlockJacobi::new(&matrix, &projectors).unwrap();
                let mut projected = input.clone();
                project_in_place(&mut projected, &projectors);
                let mut output = vec![0.0; input.len()];
                jacobi.apply(&projected, &mut output);
                (jacobi.inverses, projected, output)
            })
        };
        let one = run(1);
        assert_eq!(one, run(4));
        assert_eq!(one, run(8));
    }

    #[test]
    #[ignore]
    fn release_dot_benchmark() {
        use std::hint::black_box;
        use std::time::Instant;

        let x = vec![1.000_000_1; 8_000_000];
        let y = vec![0.999_999_9; 8_000_000];
        #[cfg(feature = "threads")]
        for threads in [1, 4] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            pool.install(|| black_box(dot(&x, &y)));
            let start = Instant::now();
            let mut sum = 0.0;
            for _ in 0..24 {
                sum += black_box(dot(black_box(&x), black_box(&y)));
            }
            println!("dot, {threads} threads: {:?}, sum={sum}", start.elapsed());
        }
        #[cfg(not(feature = "threads"))]
        {
            black_box(dot(&x, &y));
            let start = Instant::now();
            let mut sum = 0.0;
            for _ in 0..24 {
                sum += black_box(dot(black_box(&x), black_box(&y)));
            }
            println!("dot, serial: {:?}, sum={sum}", start.elapsed());
        }
    }

    #[test]
    fn matches_dense_cholesky_on_small_spd_matrix() {
        let dense = [
            [4.0, 1.0, 0.2, -0.5, 0.1, 0.0],
            [1.0, 3.0, -0.3, 0.2, -0.4, 0.0],
            [0.2, -0.3, 2.5, 0.0, 0.1, -0.2],
            [-0.5, 0.2, 0.0, 3.5, 0.3, 0.1],
            [0.1, -0.4, 0.1, 0.3, 3.2, -0.6],
            [0.0, 0.0, -0.2, 0.1, -0.6, 2.8],
        ];
        let f = [1.0, -2.0, 0.5, 3.0, 0.25, -1.5];
        let expected = dense_cholesky(dense, f);
        let matrix = test_matrix();
        let projectors = [IDENTITY; 2];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let mut progress = |_, _, _| {};
        let actual = solve(&matrix, &f, &projectors, &mut preconditioner, &mut progress).unwrap();
        for (actual, expected) in actual.iter().zip(expected) {
            assert!((actual - expected).abs() < 3e-4);
        }
    }

    #[test]
    fn nonsymmetric_solver_matches_dense_cholesky_on_spd_matrix() {
        let dense = [
            [4.0, 1.0, 0.2, -0.5, 0.1, 0.0],
            [1.0, 3.0, -0.3, 0.2, -0.4, 0.0],
            [0.2, -0.3, 2.5, 0.0, 0.1, -0.2],
            [-0.5, 0.2, 0.0, 3.5, 0.3, 0.1],
            [0.1, -0.4, 0.1, 0.3, 3.2, -0.6],
            [0.0, 0.0, -0.2, 0.1, -0.6, 2.8],
        ];
        let f = [1.0, -2.0, 0.5, 3.0, 0.25, -1.5];
        let expected = dense_cholesky(dense, f);
        let matrix = test_matrix();
        let projectors = [IDENTITY; 2];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let actual = solve_nonsymmetric_with_tolerance(
            &matrix,
            &f,
            &projectors,
            &Couplings::default(),
            1e-10,
            &mut preconditioner,
            &mut |_, _, _| {},
        )
        .unwrap();
        for (actual, expected) in actual.iter().zip(expected) {
            assert!(actual - expected < 1e-9, "{actual} != {expected}");
        }
    }

    #[test]
    fn nonsymmetric_solver_stops_when_a_restart_does_not_reduce_the_residual() {
        struct Unit;
        impl Preconditioner for Unit {
            fn apply(&mut self, r: &[f64], z: &mut [f64]) {
                z.copy_from_slice(r);
            }
        }
        let n = 900;
        let matrix = BsrMatrix {
            n,
            row_offsets: (0..=n).collect(),
            columns: (0..n).map(|row| (row + 1) % n).collect(),
            values: vec![IDENTITY; n],
        };
        let mut f = vec![0.0; 3 * n];
        f[0] = 1.0;
        let mut last = 0;
        let result = solve_nonsymmetric_with_tolerance(
            &matrix,
            &f,
            &vec![IDENTITY; n],
            &Couplings::default(),
            1e-8,
            &mut Unit,
            &mut |iterations, _, _| last = iterations,
        );
        assert!(result.is_err());
        assert!(last <= 60, "{last}");
    }

    #[test]
    fn projected_rhs_ignores_constrained_load() {
        let mut projectors = [IDENTITY; 2];
        projectors[0][0][0] = 0.0;
        let f = [1.0, -2.0, 0.5, 3.0, 0.25, -1.5];
        let mut blocked_f = f;
        blocked_f[0] = 1000.0;
        let mut progress = |_, _, _| {};
        let matrix = test_matrix();
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let u = solve(&matrix, &f, &projectors, &mut preconditioner, &mut progress).unwrap();
        let blocked_u = solve(
            &matrix,
            &blocked_f,
            &projectors,
            &mut preconditioner,
            &mut progress,
        )
        .unwrap();
        assert_eq!(u[0], 0.0);
        for (a, b) in u.iter().zip(blocked_u) {
            assert!((a - b).abs() < 2e-9);
        }
    }

    #[test]
    fn warm_start_uses_the_supplied_solution() {
        let matrix = test_matrix();
        let projectors = [IDENTITY; 2];
        let f = [1.0, -2.0, 0.5, 3.0, 0.25, -1.5];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let initial = solve(
            &matrix,
            &f,
            &projectors,
            &mut preconditioner,
            &mut |_, _, _| {},
        )
        .unwrap();
        let mut iterations = Vec::new();
        let u = solve_from(
            &matrix,
            &f,
            &projectors,
            &initial,
            &mut preconditioner,
            &mut |iteration, _, _| iterations.push(iteration),
        )
        .unwrap();
        assert_eq!(iterations, [0]);
        for (actual, expected) in u.iter().zip(initial) {
            assert!((actual - expected).abs() < 1e-12);
        }
    }

    #[test]
    fn custom_tolerance_accepts_warm_start() {
        let matrix = test_matrix();
        let projectors = [IDENTITY; 2];
        let f = [1.0, -2.0, 0.5, 3.0, 0.25, -1.5];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let mut initial = solve(
            &matrix,
            &f,
            &projectors,
            &mut preconditioner,
            &mut |_, _, _| {},
        )
        .unwrap();
        for value in &mut initial {
            *value += 0.001;
        }
        let matrix_initial = matrix.mat_vec(&initial);
        let residual: Vec<_> = f
            .iter()
            .zip(matrix_initial)
            .map(|(&f, matrix_initial)| f - matrix_initial)
            .collect();
        let relative_residual = dot(&residual, &residual).sqrt() / dot(&f, &f).sqrt();
        assert!(relative_residual > 1e-4 && relative_residual < 0.1);

        let mut iterations = Vec::new();
        let u = solve_from_with_tolerance(
            &matrix,
            &f,
            &projectors,
            &Couplings::default(),
            &initial,
            0.1,
            &mut preconditioner,
            &mut |iteration, _, _| iterations.push(iteration),
        )
        .unwrap();
        assert_eq!(iterations, [0]);
        assert_eq!(u, initial);
    }

    #[test]
    fn zero_projected_rhs_returns_zero_without_progress() {
        let mut progress = |_, _, _| panic!("zero right-hand side needs no iteration");
        let matrix = test_matrix();
        let projectors = [[[0.0; 3]; 3]; 2];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let u = solve(
            &matrix,
            &[100.0; 6],
            &projectors,
            &mut preconditioner,
            &mut progress,
        )
        .unwrap();
        assert_eq!(u, vec![0.0; 6]);
    }

    #[test]
    fn negative_curvature_reports_free_movement() {
        let mut matrix = test_matrix();
        matrix.values = vec![
            [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            [[0.0; 3]; 3],
            [[0.0; 3]; 3],
            IDENTITY,
        ];
        let f = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let projectors = [IDENTITY; 2];
        let mut preconditioner = BlockJacobi::new(&matrix, &projectors).unwrap();
        let mut progress = |_, _, _| {};
        assert_eq!(
            solve(&matrix, &f, &projectors, &mut preconditioner, &mut progress),
            Err(MOVEMENT_ERROR.to_string())
        );
    }
}
