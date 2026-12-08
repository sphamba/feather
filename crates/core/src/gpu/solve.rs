//! The f32 V-cycle of the linear solve: smoothing, residual and transfer on the GPU. The CPU does
//! the coarse solve in f64.

use std::cell::Cell;
use std::rc::Rc;

use wgpu::util::DeviceExt;

use super::{GPU, Gpu, map_read, wait};
use crate::fem::assembly::BsrMatrix;

const SOURCE: &str = include_str!("solve.wgsl");
const ENTRY_POINTS: [&str; 7] = [
    "mat_vec",
    "jacobi",
    "chebyshev",
    "axpby",
    "dots",
    "restriction",
    "prolongation",
];
const SLOT: u64 = 256;
const SLOTS: usize = 128;
const DOTS: usize = 256;

#[derive(Clone, Copy, PartialEq)]
enum Kernel {
    MatVec,
    Jacobi,
    Chebyshev,
    Axpby,
    Dots,
    Restriction,
    Prolongation,
}

pub(super) struct Kernels([wgpu::ComputePipeline; 7]);

impl Kernels {
    fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(SOURCE.into()),
        });
        Self(ENTRY_POINTS.map(|entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: None,
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        }))
    }
}

struct Op {
    kernel: Kernel,
    bind_group: wgpu::BindGroup,
    groups: u32,
    slot: u64,
    params: [u32; 4],
}

/// One multigrid level on the GPU: the f32 matrix, the Jacobi blocks, the transfer lists and the
/// vectors. `r` is the input of the V-cycle and `z` its output.
pub struct GpuLevel {
    gpu: Rc<Gpu>,
    nodes: usize,
    corners: usize,
    slots: Cell<usize>,
    params: wgpu::Buffer,
    projectors: wgpu::Buffer,
    offsets: wgpu::Buffer,
    columns: wgpu::Buffer,
    values: wgpu::Buffer,
    jacobi: wgpu::Buffer,
    inverses: wgpu::Buffer,
    restriction: wgpu::Buffer,
    prolongation: wgpu::Buffer,
    r: wgpu::Buffer,
    z: wgpu::Buffer,
    t: wgpu::Buffer,
    s: wgpu::Buffer,
    d: wgpu::Buffer,
    coarse_rhs: wgpu::Buffer,
    coarse_solution: wgpu::Buffer,
    partials: wgpu::Buffer,
    staging: wgpu::Buffer,
    pre: Vec<Op>,
    post: Vec<Op>,
}

/// The web backend frees a buffer only when the JS garbage collector runs, so a level for each
/// Newton iteration fills the GPU memory unless the buffers are destroyed.
impl Drop for GpuLevel {
    fn drop(&mut self) {
        for buffer in [
            &self.params,
            &self.projectors,
            &self.offsets,
            &self.columns,
            &self.values,
            &self.jacobi,
            &self.inverses,
            &self.restriction,
            &self.prolongation,
            &self.r,
            &self.z,
            &self.t,
            &self.s,
            &self.d,
            &self.coarse_rhs,
            &self.coarse_solution,
            &self.partials,
            &self.staging,
        ] {
            buffer.destroy();
        }
    }
}

fn to_u32(values: impl IntoIterator<Item = usize>) -> Vec<u32> {
    values.into_iter().map(|value| value as u32).collect()
}

fn to_f32(values: &[f64]) -> Vec<f32> {
    values.iter().map(|&value| value as f32).collect()
}

impl GpuLevel {
    /// `jacobi` holds the block index and the f32 inverse blocks in the layout of the `jacobi`
    /// kernel. `mid_offsets` and `mid_nodes` give the mid nodes of each corner node, and `edges`
    /// the 2 corner nodes of each mid node.
    pub fn new(
        matrix: &BsrMatrix,
        projectors: &[[[f64; 3]; 3]],
        jacobi: (&[u32], &[f32]),
        mid_offsets: &[usize],
        mid_nodes: &[u32],
        edges: &[[u32; 2]],
    ) -> Result<Self, String> {
        let gpu = GPU
            .with_borrow(Clone::clone)
            .ok_or("Initialize the GPU first.")?;
        let device = &gpu.device;
        let limits = device.limits();
        let limit = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        if 36 * matrix.values.len() as u64 > limit || matrix.values.len() > u32::MAX as usize {
            return Err("The matrix is too large for the GPU buffer limit.".to_string());
        }
        let nodes = matrix.n_nodes();
        let corners = mid_offsets.len() - 1;
        let storage = |contents: &[u8]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: if contents.is_empty() {
                    &[0; 4]
                } else {
                    contents
                },
                usage: wgpu::BufferUsages::STORAGE,
            })
        };
        let buffer = |floats: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (4 * floats).max(16) as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        let vector = |floats| {
            buffer(
                floats,
                wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
            )
        };
        let values = crate::par::phase("gpu matrix", || {
            let mut values = vec![0.0_f32; 9 * matrix.values.len()];
            crate::par::for_chunks_mut(&mut values, 9 * 4096, |start, values| {
                let blocks = &matrix.values[start / 9..(start + values.len()) / 9];
                for (value, &entry) in values.iter_mut().zip(blocks.as_flattened().as_flattened()) {
                    *value = entry as f32;
                }
            });
            storage(bytemuck::cast_slice(&values))
        });
        let mut restriction = to_u32(mid_offsets.iter().copied());
        restriction.extend(mid_nodes);
        let partials = (3 * nodes).div_ceil(DOTS);
        gpu.solve.get_or_init(|| Kernels::new(device));
        Ok(Self {
            nodes,
            corners,
            slots: Cell::new(0),
            params: buffer(
                SLOT as usize * SLOTS / 4,
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            ),
            projectors: storage(bytemuck::cast_slice(&to_f32(
                projectors.as_flattened().as_flattened(),
            ))),
            offsets: storage(bytemuck::cast_slice(&to_u32(
                matrix.row_offsets.iter().copied(),
            ))),
            columns: storage(bytemuck::cast_slice(&to_u32(
                matrix.columns.iter().copied(),
            ))),
            values,
            jacobi: storage(bytemuck::cast_slice(jacobi.0)),
            inverses: storage(bytemuck::cast_slice(jacobi.1)),
            restriction: storage(bytemuck::cast_slice(&restriction)),
            prolongation: storage(bytemuck::cast_slice(edges.as_flattened())),
            r: vector(3 * nodes),
            z: vector(3 * nodes),
            t: vector(3 * nodes),
            s: vector(3 * nodes),
            d: vector(3 * nodes),
            coarse_rhs: vector(3 * corners),
            coarse_solution: vector(3 * corners),
            partials: vector(partials),
            staging: buffer(
                (3 * nodes).max(partials),
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            ),
            pre: Vec::new(),
            post: Vec::new(),
            gpu,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn op(
        &self,
        kernel: Kernel,
        a: f64,
        b: f64,
        n: usize,
        m: usize,
        bindings: &[(u32, &wgpu::Buffer)],
    ) -> Result<Op, String> {
        let slot = self.slots.get();
        assert!(slot < SLOTS);
        self.slots.set(slot + 1);
        let slot = SLOT * slot as u64;
        let params = [
            (a as f32).to_bits(),
            (b as f32).to_bits(),
            n as u32,
            m as u32,
        ];
        self.gpu
            .queue
            .write_buffer(&self.params, slot, bytemuck::cast_slice(&params));
        let groups = n.div_ceil(if kernel == Kernel::Dots { DOTS } else { 64 });
        if groups
            > self
                .gpu
                .device
                .limits()
                .max_compute_workgroups_per_dimension as usize
        {
            return Err("The mesh has too many nodes for the GPU solver.".to_string());
        }
        let params_binding = wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &self.params,
                offset: slot,
                size: wgpu::BufferSize::new(16),
            }),
        };
        let entries: Vec<_> = std::iter::once(params_binding)
            .chain(
                bindings
                    .iter()
                    .map(|&(binding, buffer)| wgpu::BindGroupEntry {
                        binding,
                        resource: buffer.as_entire_binding(),
                    }),
            )
            .collect();
        let bind_group = self
            .gpu
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.kernels().0[kernel as usize].get_bind_group_layout(0),
                entries: &entries,
            });
        Ok(Op {
            kernel,
            bind_group,
            groups: groups as u32,
            slot,
            params,
        })
    }

    fn kernels(&self) -> &Kernels {
        self.gpu.solve.get().unwrap()
    }

    /// Sets the scalars of an op for the next submit.
    fn set(&self, op: &mut Op, a: f64, b: f64) {
        op.params[0] = (a as f32).to_bits();
        op.params[1] = (b as f32).to_bits();
        self.gpu
            .queue
            .write_buffer(&self.params, op.slot, bytemuck::cast_slice(&op.params));
    }

    fn mat_vec(&self, x: &wgpu::Buffer) -> Result<Op, String> {
        self.op(
            Kernel::MatVec,
            0.0,
            0.0,
            self.nodes,
            0,
            &[
                (2, &self.offsets),
                (3, &self.columns),
                (4, &self.values),
                (7, x),
                (9, &self.t),
            ],
        )
    }

    /// s = P M⁻¹ (x - a t).
    fn jacobi(&self, x: &wgpu::Buffer, a: f64) -> Result<Op, String> {
        self.op(
            Kernel::Jacobi,
            a,
            0.0,
            self.nodes,
            0,
            &[
                (1, &self.projectors),
                (5, &self.jacobi),
                (6, &self.inverses),
                (7, x),
                (8, &self.t),
                (9, &self.s),
            ],
        )
    }

    /// The partial sums of x y.
    fn dots(&self, x: &wgpu::Buffer, y: &wgpu::Buffer) -> Result<Op, String> {
        self.op(
            Kernel::Dots,
            0.0,
            0.0,
            3 * self.nodes,
            0,
            &[(7, x), (8, y), (9, &self.partials)],
        )
    }

    /// y = P (a y + b x).
    fn axpby(&self, a: f64, b: f64, x: &wgpu::Buffer, y: &wgpu::Buffer) -> Result<Op, String> {
        self.op(
            Kernel::Axpby,
            a,
            b,
            self.nodes,
            0,
            &[(1, &self.projectors), (7, x), (9, y)],
        )
    }

    /// Runs the ops in one submit and reads back the first `floats` values of `source`.
    async fn run<'a>(
        &self,
        ops: impl IntoIterator<Item = &'a Op>,
        clear: Option<&wgpu::Buffer>,
        source: &wgpu::Buffer,
        floats: usize,
    ) -> Result<Vec<f32>, String> {
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        if let Some(buffer) = clear {
            encoder.clear_buffer(buffer, 0, None);
        }
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            for op in ops {
                pass.set_pipeline(&self.kernels().0[op.kernel as usize]);
                pass.set_bind_group(0, &op.bind_group, &[]);
                pass.dispatch_workgroups(op.groups, 1, 1);
            }
        }
        let bytes = (4 * floats).max(4) as u64;
        encoder.copy_buffer_to_buffer(source, 0, &self.staging, 0, Some(bytes));
        self.gpu.queue.submit([encoder.finish()]);
        wait(&self.gpu, map_read([self.staging.slice(..bytes)])).await?;
        let mut host = vec![0.0_f32; floats];
        {
            let view = self
                .staging
                .slice(..bytes)
                .get_mapped_range()
                .map_err(|error| error.to_string())?;
            let host: &mut [u8] = bytemuck::cast_slice_mut(&mut host);
            #[cfg(target_arch = "wasm32")]
            view.as_uint8array().copy_to(host);
            #[cfg(not(target_arch = "wasm32"))]
            host.copy_from_slice(&view[..host.len()]);
        }
        self.staging.unmap();
        Ok(host)
    }

    async fn dot(&self, ops: &[&Op]) -> Result<f64, String> {
        let partials = (3 * self.nodes).div_ceil(DOTS);
        let values = self
            .run(ops.iter().copied(), None, &self.partials, partials)
            .await?;
        Ok(values.iter().map(|&value| f64::from(value)).sum())
    }

    /// The Lanczos coefficients of 10 steps of CG with the Jacobi preconditioner, from `start`.
    /// This is the GPU form of `chebyshev::lambda_max`.
    pub async fn lanczos(&self, start: &[f64]) -> Result<(Vec<f64>, Vec<f64>), String> {
        self.gpu
            .queue
            .write_buffer(&self.r, 0, bytemuck::cast_slice(&to_f32(start)));
        let jacobi = self.jacobi(&self.r, 0.0)?;
        let mut direction = self.axpby(0.0, 1.0, &self.s, &self.d)?;
        let mat_vec = self.mat_vec(&self.d)?;
        let curvature = self.dots(&self.d, &self.t)?;
        let mut residual = self.axpby(1.0, 0.0, &self.t, &self.r)?;
        let rz_dots = self.dots(&self.r, &self.s)?;
        let mut rz = self.dot(&[&jacobi, &rz_dots]).await?;
        let mut diagonal = Vec::with_capacity(10);
        let mut off_diagonal = Vec::with_capacity(9);
        let mut previous_alpha = 0.0;
        let mut previous_beta = 0.0;
        for step in 0..10 {
            if rz <= 0.0 || !rz.is_finite() {
                break;
            }
            let d_ad = self.dot(&[&direction, &mat_vec, &curvature]).await?;
            if d_ad <= 0.0 || !d_ad.is_finite() {
                break;
            }
            let alpha = rz / d_ad;
            diagonal.push(
                1.0 / alpha
                    + if step == 0 {
                        0.0
                    } else {
                        previous_beta / previous_alpha
                    },
            );
            if step > 0 {
                off_diagonal.push(f64::sqrt(previous_beta) / previous_alpha);
            }
            self.set(&mut residual, 1.0, -alpha);
            let next_rz = self.dot(&[&residual, &jacobi, &rz_dots]).await?;
            if next_rz <= 0.0 || !next_rz.is_finite() {
                break;
            }
            let beta = next_rz / rz;
            self.set(&mut direction, beta, 1.0);
            previous_alpha = alpha;
            previous_beta = beta;
            rz = next_rz;
        }
        Ok((diagonal, off_diagonal))
    }

    /// Builds the V-cycle ops: `smoothing` Chebyshev smoothings before and after the coarse
    /// correction. `chebyshev` holds the (a, b) of each Chebyshev step, with
    /// `d = a d + b M⁻¹ (r - A z)` and `z = P (z + d)`.
    pub fn smoother(&mut self, chebyshev: &[(f64, f64)], smoothing: usize) -> Result<(), String> {
        let smooth = |ops: &mut Vec<Op>, from_zero: bool| -> Result<(), String> {
            for (step, &(a, b)) in chebyshev.iter().enumerate() {
                let zero = from_zero && step == 0;
                if !zero {
                    ops.push(self.mat_vec(&self.z)?);
                }
                ops.push(self.jacobi(&self.r, if zero { 0.0 } else { 1.0 })?);
                ops.push(self.op(
                    Kernel::Chebyshev,
                    a,
                    b,
                    self.nodes,
                    0,
                    &[
                        (1, &self.projectors),
                        (7, &self.s),
                        (9, &self.d),
                        (10, &self.z),
                    ],
                )?);
            }
            Ok(())
        };
        let mut pre = Vec::new();
        for index in 0..smoothing {
            smooth(&mut pre, index == 0)?;
        }
        pre.push(self.mat_vec(&self.z)?);
        pre.push(self.op(
            Kernel::Restriction,
            1.0,
            0.0,
            self.corners,
            0,
            &[
                (1, &self.projectors),
                (5, &self.restriction),
                (7, &self.r),
                (8, &self.t),
                (9, &self.coarse_rhs),
            ],
        )?);
        let mut post = vec![self.op(
            Kernel::Prolongation,
            0.0,
            0.0,
            self.nodes,
            self.corners,
            &[
                (1, &self.projectors),
                (5, &self.prolongation),
                (7, &self.coarse_solution),
                (9, &self.z),
            ],
        )?];
        for _ in 0..smoothing {
            smooth(&mut post, false)?;
        }
        self.pre = pre;
        self.post = post;
        Ok(())
    }

    /// The pre-smoothing from z = 0 and the restricted residual of the V-cycle for `r`.
    pub async fn restrict(&self, r: &[f64], coarse_rhs: &mut [f64]) -> Result<(), String> {
        self.gpu
            .queue
            .write_buffer(&self.r, 0, bytemuck::cast_slice(&to_f32(r)));
        let values = self
            .run(&self.pre, Some(&self.z), &self.coarse_rhs, 3 * self.corners)
            .await?;
        for (value, &host) in coarse_rhs.iter_mut().zip(&values) {
            *value = f64::from(host);
        }
        Ok(())
    }

    /// The coarse correction and the post-smoothing. Writes the result of the V-cycle to `z`.
    pub async fn prolong(&self, coarse_solution: &[f64], z: &mut [f64]) -> Result<(), String> {
        self.gpu.queue.write_buffer(
            &self.coarse_solution,
            0,
            bytemuck::cast_slice(&to_f32(coarse_solution)),
        );
        let values = self.run(&self.post, None, &self.z, 3 * self.nodes).await?;
        for (value, &host) in z.iter_mut().zip(&values) {
            *value = f64::from(host);
        }
        Ok(())
    }
}
