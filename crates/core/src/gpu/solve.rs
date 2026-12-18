//! The f32 linear solve on the GPU: the V-cycle (smoothing, residual, transfer and a coarse CG with
//! a fixed number of iterations) and, for a matrix on the GPU, the coarse matrix, the inverse Jacobi
//! blocks and a flexible PCG.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use wgpu::util::DeviceExt;

use super::{GPU, Gpu, map_read, wait};
use crate::fem::assembly::BsrMatrix;
use crate::solver::pcg::{CONVERGENCE_ERROR, MOVEMENT_ERROR};

const SOURCE: &str = include_str!("shaders/solve.wgsl");
const ENTRY_POINTS: [&str; 11] = [
    "mat_vec",
    "jacobi",
    "chebyshev",
    "axpby",
    "restriction",
    "prolongation",
    "dot_scalar",
    "cg_solution",
    "cg_direction",
    "galerkin",
    "invert",
];
const COARSE_STEPS: usize = 57;
const LANCZOS_STEPS: usize = 10;
const SLOT: u64 = 256;
const SLOTS: usize = 128;

thread_local! {
    /// The level of the last solve. The next solve with the same pattern uploads only the values.
    pub(super) static LEVEL: RefCell<Option<GpuLevel>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, PartialEq)]
enum Kernel {
    MatVec,
    Jacobi,
    Chebyshev,
    Axpby,
    Restriction,
    Prolongation,
    DotScalar,
    CgSolution,
    CgDirection,
    Galerkin,
    Invert,
}

pub(super) struct Kernels([wgpu::ComputePipeline; 11]);

impl Kernels {
    pub(super) fn new(device: &wgpu::Device) -> Self {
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

enum Step<'a> {
    Op(&'a Op),
    Clear(&'a wgpu::Buffer),
    Copy(&'a wgpu::Buffer, &'a wgpu::Buffer, u64),
}

struct Op {
    kernel: Kernel,
    bind_group: wgpu::BindGroup,
    groups: u32,
}

/// The data of a level that stays the same for each Newton iteration on the same mesh.
#[derive(PartialEq)]
struct Pattern {
    offsets: Vec<u32>,
    columns: Vec<u32>,
    restriction: Vec<u32>,
    prolongation: Vec<u32>,
    jacobi: Vec<u32>,
    inverses: usize,
    coarse_offsets: Vec<u32>,
    coarse_columns: Vec<u32>,
    coarse_jacobi: Vec<u32>,
    coarse_inverses: usize,
    /// The fine matrix values of a [`GpuLists`] level.
    values: Option<wgpu::Buffer>,
}

/// The lists of a level whose fine matrix is already on the GPU. `rows` holds the row of each
/// block of the fine matrix. `galerkin` is the index of the `galerkin` kernel. `invert` holds the
/// index of the `invert` kernel and the number of Jacobi blocks of each level, and `inverses` the
/// number of inverse values of each level.
pub struct GpuLists<'a> {
    pub values: &'a wgpu::Buffer,
    pub rows: &'a [u32],
    pub galerkin: &'a [u32],
    pub invert: [(&'a [u32], usize); 2],
    pub inverses: [usize; 2],
}

/// The buffers of a [`GpuLists`] level: the lists and the PCG vectors. `blocks` holds the number of
/// coarse matrix blocks and of Jacobi blocks of each level. `outer` holds the r z of the two
/// parities, p A p, z r_old and r r of the PCG.
struct System {
    rows: wgpu::Buffer,
    galerkin: wgpu::Buffer,
    fine_invert: wgpu::Buffer,
    coarse_invert: wgpu::Buffer,
    blocks: [usize; 3],
    x: wgpu::Buffer,
    p: wgpu::Buffer,
    previous: wgpu::Buffer,
    outer: wgpu::Buffer,
}

impl System {
    fn buffers(&self) -> [&wgpu::Buffer; 8] {
        [
            &self.rows,
            &self.galerkin,
            &self.fine_invert,
            &self.coarse_invert,
            &self.x,
            &self.p,
            &self.previous,
            &self.outer,
        ]
    }
}

/// The two multigrid levels on the GPU: the f32 matrices, the Jacobi blocks, the transfer lists and
/// the vectors. `r` is the input of the V-cycle and `z` its output. The coarse CG uses
/// `coarse_rhs` as its residual and keeps r z and p A p in `scalars`.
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
    coarse_offsets: wgpu::Buffer,
    coarse_columns: wgpu::Buffer,
    coarse_values: wgpu::Buffer,
    coarse_jacobi: wgpu::Buffer,
    coarse_inverses: wgpu::Buffer,
    coarse_rhs: wgpu::Buffer,
    coarse_solution: wgpu::Buffer,
    coarse_z: wgpu::Buffer,
    coarse_p: wgpu::Buffer,
    coarse_q: wgpu::Buffer,
    scalars: wgpu::Buffer,
    history: wgpu::Buffer,
    staging: wgpu::Buffer,
    ops: Vec<Op>,
    /// The indices in `ops` of the V-cycle.
    cycle: Vec<usize>,
    system: Option<System>,
    pattern: Pattern,
}

/// The web backend frees a buffer only when the JS garbage collector runs, so a level for each
/// Newton iteration fills the GPU memory unless the buffers are destroyed.
impl Drop for GpuLevel {
    fn drop(&mut self) {
        if self.pattern.values.is_none() {
            self.values.destroy();
        }
        for buffer in self.system.iter().flat_map(System::buffers) {
            buffer.destroy();
        }
        for buffer in [
            &self.params,
            &self.projectors,
            &self.offsets,
            &self.columns,
            &self.jacobi,
            &self.inverses,
            &self.restriction,
            &self.prolongation,
            &self.r,
            &self.z,
            &self.t,
            &self.s,
            &self.d,
            &self.coarse_offsets,
            &self.coarse_columns,
            &self.coarse_values,
            &self.coarse_jacobi,
            &self.coarse_inverses,
            &self.coarse_rhs,
            &self.coarse_solution,
            &self.coarse_z,
            &self.coarse_p,
            &self.coarse_q,
            &self.scalars,
            &self.history,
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

/// Writes `values` as f32 to `buffer`. The threads convert the values directly into the staging
/// memory of the queue.
fn write_f32(queue: &wgpu::Queue, buffer: &wgpu::Buffer, values: &[f64]) {
    const CHUNK: usize = 1 << 16;
    let Some(size) = wgpu::BufferSize::new(4 * values.len() as u64) else {
        return;
    };
    let Some(mut view) = queue.write_buffer_with(buffer, 0, size) else {
        return;
    };
    let mut rest = view.slice(..).into_chunks::<4>().0;
    let mut chunks = Vec::new();
    while rest.len() > CHUNK {
        let (chunk, tail) = rest.split_at(CHUNK);
        chunks.push(chunk);
        rest = tail;
    }
    chunks.push(rest);
    crate::util::par::for_chunks_mut(&mut chunks, 1, |index, chunk| {
        std::mem::take(&mut chunk[0]).write_iter(
            values[index * CHUNK..]
                .iter()
                .take(CHUNK)
                .map(|&value| (value as f32).to_ne_bytes()),
        );
    });
}

impl GpuLevel {
    /// `fine` and `coarse` hold the matrix of each level with its Jacobi block index and f32
    /// inverse blocks in the layout of the `jacobi` kernel. `mid_offsets` and `mid_nodes` give the
    /// mid nodes of each corner node, and `edges` the 2 corner nodes of each mid node. With
    /// `lists`, the matrices give only the pattern, the inverses are empty and [`Self::setup`]
    /// computes them.
    pub fn new(
        (matrix, jacobi): (&BsrMatrix, (&[u32], &[f32])),
        (coarse, coarse_jacobi): (&BsrMatrix, (&[u32], &[f32])),
        projectors: &[[[f64; 3]; 3]],
        mid_offsets: &[usize],
        mid_nodes: &[u32],
        edges: &[[u32; 2]],
        lists: Option<GpuLists>,
    ) -> Result<Self, String> {
        let gpu = GPU
            .with_borrow(Clone::clone)
            .ok_or("Initialize the GPU first.")?;
        let device = &gpu.device;
        let limit = gpu.limit();
        if 36 * matrix.columns.len() as u64 > limit || matrix.columns.len() > u32::MAX as usize {
            return Err("The matrix is too large for the GPU buffer limit.".to_string());
        }
        if let Some(lists) = &lists
            && [
                lists.galerkin.len(),
                lists.invert[0].0.len(),
                lists.invert[1].0.len(),
                lists.inverses[0],
                lists.inverses[1],
            ]
            .iter()
            .any(|&n| 4 * n as u64 > limit)
        {
            return Err("The solver lists are too large for the GPU buffer limit.".to_string());
        }
        let nodes = matrix.n_nodes();
        let corners = mid_offsets.len() - 1;
        let mut restriction = to_u32(mid_offsets.iter().copied());
        restriction.extend(mid_nodes);
        let pattern = Pattern {
            offsets: to_u32(matrix.row_offsets.iter().copied()),
            columns: to_u32(matrix.columns.iter().copied()),
            restriction,
            prolongation: edges.as_flattened().to_vec(),
            jacobi: jacobi.0.to_vec(),
            inverses: lists
                .as_ref()
                .map_or(jacobi.1.len(), |lists| lists.inverses[0]),
            coarse_offsets: to_u32(coarse.row_offsets.iter().copied()),
            coarse_columns: to_u32(coarse.columns.iter().copied()),
            coarse_jacobi: coarse_jacobi.0.to_vec(),
            coarse_inverses: lists
                .as_ref()
                .map_or(coarse_jacobi.1.len(), |lists| lists.inverses[1]),
            values: lists.as_ref().map(|lists| lists.values.clone()),
        };
        let coarse_values = to_f32(coarse.values.as_flattened().as_flattened());
        let values = matrix.values.as_flattened().as_flattened();
        let projectors = to_f32(projectors.as_flattened().as_flattened());
        if let Some(mut level) = LEVEL.take().filter(|level| level.pattern == pattern) {
            crate::util::par::phase("gpu matrix", || {
                write_f32(&gpu.queue, &level.values, values)
            });
            for (buffer, values) in [
                (&level.projectors, &projectors[..]),
                (&level.inverses, jacobi.1),
                (&level.coarse_values, &coarse_values),
                (&level.coarse_inverses, coarse_jacobi.1),
            ] {
                if !values.is_empty() {
                    gpu.queue
                        .write_buffer(buffer, 0, bytemuck::cast_slice(values));
                }
            }
            level.slots.set(0);
            level.ops.clear();
            level.cycle.clear();
            return Ok(level);
        }
        let storage = |contents: &[u8]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: if contents.is_empty() {
                    &[0; 4]
                } else {
                    contents
                },
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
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
        let system = lists.map(|lists| System {
            rows: storage(bytemuck::cast_slice(lists.rows)),
            galerkin: storage(bytemuck::cast_slice(lists.galerkin)),
            fine_invert: storage(bytemuck::cast_slice(lists.invert[0].0)),
            coarse_invert: storage(bytemuck::cast_slice(lists.invert[1].0)),
            blocks: [coarse.columns.len(), lists.invert[0].1, lists.invert[1].1],
            x: vector(3 * nodes),
            p: vector(3 * nodes),
            previous: vector(3 * nodes),
            outer: vector(5),
        });
        let inverses = |values: &[f32], count| {
            if values.is_empty() {
                vector(count)
            } else {
                storage(bytemuck::cast_slice(values))
            }
        };
        gpu.solve.get_or_init(|| Kernels::new(device));
        Ok(Self {
            nodes,
            corners,
            slots: Cell::new(0),
            params: buffer(
                SLOT as usize * SLOTS / 4,
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            ),
            projectors: storage(bytemuck::cast_slice(&projectors)),
            offsets: storage(bytemuck::cast_slice(&pattern.offsets)),
            columns: storage(bytemuck::cast_slice(&pattern.columns)),
            values: match &pattern.values {
                Some(values) => values.clone(),
                None => {
                    let buffer = vector(values.len());
                    crate::util::par::phase("gpu matrix", || {
                        write_f32(&gpu.queue, &buffer, values)
                    });
                    buffer
                }
            },
            jacobi: storage(bytemuck::cast_slice(jacobi.0)),
            inverses: inverses(jacobi.1, pattern.inverses),
            restriction: storage(bytemuck::cast_slice(&pattern.restriction)),
            prolongation: storage(bytemuck::cast_slice(&pattern.prolongation)),
            r: vector(3 * nodes),
            z: vector(3 * nodes),
            t: vector(3 * nodes),
            s: vector(3 * nodes),
            d: vector(3 * nodes),
            coarse_offsets: storage(bytemuck::cast_slice(&pattern.coarse_offsets)),
            coarse_columns: storage(bytemuck::cast_slice(&pattern.coarse_columns)),
            coarse_values: if coarse_values.is_empty() {
                vector(9 * coarse.columns.len())
            } else {
                storage(bytemuck::cast_slice(&coarse_values))
            },
            coarse_jacobi: storage(bytemuck::cast_slice(coarse_jacobi.0)),
            coarse_inverses: inverses(coarse_jacobi.1, pattern.coarse_inverses),
            coarse_rhs: vector(3 * corners),
            coarse_solution: vector(3 * corners),
            coarse_z: vector(3 * corners),
            coarse_p: vector(3 * corners),
            coarse_q: vector(3 * corners),
            scalars: vector(4),
            history: vector(3 * LANCZOS_STEPS),
            staging: buffer(
                (3 * nodes).max(3 * LANCZOS_STEPS),
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            ),
            ops: Vec::new(),
            cycle: Vec::new(),
            system,
            pattern,
            gpu,
        })
    }

    /// Keeps the level for the next solve.
    pub fn keep(self) {
        LEVEL.set(Some(self));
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
        let groups = match kernel {
            Kernel::DotScalar => 1,
            _ => n.div_ceil(64),
        };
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
        })
    }

    fn kernels(&self) -> &Kernels {
        self.gpu
            .solve
            .get()
            .expect("the setup compiles the kernels")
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

    /// Runs the steps in one submit and reads back the first `floats` values of `source`.
    async fn run<'a>(
        &self,
        steps: impl IntoIterator<Item = Step<'a>>,
        source: &wgpu::Buffer,
        floats: usize,
    ) -> Result<Vec<f32>, String> {
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let mut pass = None;
        for step in steps {
            match step {
                Step::Clear(buffer) => {
                    pass = None;
                    encoder.clear_buffer(buffer, 0, None);
                }
                Step::Copy(from, to, offset) => {
                    pass = None;
                    encoder.copy_buffer_to_buffer(from, 0, to, offset, Some(12));
                }
                Step::Op(op) => {
                    let pass = pass.get_or_insert_with(|| {
                        encoder
                            .begin_compute_pass(&Default::default())
                            .forget_lifetime()
                    });
                    pass.set_pipeline(&self.kernels().0[op.kernel as usize]);
                    pass.set_bind_group(0, &op.bind_group, &[]);
                    pass.dispatch_workgroups(op.groups, 1, 1);
                }
            }
        }
        drop(pass);
        let bytes = (4 * floats).max(4) as u64;
        self.staging.unmap();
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

    /// The Lanczos coefficients of 10 steps of CG with the Jacobi preconditioner, from `start`, in
    /// one submit. The scalars of each step go to `history`. This is the GPU form of
    /// `chebyshev::lambda_max`.
    pub async fn lanczos(&self, start: &[f64]) -> Result<(Vec<f64>, Vec<f64>), String> {
        self.gpu
            .queue
            .write_buffer(&self.r, 0, bytemuck::cast_slice(&to_f32(start)));
        let dot = |x, t, slot| {
            self.op(
                Kernel::DotScalar,
                0.0,
                0.0,
                3 * self.nodes,
                slot,
                &[(7, x), (8, t), (9, &self.scalars)],
            )
        };
        let start = [
            self.jacobi(&self.r, 0.0)?,
            self.axpby(0.0, 1.0, &self.s, &self.d)?,
            dot(&self.r, &self.s, 0)?,
        ];
        let mut steps = [Vec::new(), Vec::new()];
        for (parity, step) in steps.iter_mut().enumerate() {
            *step = vec![
                self.mat_vec(&self.d)?,
                dot(&self.d, &self.t, 2)?,
                self.op(
                    Kernel::CgSolution,
                    0.0,
                    0.0,
                    self.nodes,
                    parity,
                    &[
                        (1, &self.projectors),
                        (7, &self.d),
                        (8, &self.t),
                        (9, &self.r),
                        (10, &self.z),
                        (11, &self.scalars),
                    ],
                )?,
                self.jacobi(&self.r, 0.0)?,
                dot(&self.r, &self.s, 1 - parity)?,
                self.op(
                    Kernel::CgDirection,
                    0.0,
                    0.0,
                    self.nodes,
                    parity,
                    &[(7, &self.s), (9, &self.d), (11, &self.scalars)],
                )?,
            ];
        }
        let history = self
            .run(
                start
                    .iter()
                    .map(Step::Op)
                    .chain((0..LANCZOS_STEPS).flat_map(|step| {
                        steps[step % 2].iter().map(Step::Op).chain([Step::Copy(
                            &self.scalars,
                            &self.history,
                            12 * step as u64,
                        )])
                    })),
                &self.history,
                3 * LANCZOS_STEPS,
            )
            .await?;
        let mut diagonal = Vec::with_capacity(LANCZOS_STEPS);
        let mut off_diagonal = Vec::with_capacity(LANCZOS_STEPS - 1);
        let mut previous_alpha = 0.0;
        let mut previous_beta = 0.0;
        for (step, scalars) in history.as_chunks::<3>().0.iter().enumerate() {
            let parity = step % 2;
            let [rz, d_ad, next_rz] =
                [scalars[parity], scalars[2], scalars[1 - parity]].map(f64::from);
            if rz <= 0.0 || !rz.is_finite() || d_ad <= 0.0 || !d_ad.is_finite() {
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
            if next_rz <= 0.0 || !next_rz.is_finite() {
                break;
            }
            previous_alpha = alpha;
            previous_beta = next_rz / rz;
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
        let mut ops = Vec::new();
        for index in 0..smoothing {
            smooth(&mut ops, index == 0)?;
        }
        ops.push(self.mat_vec(&self.z)?);
        ops.push(self.op(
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
        let corners = self.corners;
        let dot = |x, t, slot| {
            self.op(
                Kernel::DotScalar,
                0.0,
                0.0,
                3 * corners,
                slot,
                &[(7, x), (8, t), (9, &self.scalars)],
            )
        };
        let preconditioner = || {
            self.op(
                Kernel::Jacobi,
                0.0,
                0.0,
                corners,
                0,
                &[
                    (1, &self.projectors),
                    (5, &self.coarse_jacobi),
                    (6, &self.coarse_inverses),
                    (7, &self.coarse_rhs),
                    (8, &self.coarse_q),
                    (9, &self.coarse_z),
                ],
            )
        };
        ops.push(preconditioner()?);
        ops.push(self.op(
            Kernel::Axpby,
            0.0,
            1.0,
            corners,
            0,
            &[
                (1, &self.projectors),
                (7, &self.coarse_z),
                (9, &self.coarse_p),
            ],
        )?);
        ops.push(dot(&self.coarse_rhs, &self.coarse_z, 0)?);
        let mut cycle: Vec<usize> = (0..ops.len()).collect();
        let mut steps = [Vec::new(), Vec::new()];
        for (parity, step) in steps.iter_mut().enumerate() {
            step.push(ops.len());
            ops.push(self.op(
                Kernel::MatVec,
                0.0,
                0.0,
                corners,
                0,
                &[
                    (2, &self.coarse_offsets),
                    (3, &self.coarse_columns),
                    (4, &self.coarse_values),
                    (7, &self.coarse_p),
                    (9, &self.coarse_q),
                ],
            )?);
            ops.push(dot(&self.coarse_p, &self.coarse_q, 2)?);
            ops.push(self.op(
                Kernel::CgSolution,
                0.0,
                0.0,
                corners,
                parity,
                &[
                    (1, &self.projectors),
                    (7, &self.coarse_p),
                    (8, &self.coarse_q),
                    (9, &self.coarse_rhs),
                    (10, &self.coarse_solution),
                    (11, &self.scalars),
                ],
            )?);
            ops.push(preconditioner()?);
            ops.push(dot(&self.coarse_rhs, &self.coarse_z, 1 - parity)?);
            ops.push(self.op(
                Kernel::CgDirection,
                0.0,
                0.0,
                corners,
                parity,
                &[
                    (7, &self.coarse_z),
                    (9, &self.coarse_p),
                    (11, &self.scalars),
                ],
            )?);
            step.extend(step[0] + 1..ops.len());
        }
        for index in 0..COARSE_STEPS {
            let step = &steps[index % 2];
            cycle.extend(&step[..if index + 1 == COARSE_STEPS { 3 } else { 6 }]);
        }
        let post = ops.len();
        ops.push(self.op(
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
        )?);
        for _ in 0..smoothing {
            smooth(&mut ops, false)?;
        }
        cycle.extend(post..ops.len());
        self.ops = ops;
        self.cycle = cycle;
        Ok(())
    }

    /// The steps of the V-cycle from `r` to `z`.
    fn cycle(&self) -> impl Iterator<Item = Step<'_>> {
        [Step::Clear(&self.z), Step::Clear(&self.coarse_solution)]
            .into_iter()
            .chain(self.cycle.iter().map(|&index| Step::Op(&self.ops[index])))
    }

    /// Writes the V-cycle for `r` to `z` in one submit.
    pub async fn v_cycle(&self, r: &[f64], z: &mut [f64]) -> Result<(), String> {
        self.gpu
            .queue
            .write_buffer(&self.r, 0, bytemuck::cast_slice(&to_f32(r)));
        let values = self.run(self.cycle(), &self.z, 3 * self.nodes).await?;
        for (value, &host) in z.iter_mut().zip(&values) {
            *value = f64::from(host);
        }
        Ok(())
    }

    fn system(&self) -> Result<&System, String> {
        self.system
            .as_ref()
            .ok_or_else(|| "The level has no GPU matrix.".to_string())
    }

    /// Starts the coarse matrix and the inverse Jacobi blocks of both levels on the GPU.
    pub fn setup(&self) -> Result<(), String> {
        let system = self.system()?;
        let [coarse, fine_blocks, coarse_blocks] = system.blocks;
        let ops = [
            self.op(
                Kernel::Galerkin,
                0.0,
                0.0,
                coarse,
                self.corners,
                &[
                    (1, &self.projectors),
                    (2, &system.rows),
                    (3, &self.columns),
                    (4, &self.values),
                    (5, &system.galerkin),
                    (9, &self.coarse_values),
                ],
            )?,
            self.op(
                Kernel::Invert,
                0.0,
                0.0,
                fine_blocks,
                0,
                &[
                    (1, &self.projectors),
                    (4, &self.values),
                    (5, &system.fine_invert),
                    (9, &self.inverses),
                ],
            )?,
            self.op(
                Kernel::Invert,
                0.0,
                0.0,
                coarse_blocks,
                0,
                &[
                    (1, &self.projectors),
                    (4, &self.coarse_values),
                    (5, &system.coarse_invert),
                    (9, &self.coarse_inverses),
                ],
            )?,
        ];
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            for op in &ops {
                pass.set_pipeline(&self.kernels().0[op.kernel as usize]);
                pass.set_bind_group(0, &op.bind_group, &[]);
                pass.dispatch_workgroups(op.groups, 1, 1);
            }
        }
        self.gpu.queue.submit([encoder.finish()]);
        Ok(())
    }

    /// Solves A x = b with the flexible PCG and the V-cycle of [`Self::smoother`] to the relative
    /// residual `tolerance`, in one submit for each iteration.
    pub async fn pcg(
        &self,
        b: &[f64],
        tolerance: f64,
        progress: &mut dyn FnMut(usize, f64, f64),
    ) -> Result<Vec<f64>, String> {
        let system = self.system()?;
        let n_dof = 3 * self.nodes;
        let b_norm = b.iter().map(|value| value * value).sum::<f64>().sqrt();
        if b_norm == 0.0 {
            return Ok(vec![0.0; n_dof]);
        }
        self.gpu
            .queue
            .write_buffer(&self.r, 0, bytemuck::cast_slice(&to_f32(b)));
        let dot = |x, t, slot| {
            self.op(
                Kernel::DotScalar,
                0.0,
                0.0,
                n_dof,
                slot,
                &[(7, x), (8, t), (9, &system.outer)],
            )
        };
        let start = [
            dot(&self.r, &self.z, 0)?,
            self.axpby(0.0, 1.0, &self.z, &system.p)?,
        ];
        let mut steps = Vec::new();
        for parity in 0..2 {
            let before = [
                self.mat_vec(&system.p)?,
                dot(&system.p, &self.t, 2)?,
                self.axpby(0.0, 1.0, &self.r, &system.previous)?,
                self.op(
                    Kernel::CgSolution,
                    0.0,
                    0.0,
                    self.nodes,
                    parity,
                    &[
                        (1, &self.projectors),
                        (7, &system.p),
                        (8, &self.t),
                        (9, &self.r),
                        (10, &system.x),
                        (11, &system.outer),
                    ],
                )?,
                dot(&self.r, &self.r, 4)?,
            ];
            let after = [
                dot(&self.r, &self.z, 1 - parity)?,
                dot(&self.z, &system.previous, 3)?,
                self.op(
                    Kernel::CgDirection,
                    1.0,
                    0.0,
                    self.nodes,
                    parity,
                    &[(7, &self.z), (9, &system.p), (11, &system.outer)],
                )?,
            ];
            steps.push((before, after));
        }
        self.run(
            std::iter::once(Step::Clear(&system.x))
                .chain(self.cycle())
                .chain(start.iter().map(Step::Op)),
            &system.outer,
            5,
        )
        .await?;
        for iteration in 1..=(2 * n_dof).max(1000) {
            crate::util::par::count("pcg iterations", 1);
            let parity = (iteration - 1) % 2;
            let (before, after) = &steps[parity];
            let outer = self
                .run(
                    before
                        .iter()
                        .map(Step::Op)
                        .chain(self.cycle())
                        .chain(after.iter().map(Step::Op)),
                    &system.outer,
                    5,
                )
                .await?;
            let [rz, curvature, rr] = [outer[parity], outer[2], outer[4]].map(f64::from);
            if curvature <= 0.0 {
                return Err(MOVEMENT_ERROR.to_string());
            }
            if !curvature.is_finite() || rz <= 0.0 || !rz.is_finite() {
                return Err(CONVERGENCE_ERROR.to_string());
            }
            let relative = rr.sqrt() / b_norm;
            let p = crate::solver::log_progress(1.0, relative, tolerance);
            if relative < tolerance {
                progress(iteration, relative, p);
                let x = self.run([], &system.x, n_dof).await?;
                return Ok(x.into_iter().map(f64::from).collect());
            }
            if iteration % 10 == 0 {
                progress(iteration, relative, p.min(1.0 - 1e-12));
            }
            if !relative.is_finite() {
                return Err(CONVERGENCE_ERROR.to_string());
            }
        }
        Err(CONVERGENCE_ERROR.to_string())
    }
}
