//! Element tangents of the nonlinear assembly and the f32 V-cycle of the linear solve on the GPU.
//!
//! The wgpu objects are not `Send` on the web. They stay in a thread-local value of the thread that
//! calls [`init`] and never go into the thread pool.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use wgpu::util::DeviceExt;

use crate::fem::analysis::nonlinear::{Gradients, SolidNonlinear, tensor_voigt};
use crate::fem::assembly::BsrMatrix;
use crate::fem::element::prism::penta15_gradients;
use crate::fem::element::pyramid::pyra13_gradients;
use crate::fem::element::quadrature::{
    PENTA15_POINTS, PENTA15_WEIGHTS, PYRA13_POINTS, PYRA13_WEIGHTS, TET10_POINTS, TET10_WEIGHTS,
};
use crate::fem::element::tet10_gradients;
use crate::fem::model::material::MaterialHistory;
use crate::mesh::Point;
use crate::util::par::{phase, phase_async};

const TANGENT: &str = include_str!("shaders/tangent.wgsl");
const MATERIAL: &str = include_str!("shaders/material.wgsl");
const MIXED: &str = include_str!("shaders/mixed.wgsl");
const SCATTER: &str = include_str!("shaders/scatter.wgsl");
const HISTORY: usize = 13;
const POINT: usize = 51;

mod solve;
pub use solve::{GpuLevel, GpuLists};

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    solve: OnceCell<solve::Kernels>,
    /// The shader module and the pipelines of each element tangent source.
    tangent: RefCell<HashMap<String, TangentShader>>,
    lost: Arc<AtomicBool>,
}

type TangentShader = (
    wgpu::ShaderModule,
    Vec<(&'static str, wgpu::ComputePipeline)>,
);

impl Gpu {
    fn pipeline(&self, source: &str, entry: &'static str) -> wgpu::ComputePipeline {
        let mut shaders = self.tangent.borrow_mut();
        let (module, pipelines) = shaders.entry(source.to_string()).or_insert_with(|| {
            let module = self
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: None,
                    source: wgpu::ShaderSource::Wgsl(source.into()),
                });
            (module, Vec::new())
        });
        if let Some((_, pipeline)) = pipelines.iter().find(|(name, _)| *name == entry) {
            return pipeline.clone();
        }
        let pipeline = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: None,
                module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            });
        pipelines.push((entry, pipeline.clone()));
        pipeline
    }

    /// The size limit of one buffer binding.
    fn limit(&self) -> u64 {
        let limits = self.device.limits();
        let limit = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        #[cfg(test)]
        return limit.min(test::LIMIT.get());
        #[cfg(not(test))]
        limit
    }
}

thread_local! {
    static GPU: RefCell<Option<Rc<Gpu>>> = const { RefCell::new(None) };
    static SOLVER: Cell<bool> = const { Cell::new(false) };
    static F32_SOLVER: Cell<bool> = const { Cell::new(false) };
    static FAILURE: Cell<bool> = const { Cell::new(false) };
    static REPORT: Cell<Report> = const { Cell::new(Report::CPU) };
}

/// Switches that force the GPU failures in the tests.
#[cfg(test)]
pub mod test {
    use std::cell::Cell;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    static SERIAL: Mutex<()> = Mutex::new(());

    /// The GPU of one test. Its drop closes the GPU, also after a panic.
    pub struct Device {
        _serial: MutexGuard<'static, ()>,
    }

    impl Drop for Device {
        fn drop(&mut self) {
            super::close();
        }
    }

    /// Opens the GPU for one test, or gives `None` if there is no adapter. The tests open one
    /// device at a time, because the NVIDIA driver can block when one thread destroys its device
    /// while other threads use their devices.
    pub fn open() -> Option<Device> {
        let serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
        match pollster::block_on(super::init()) {
            Ok(adapter) => {
                eprintln!("GPU adapter: {adapter}");
                Some(Device { _serial: serial })
            }
            Err(error) => {
                eprintln!("Test skipped. There is no GPU adapter: {error}");
                None
            }
        }
    }

    thread_local! {
        pub(super) static LIMIT: Cell<u64> = const { Cell::new(u64::MAX) };
        pub(super) static FAILED_WAITS: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
    }

    /// Sets a smaller buffer binding size limit.
    pub fn limit(bytes: u64) {
        LIMIT.set(bytes);
    }

    /// Makes `count` GPU readbacks fail after the next `skip` readbacks.
    pub fn fail_waits(skip: usize, count: usize) {
        FAILED_WAITS.set((skip, count));
    }

    /// Marks the device of the calling thread as lost.
    pub fn lose() {
        super::GPU.with_borrow(|gpu| {
            if let Some(gpu) = gpu {
                gpu.lost.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        });
    }
}

/// The variants that ran in the last solve and the reason of the last fallback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    pub tangent: &'static str,
    pub solver: &'static str,
    pub fallback: Option<&'static str>,
}

impl Report {
    const CPU: Self = Self {
        tangent: "cpu",
        solver: "cpu",
        fallback: None,
    };
}

pub const NO_GPU: &str = "The GPU is not available, so the CPU solved the model.";
pub const TANGENT_FAILED: &str =
    "The GPU could not calculate the element tangents of this mesh, so the CPU calculated them.";
pub const SYSTEM_FAILED: &str =
    "The GPU f32 linear solve could not start for this mesh, so the app used GPU mixed.";
pub const FOLLOWER: &str =
    "Pressure and moment loads with large deformation need GPU mixed for the linear solve.";
pub const SMALL_DEFORMATION: &str =
    "Plasticity without large deformation needs GPU mixed for the linear solve.";
pub const ARC_LENGTH: &str = "The snap-through path needs GPU mixed for the linear solve.";
pub const TIED: &str = "Contact between faces of the part needs GPU mixed for the linear solve.";
pub const RETRY_MIXED: &str =
    "The GPU f32 linear solve failed, so GPU mixed solved the step again.";
pub const RETRY_CPU: &str = "The GPU failed, so the CPU solved the step again.";

/// Sets the solver variant of the calling thread: "cpu", "mixed" or "f32".
pub fn select(solver: &str) -> Result<(), String> {
    let (gpu, f32_solver) = match solver {
        "cpu" => (false, false),
        "mixed" => (true, false),
        "f32" => (true, true),
        _ => {
            return Err(format!(
                "The solver {solver} is unknown. Use cpu, mixed or f32."
            ));
        }
    };
    SOLVER.set(gpu);
    F32_SOLVER.set(f32_solver);
    Ok(())
}

fn available() -> bool {
    GPU.with_borrow(|gpu| {
        gpu.as_ref()
            .is_some_and(|gpu| !gpu.lost.load(Ordering::Relaxed))
    })
}

/// Starts the report of a solve with the element tangents on `tangent`: "cpu", "f32" or "mixed".
pub fn start_report(tangent: &'static str) {
    FAILURE.set(false);
    let solver = match (SOLVER.get(), F32_SOLVER.get() && tangent == "f32") {
        (false, _) => "cpu",
        (true, false) => "mixed",
        (true, true) => "f32",
    };
    REPORT.set(if (tangent != "cpu" || solver != "cpu") && !available() {
        Report {
            fallback: Some(NO_GPU),
            ..Report::CPU
        }
    } else {
        Report {
            tangent,
            solver,
            fallback: None,
        }
    });
}

/// Records that the variant changed. Without `reason`, the change is part of the request, for
/// example the linear solve that has no element tangents.
pub fn fall_back(
    tangent: Option<&'static str>,
    solver: Option<&'static str>,
    reason: Option<&'static str>,
) {
    let mut report = REPORT.get();
    report.tangent = tangent.unwrap_or(report.tangent);
    report.solver = solver.unwrap_or(report.solver);
    if report.solver == "f32" && report.tangent != "f32" {
        report.solver = "mixed";
    }
    report.fallback = reason.or(report.fallback);
    REPORT.set(report);
}

/// Sets the report back, for example after a step that also fails with the next variant. The
/// failure is then not a GPU failure.
pub fn restore(report: Report) {
    REPORT.set(report);
}

/// The variants of the last solve.
pub fn report() -> Report {
    REPORT.get()
}

/// The report as JSON: `{"tangent": "...", "solver": "...", "fallback": null | "..."}`.
pub fn report_json() -> String {
    let report = REPORT.get();
    let fallback = report
        .fallback
        .map_or("null".to_string(), |reason| format!("\"{reason}\""));
    format!(
        "{{\"tangent\":\"{}\",\"solver\":\"{}\",\"fallback\":{fallback}}}",
        report.tangent, report.solver
    )
}

/// Records a GPU failure of the calling thread and returns `error`.
pub fn fail(error: String) -> String {
    FAILURE.set(true);
    error
}

/// True if a GPU failure occurred since the last call. A failed step can run again on the next
/// variant.
pub fn take_failure() -> bool {
    FAILURE.replace(false)
}

/// Goes to the next variant after a GPU failure: from the f32 solver to the mixed solver, else to
/// the CPU. Returns true for the mixed solver.
pub fn degrade(f32_solver: bool) -> bool {
    if f32_solver && available() {
        fall_back(None, Some("mixed"), Some(RETRY_MIXED));
        return true;
    }
    SOLVER.set(false);
    fall_back(Some("cpu"), Some("cpu"), Some(RETRY_CPU));
    false
}

/// An out-of-memory and a validation error scope on the GPU of the calling thread.
pub struct Scope(Option<(wgpu::ErrorScopeGuard, wgpu::ErrorScopeGuard)>);

/// Pushes a [`Scope`] if `on` and the GPU is open.
pub fn scope(on: bool) -> Scope {
    Scope(GPU.with_borrow(|gpu| {
        let device = &gpu.as_ref().filter(|_| on)?.device;
        let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        Some((
            device.push_error_scope(wgpu::ErrorFilter::Validation),
            memory,
        ))
    }))
}

impl Scope {
    /// Pops the scopes. A captured error is a GPU failure.
    pub async fn check(self) -> Result<(), String> {
        let Some((validation, memory)) = self.0 else {
            return Ok(());
        };
        let validation = validation.pop();
        let memory = memory.pop();
        match [validation.await, memory.await]
            .into_iter()
            .flatten()
            .next()
        {
            Some(error) => Err(fail(error.to_string())),
            None => Ok(()),
        }
    }
}

/// True if [`select`] selected the GPU and the GPU is open.
pub fn solver() -> bool {
    SOLVER.get() && available()
}

/// Selects the f32 V-cycle on the GPU for the linear solves of the calling thread.
pub fn set_solver(gpu: bool) {
    SOLVER.set(gpu);
}

/// With [`set_solver`], selects the matrix assembly and the full linear solve on the GPU in f32
/// for the f32 tangent variant.
pub fn set_f32_solver(f32_solver: bool) {
    F32_SOLVER.set(f32_solver);
}

/// True if [`set_f32_solver`] and [`solver`] are true.
pub fn f32_solver() -> bool {
    F32_SOLVER.get() && solver()
}

/// Closes the GPU of the calling thread. A native thread that ends with an open device can stop
/// the exit of the process.
pub fn close() {
    solve::LEVEL.set(None);
    GPU.set(None);
}

/// Opens the high-performance adapter and returns its name. The buffer size limits are those of
/// the adapter, so that the matrix of a large mesh fits in one binding. Compiles all pipelines, so
/// that the first solve has no shader compile time.
pub async fn init() -> Result<String, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::PRIMARY,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await
        .map_err(|error| error.to_string())?;
    let limits = adapter.limits();
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits {
                max_storage_buffer_binding_size: limits.max_storage_buffer_binding_size,
                max_buffer_size: limits.max_buffer_size,
                ..Default::default()
            },
            ..Default::default()
        })
        .await
        .map_err(|error| error.to_string())?;
    let info = adapter.get_info();
    let lost = Arc::new(AtomicBool::new(false));
    let flag = lost.clone();
    device.set_device_lost_callback(move |_, _| flag.store(true, Ordering::Relaxed));
    let gpu = Rc::new(Gpu {
        device,
        queue,
        solve: OnceCell::new(),
        tangent: RefCell::new(HashMap::new()),
        lost,
    });
    GPU.set(Some(gpu.clone()));
    phase_async("gpu warm-up", warm_up(&gpu)).await?;
    let text = format!("{} ({:?}, {})", info.name, info.backend, info.driver);
    Ok(text.replace(", )", ")").trim_start().to_string())
}

async fn warm_up(gpu: &Gpu) -> Result<(), String> {
    gpu.solve.get_or_init(|| solve::Kernels::new(&gpu.device));
    for (n, q) in [
        (10, TET10_POINTS.len()),
        (15, PENTA15_POINTS.len()),
        (13, PYRA13_POINTS.len()),
    ] {
        for symmetric in [true, false] {
            for mixed in [false, true] {
                let source = tangent_source(n, q, symmetric, mixed);
                gpu.pipeline(&source, "main");
                if !mixed {
                    gpu.pipeline(&source, "scatter");
                }
            }
        }
    }
    let probe = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 16,
        usage: wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    wait(gpu, map_read([probe.slice(..)])).await
}

fn tangent_source(n: usize, q: usize, symmetric: bool, mixed: bool) -> String {
    let dofs = 3 * n;
    let size = if symmetric {
        dofs * (dofs + 1) / 2
    } else {
        dofs * dofs
    };
    format!(
        "const N: u32 = {n}u;\nconst Q: u32 = {q}u;\nconst D: u32 = {dofs}u;\nconst DD: u32 = {size}u;\nconst K: u32 = {}u;\nconst SYMMETRIC: bool = {symmetric};\n{TANGENT}\n{}\n{SCATTER}",
        size.div_ceil(64),
        if mixed { MIXED } else { MATERIAL },
    )
}

struct Batch {
    start: usize,
    count: usize,
    bind_group: wgpu::BindGroup,
    output: wgpu::Buffer,
    readback: wgpu::Buffer,
    /// The plastic history (variant f32) or the quadrature point data (variant mixed).
    input: wgpu::Buffer,
}

struct Kernel {
    source: String,
    pipeline: wgpu::ComputePipeline,
    points: usize,
    dofs: usize,
    /// The number of stored entries of one element matrix.
    size: usize,
    batches: Vec<Batch>,
    host: Vec<f32>,
    /// The `scatter` pipeline and the bind group and workgroup counts of each color of each batch.
    scatter: Option<Scatter>,
}

type Scatter = (wgpu::ComputePipeline, Vec<(wgpu::BindGroup, [u32; 2])>);

/// The f32 BSR matrix of the `scatter` kernels and their buffers.
struct Matrix {
    values: wgpu::Buffer,
    buffers: Vec<wgpu::Buffer>,
}

struct Mapping {
    left: usize,
    error: Option<String>,
    waker: Option<Waker>,
}

struct Readback(Arc<Mutex<Mapping>>);

impl Future for Readback {
    type Output = Result<(), String>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut mapping = self.0.lock().expect("the readback lock is not poisoned");
        if let Some(error) = mapping.error.take() {
            return Poll::Ready(Err(error));
        }
        if mapping.left == 0 {
            return Poll::Ready(Ok(()));
        }
        mapping.waker = Some(context.waker().clone());
        Poll::Pending
    }
}

/// Maps the slices for reading. The future is ready when all are mapped.
fn map_read<'a>(slices: impl IntoIterator<Item = wgpu::BufferSlice<'a>>) -> Readback {
    let slices: Vec<_> = slices.into_iter().collect();
    let mapping = Arc::new(Mutex::new(Mapping {
        left: slices.len(),
        error: None,
        waker: None,
    }));
    for slice in slices {
        let mapping = mapping.clone();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let mut mapping = mapping.lock().expect("the readback lock is not poisoned");
            mapping.left -= 1;
            if let Err(error) = result {
                mapping.error = Some(error.to_string());
            }
            if let Some(waker) = mapping.waker.take() {
                waker.wake();
            }
        });
    }
    Readback(mapping)
}

/// Waits for a [`map_read`]. Natively this blocks. In the browser it waits for the buffer mapping.
/// An error is a GPU failure.
async fn wait(gpu: &Gpu, pending: Readback) -> Result<(), String> {
    #[cfg(test)]
    match test::FAILED_WAITS.get() {
        (0, 0) => {}
        (0, count) => {
            test::FAILED_WAITS.set((0, count - 1));
            return Err(fail("The test failed the readback.".to_string()));
        }
        (skip, count) => test::FAILED_WAITS.set((skip - 1, count)),
    }
    #[cfg(not(target_arch = "wasm32"))]
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|error| fail(error.to_string()))?;
    pending.await.map_err(fail)?;
    if gpu.lost.load(Ordering::Relaxed) {
        return Err(fail("The GPU device was lost.".to_string()));
    }
    Ok(())
}

/// The GPU buffers of one mesh: the constant shape gradients and connectivity, and the data that
/// changes per Newton iteration. Kernel 0 is for TET10, 1 for PENTA15 and 2 for PYRA13.
pub struct GpuTangent {
    gpu: Rc<Gpu>,
    mixed: bool,
    history: bool,
    symmetric: bool,
    displacement: wgpu::Buffer,
    kernels: [Option<Kernel>; 3],
    pending: Option<Readback>,
    matrix: Option<Matrix>,
}

impl Drop for GpuTangent {
    fn drop(&mut self) {
        if let Some(matrix) = &self.matrix {
            matrix.values.destroy();
            for buffer in &matrix.buffers {
                buffer.destroy();
            }
        }
    }
}

/// The matrix block of each node pair of each cell.
fn targets<const N: usize>(cells: &[[u32; N]], matrix: &BsrMatrix) -> Vec<u32> {
    let mut targets = Vec::with_capacity(N * N * cells.len());
    for cell in cells {
        for &row in cell {
            let start = matrix.row_offsets[row as usize];
            let end = matrix.row_offsets[row as usize + 1];
            for &column in cell {
                let offset = matrix.columns[start..end]
                    .binary_search(&(column as usize))
                    .expect("the matrix pattern has each cell node pair");
                targets.push((start + offset) as u32);
            }
        }
    }
    targets
}

impl GpuTangent {
    /// `params` holds the material kind, the raw and core D matrices and the raw and core laws in
    /// the layout of `tangent.wgsl`. `mixed` selects the variant that reads the material tangents
    /// from the CPU.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        nodes: &[Point],
        tets: &[[u32; 10]],
        prisms: &[[u32; 15]],
        pyramids: &[[u32; 13]],
        raw_cells: &[bool],
        params: &[f32; 81],
        plasticity: bool,
        mixed: bool,
    ) -> Result<Self, String> {
        let gpu = GPU
            .with_borrow(Clone::clone)
            .filter(|gpu| !gpu.lost.load(Ordering::Relaxed))
            .ok_or("Initialize the GPU first.")?;
        let device = &gpu.device;
        let limit = gpu.limit();
        let displacement_size = (12 * nodes.len()).max(16) as u64;
        if displacement_size > limit {
            return Err("The mesh has too many nodes for the GPU buffer limit.".to_string());
        }
        let displacement = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: displacement_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let symmetric = params[0] != 4.0;
        let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(params),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let setup = Setup {
            gpu: &gpu,
            limit,
            params: &params,
            displacement: &displacement,
            input: if mixed {
                POINT
            } else if plasticity {
                HISTORY
            } else {
                0
            },
            mixed,
            symmetric,
        };
        let kernels = phase("gpu upload", || {
            [
                setup.kernel(
                    nodes,
                    tets,
                    |index| crate::fem::is_raw(raw_cells, index),
                    &TET10_POINTS,
                    &TET10_WEIGHTS,
                    tet10_gradients,
                ),
                setup.kernel(
                    nodes,
                    prisms,
                    |index| crate::fem::is_raw(raw_cells, tets.len() + index),
                    &PENTA15_POINTS,
                    &PENTA15_WEIGHTS,
                    penta15_gradients,
                ),
                setup.kernel(
                    nodes,
                    pyramids,
                    |index| crate::fem::is_raw(raw_cells, tets.len() + prisms.len() + index),
                    &PYRA13_POINTS,
                    &PYRA13_WEIGHTS,
                    pyra13_gradients,
                ),
            ]
        });
        Ok(Self {
            gpu: gpu.clone(),
            mixed,
            history: plasticity && !mixed,
            symmetric,
            displacement,
            kernels,
            pending: None,
            matrix: None,
        })
    }

    /// Variant f32: makes [`Self::submit`] add the element tangents into an f32 BSR matrix with
    /// the pattern of `matrix` on the GPU. `colors` holds the colors of the elements of each
    /// kernel.
    pub fn scatter_into(
        &mut self,
        matrix: &BsrMatrix,
        tets: &[[u32; 10]],
        prisms: &[[u32; 15]],
        pyramids: &[[u32; 13]],
        colors: &[Vec<Vec<u32>>; 3],
    ) -> Result<(), String> {
        const SLOT: usize = 256;
        let device = &self.gpu.device;
        let limits = device.limits();
        let limit = self.gpu.limit();
        if 36 * matrix.columns.len() as u64 > limit || matrix.columns.len() > u32::MAX as usize {
            return Err("The matrix is too large for the GPU buffer limit.".to_string());
        }
        let values = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (36 * matrix.columns.len()).max(16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut buffers = Vec::new();
        let all_targets = phase("gpu upload", || {
            [
                targets(tets, matrix),
                targets(prisms, matrix),
                targets(pyramids, matrix),
            ]
        });
        let max_groups = limits.max_compute_workgroups_per_dimension as usize;
        for ((kernel, targets), colors) in self.kernels.iter_mut().zip(all_targets).zip(colors) {
            let Some(kernel) = kernel else { continue };
            let pipeline = self.gpu.pipeline(&kernel.source, "scatter");
            let layout = pipeline.get_bind_group_layout(0);
            let pairs = (kernel.dofs / 3).pow(2);
            let mut bind_groups = Vec::new();
            for batch in &kernel.batches {
                let range = batch.start as u32..(batch.start + batch.count) as u32;
                let mut order = Vec::with_capacity(batch.count);
                let mut ranges = Vec::new();
                for color in colors {
                    let first = order.len();
                    order.extend(
                        color
                            .iter()
                            .filter(|element| range.contains(element))
                            .map(|element| element - range.start),
                    );
                    if order.len() > first {
                        ranges.push([first as u32, (order.len() - first) as u32, 0, 0]);
                    }
                }
                let storage = |contents: &[u8]| {
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: None,
                        contents,
                        usage: wgpu::BufferUsages::STORAGE,
                    })
                };
                let order = storage(bytemuck::cast_slice(&order));
                let batch_targets = storage(bytemuck::cast_slice(
                    &targets[pairs * batch.start..pairs * (batch.start + batch.count)],
                ));
                let mut slots = vec![0_u32; SLOT / 4 * ranges.len()];
                for (slot, range) in slots.chunks_mut(SLOT / 4).zip(&ranges) {
                    slot[..4].copy_from_slice(range);
                }
                let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: None,
                    contents: bytemuck::cast_slice(&slots),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                for (index, range) in ranges.iter().enumerate() {
                    let groups = (pairs * range[1] as usize).div_ceil(64);
                    let x = groups.min(max_groups);
                    let y = groups.div_ceil(x);
                    if y > max_groups {
                        return Err("The mesh has too many elements for the GPU.".to_string());
                    }
                    let entries = [
                        (2, batch.output.as_entire_binding()),
                        (6, order.as_entire_binding()),
                        (7, batch_targets.as_entire_binding()),
                        (8, values.as_entire_binding()),
                        (
                            9,
                            wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &uniform,
                                offset: (SLOT * index) as u64,
                                size: wgpu::BufferSize::new(16),
                            }),
                        ),
                    ]
                    .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource });
                    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: None,
                        layout: &layout,
                        entries: &entries,
                    });
                    bind_groups.push((bind_group, [x as u32, y as u32]));
                }
                buffers.extend([order, batch_targets, uniform]);
            }
            kernel.scatter = Some((pipeline, bind_groups));
        }
        if let Some(old) = self.matrix.replace(Matrix { values, buffers }) {
            old.values.destroy();
            for buffer in old.buffers {
                buffer.destroy();
            }
        }
        Ok(())
    }

    /// The f32 BSR matrix of [`Self::scatter_into`].
    pub fn matrix(&self) -> Option<&wgpu::Buffer> {
        self.matrix.as_ref().map(|matrix| &matrix.values)
    }

    pub fn mixed(&self) -> bool {
        self.mixed
    }

    /// Variant f32: the nodal displacement of the Newton iterate.
    pub fn upload_displacement(&self, displacement: &[f64]) {
        phase("gpu upload", || {
            let values: Vec<f32> = displacement.iter().map(|&value| value as f32).collect();
            self.gpu
                .queue
                .write_buffer(&self.displacement, 0, bytemuck::cast_slice(&values));
        });
    }

    /// Variant f32 with plasticity: the committed plastic state of the load step.
    pub fn upload_history(
        &self,
        tets: &[[MaterialHistory; 4]],
        prisms: &[[MaterialHistory; 9]],
        pyramids: &[[MaterialHistory; 36]],
    ) {
        if !self.history {
            return;
        }
        phase("gpu upload", || {
            let histories = [
                tets.as_flattened(),
                prisms.as_flattened(),
                pyramids.as_flattened(),
            ];
            for (kernel, history) in self.kernels.iter().zip(histories) {
                self.upload(kernel, history, |history, values| {
                    values.extend(tensor_voigt(history.plastic_strain).map(|v| v as f32));
                    values.extend(tensor_voigt(history.plastic_inverse_c).map(|v| v as f32));
                    values.push(history.equivalent_plastic_strain as f32);
                });
            }
        });
    }

    /// Variant mixed: the material tangent, the deformation gradient and the second
    /// Piola-Kirchhoff stress of each quadrature point of the elements of `kernel`.
    pub fn upload_points<const Q: usize, const D: usize>(
        &self,
        kernel: usize,
        elements: &[SolidNonlinear<Q, D, [[[f32; 6]; 6]; Q]>],
    ) {
        phase("gpu upload", || {
            let points: Vec<_> = elements
                .iter()
                .flat_map(|element| element.tangent.iter().zip(&element.quadrature))
                .collect();
            self.upload(&self.kernels[kernel], &points, |(c, state), values| {
                values.extend(c.as_flattened());
                values.extend(
                    state
                        .deformation_gradient
                        .as_flattened()
                        .iter()
                        .map(|&v| v as f32),
                );
                values.extend(tensor_voigt(state.second_piola).map(|v| v as f32));
            });
        });
    }

    fn upload<T>(&self, kernel: &Option<Kernel>, points: &[T], pack: impl Fn(&T, &mut Vec<f32>)) {
        let Some(kernel) = kernel else { return };
        let mut values = Vec::new();
        for batch in &kernel.batches {
            values.clear();
            for point in
                &points[kernel.points * batch.start..kernel.points * (batch.start + batch.count)]
            {
                pack(point, &mut values);
            }
            self.gpu
                .queue
                .write_buffer(&batch.input, 0, bytemuck::cast_slice(&values));
        }
    }

    /// Starts the tangent kernels and the copies to the readback buffers. With `matrix`, the
    /// tangents go into the matrix of [`Self::scatter_into`] and there is no readback.
    pub fn submit(&mut self, matrix: bool) {
        phase("gpu dispatch", || {
            let batches = || {
                self.kernels
                    .iter()
                    .flatten()
                    .flat_map(|kernel| &kernel.batches)
            };
            let target = self.matrix.as_ref().filter(|_| matrix);
            let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
            if let Some(target) = target {
                encoder.clear_buffer(&target.values, 0, None);
            }
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                for kernel in self.kernels.iter().flatten() {
                    pass.set_pipeline(&kernel.pipeline);
                    for batch in &kernel.batches {
                        pass.set_bind_group(0, &batch.bind_group, &[]);
                        pass.dispatch_workgroups(batch.count as u32, 1, 1);
                    }
                    if target.is_none() {
                        continue;
                    }
                    let Some((pipeline, bind_groups)) = &kernel.scatter else {
                        continue;
                    };
                    pass.set_pipeline(pipeline);
                    for (bind_group, [x, y]) in bind_groups {
                        pass.set_bind_group(0, bind_group, &[]);
                        pass.dispatch_workgroups(*x, *y, 1);
                    }
                }
            }
            if target.is_some() {
                self.gpu.queue.submit([encoder.finish()]);
                return;
            }
            for batch in batches() {
                batch.readback.unmap();
                encoder.copy_buffer_to_buffer(&batch.output, 0, &batch.readback, 0, None);
            }
            self.gpu.queue.submit([encoder.finish()]);
            self.pending = Some(map_read(batches().map(|batch| batch.readback.slice(..))));
        });
    }

    /// Waits for the kernels of the last [`Self::submit`] and copies the element matrices to the
    /// host. Natively this blocks. In the browser it waits for the buffer mapping.
    pub async fn read(&mut self) -> Result<(), String> {
        let pending = self.pending.take().ok_or("Submit the kernels first.")?;
        phase_async("gpu readback", async {
            wait(&self.gpu, pending).await?;
            for kernel in self.kernels.iter_mut().flatten() {
                for batch in &kernel.batches {
                    let range =
                        kernel.size * batch.start..kernel.size * (batch.start + batch.count);
                    {
                        let view = batch
                            .readback
                            .slice(..)
                            .get_mapped_range()
                            .map_err(|error| error.to_string())?;
                        let host: &mut [u8] = bytemuck::cast_slice_mut(&mut kernel.host[range]);
                        // Dereferencing the view on the web first copies the data to a new vector.
                        #[cfg(target_arch = "wasm32")]
                        view.as_uint8array().copy_to(host);
                        #[cfg(not(target_arch = "wasm32"))]
                        host.copy_from_slice(&view);
                    }
                    batch.readback.unmap();
                }
            }
            Ok(())
        })
        .await
    }

    /// Entry (`index`, `row`, `column`): the element matrices of `kernel` from the last
    /// [`Self::read`]. A symmetric matrix holds only the upper triangle, column by column.
    pub fn tangent(&self, kernel: usize) -> impl Fn(usize, usize, usize) -> f32 + Sync + '_ {
        let (host, dofs, size) = self.kernels[kernel]
            .as_ref()
            .map_or((&[][..], 0, 0), |kernel| {
                (&kernel.host[..], kernel.dofs, kernel.size)
            });
        let symmetric = self.symmetric;
        move |index, row, column| {
            let offset = if symmetric {
                let (row, column) = (row.min(column), row.max(column));
                column * (column + 1) / 2 + row
            } else {
                dofs * row + column
            };
            host[size * index + offset]
        }
    }
}

struct Setup<'a> {
    gpu: &'a Gpu,
    limit: u64,
    params: &'a wgpu::Buffer,
    displacement: &'a wgpu::Buffer,
    input: usize,
    mixed: bool,
    symmetric: bool,
}

impl Setup<'_> {
    fn kernel<const N: usize, const Q: usize>(
        &self,
        nodes: &[Point],
        cells: &[[u32; N]],
        raw: impl Fn(usize) -> bool,
        points: &[[f64; 3]; Q],
        weights: &[f64; Q],
        gradients: Gradients<N>,
    ) -> Option<Kernel> {
        if cells.is_empty() {
            return None;
        }
        let device = &self.gpu.device;
        let dofs = 3 * N;
        let size = if self.symmetric {
            dofs * (dofs + 1) / 2
        } else {
            dofs * dofs
        };
        let point = 3 * N + 1;
        let element = [size, Q * point, Q * self.input, N + 1]
            .into_iter()
            .max()
            .expect("the size list is not empty");
        let batch = (self.limit / (4 * element) as u64).clamp(1, 65_535) as usize;
        let source = tangent_source(N, Q, self.symmetric, self.mixed);
        let pipeline = self.gpu.pipeline(&source, "main");
        let layout = pipeline.get_bind_group_layout(0);
        let storage = |contents: &[u8]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents,
                usage: wgpu::BufferUsages::STORAGE,
            })
        };
        let buffer = |values: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (4 * values).max(16) as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        let batches = (0..cells.len())
            .step_by(batch)
            .map(|start| {
                let count = batch.min(cells.len() - start);
                let cells = &cells[start..start + count];
                let mut geometry = Vec::with_capacity(count * Q * point);
                for cell in cells {
                    let reference = cell.map(|node| nodes[node as usize]);
                    for (&natural, &weight) in points.iter().zip(weights) {
                        let (gradients, det_j) = gradients(&reference, natural);
                        geometry.extend(gradients.as_flattened().iter().map(|&v| v as f32));
                        geometry.push((det_j * weight) as f32);
                    }
                }
                let geometry = storage(bytemuck::cast_slice(&geometry));
                let output = buffer(
                    count * size,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                );
                let readback = buffer(
                    count * size,
                    wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                );
                let input = buffer(
                    count * Q * self.input,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                );
                let elements: Vec<u32> = cells
                    .iter()
                    .enumerate()
                    .flat_map(|(index, cell)| {
                        cell.iter().copied().chain([raw(start + index).into()])
                    })
                    .collect();
                let elements = storage(bytemuck::cast_slice(&elements));
                let mut entries = vec![self.params, &geometry, &output];
                if self.mixed {
                    entries.push(&input);
                } else {
                    entries.extend([&elements, self.displacement, &input]);
                }
                let entries: Vec<_> = entries
                    .into_iter()
                    .enumerate()
                    .map(|(binding, buffer)| wgpu::BindGroupEntry {
                        binding: binding as u32,
                        resource: buffer.as_entire_binding(),
                    })
                    .collect();
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &layout,
                    entries: &entries,
                });
                Batch {
                    start,
                    count,
                    bind_group,
                    output,
                    readback,
                    input,
                }
            })
            .collect();
        Some(Kernel {
            source,
            pipeline,
            points: Q,
            dofs,
            size,
            batches,
            host: vec![0.0; cells.len() * size],
            scatter: None,
        })
    }
}
