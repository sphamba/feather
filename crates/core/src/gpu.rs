//! Element tangents of the nonlinear assembly on the GPU.
//!
//! The wgpu objects are not `Send` on the web. They stay in a thread-local value of the thread that
//! calls [`init`] and never go into the thread pool.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use wgpu::util::DeviceExt;

use crate::fem::element::tet10_gradients;
use crate::fem::material::MaterialHistory;
use crate::fem::nonlinear::{Gradients, SolidNonlinear, tensor_voigt};
use crate::fem::prism::penta15_gradients;
use crate::fem::pyramid::pyra13_gradients;
use crate::fem::quadrature::{
    PENTA15_POINTS, PENTA15_WEIGHTS, PYRA13_POINTS, PYRA13_WEIGHTS, TET10_POINTS, TET10_WEIGHTS,
};
use crate::mesh::Point;
use crate::par::{phase, phase_async};

const TANGENT: &str = include_str!("gpu/tangent.wgsl");
const MATERIAL: &str = include_str!("gpu/material.wgsl");
const MIXED: &str = include_str!("gpu/mixed.wgsl");
const HISTORY: usize = 13;
const POINT: usize = 51;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

thread_local! {
    static GPU: RefCell<Option<Rc<Gpu>>> = const { RefCell::new(None) };
}

/// Closes the GPU of the calling thread. A native thread that ends with an open device can stop
/// the exit of the process.
pub fn close() {
    GPU.set(None);
}

/// Opens the high-performance adapter with the default limits and returns its name.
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
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .map_err(|error| error.to_string())?;
    let info = adapter.get_info();
    GPU.set(Some(Rc::new(Gpu { device, queue })));
    let text = format!("{} ({:?}, {})", info.name, info.backend, info.driver);
    Ok(text.replace(", )", ")").trim_start().to_string())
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
    pipeline: wgpu::ComputePipeline,
    points: usize,
    size: usize,
    batches: Vec<Batch>,
    host: Vec<f32>,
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
        let mut mapping = self.0.lock().unwrap();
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

/// The GPU buffers of one mesh: the constant shape gradients and connectivity, and the data that
/// changes per Newton iteration. Kernel 0 is for TET10, 1 for PENTA15 and 2 for PYRA13.
pub struct GpuTangent {
    gpu: Rc<Gpu>,
    mixed: bool,
    history: bool,
    displacement: wgpu::Buffer,
    kernels: [Option<Kernel>; 3],
    pending: Option<Readback>,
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
        raw_tets: &[bool],
        params: &[f32; 81],
        plasticity: bool,
        mixed: bool,
    ) -> Result<Self, String> {
        let gpu = GPU
            .with_borrow(Clone::clone)
            .ok_or("Initialize the GPU first.")?;
        let device = &gpu.device;
        let limits = device.limits();
        let limit = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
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
        };
        let kernels = phase("gpu upload", || {
            [
                setup.kernel(
                    nodes,
                    tets,
                    |index| raw_tets[index],
                    &TET10_POINTS,
                    &TET10_WEIGHTS,
                    tet10_gradients,
                ),
                setup.kernel(
                    nodes,
                    prisms,
                    |_| true,
                    &PENTA15_POINTS,
                    &PENTA15_WEIGHTS,
                    penta15_gradients,
                ),
                setup.kernel(
                    nodes,
                    pyramids,
                    |_| true,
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
            displacement,
            kernels,
            pending: None,
        })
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
                self.upload(kernel, history, |history| {
                    let mut values = Vec::with_capacity(HISTORY);
                    values.extend(tensor_voigt(history.plastic_strain));
                    values.extend(tensor_voigt(history.plastic_inverse_c));
                    values.push(history.equivalent_plastic_strain);
                    values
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
            self.upload(&self.kernels[kernel], &points, |(c, state)| {
                let mut values: Vec<f64> = c.as_flattened().iter().map(|&v| v.into()).collect();
                values.extend(state.deformation_gradient.as_flattened());
                values.extend(tensor_voigt(state.second_piola));
                values
            });
        });
    }

    fn upload<T>(&self, kernel: &Option<Kernel>, points: &[T], pack: impl Fn(&T) -> Vec<f64>) {
        let Some(kernel) = kernel else { return };
        for batch in &kernel.batches {
            let values: Vec<f32> = points
                [kernel.points * batch.start..kernel.points * (batch.start + batch.count)]
                .iter()
                .flat_map(&pack)
                .map(|value| value as f32)
                .collect();
            self.gpu
                .queue
                .write_buffer(&batch.input, 0, bytemuck::cast_slice(&values));
        }
    }

    /// Starts the tangent kernels and the copies to the readback buffers.
    pub fn submit(&mut self) {
        phase("gpu dispatch", || {
            let batches = || {
                self.kernels
                    .iter()
                    .flatten()
                    .flat_map(|kernel| &kernel.batches)
            };
            let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                for kernel in self.kernels.iter().flatten() {
                    pass.set_pipeline(&kernel.pipeline);
                    for batch in &kernel.batches {
                        pass.set_bind_group(0, &batch.bind_group, &[]);
                        pass.dispatch_workgroups(batch.count as u32, 1, 1);
                    }
                }
            }
            for batch in batches() {
                encoder.copy_buffer_to_buffer(&batch.output, 0, &batch.readback, 0, None);
            }
            self.gpu.queue.submit([encoder.finish()]);
            let mapping = Arc::new(Mutex::new(Mapping {
                left: batches().count(),
                error: None,
                waker: None,
            }));
            for batch in batches() {
                let mapping = mapping.clone();
                batch
                    .readback
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |result| {
                        let mut mapping = mapping.lock().unwrap();
                        mapping.left -= 1;
                        if let Err(error) = result {
                            mapping.error = Some(error.to_string());
                        }
                        if let Some(waker) = mapping.waker.take() {
                            waker.wake();
                        }
                    });
            }
            self.pending = Some(Readback(mapping));
        });
    }

    /// Waits for the kernels of the last [`Self::submit`] and copies the element matrices to the
    /// host. Natively this blocks. In the browser it waits for the buffer mapping.
    pub async fn read(&mut self) -> Result<(), String> {
        let pending = self.pending.take().ok_or("Submit the kernels first.")?;
        phase_async("gpu readback", async {
            #[cfg(not(target_arch = "wasm32"))]
            self.gpu
                .device
                .poll(wgpu::PollType::wait_indefinitely())
                .map_err(|error| error.to_string())?;
            pending.await?;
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
                        kernel.host[range].copy_from_slice(bytemuck::cast_slice(&view));
                    }
                    batch.readback.unmap();
                }
            }
            Ok(())
        })
        .await
    }

    /// The row-major element matrices of `kernel` from the last [`Self::read`].
    pub fn tangent(&self, kernel: usize) -> &[f32] {
        self.kernels[kernel]
            .as_ref()
            .map_or(&[], |kernel| &kernel.host)
    }
}

struct Setup<'a> {
    gpu: &'a Gpu,
    limit: u64,
    params: &'a wgpu::Buffer,
    displacement: &'a wgpu::Buffer,
    input: usize,
    mixed: bool,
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
        let size = 9 * N * N;
        let point = 3 * N + 1;
        let element = [size, Q * point, Q * self.input, N + 1]
            .into_iter()
            .max()
            .unwrap();
        let batch = (self.limit / (4 * element) as u64).clamp(1, 65_535) as usize;
        let source = format!(
            "const N: u32 = {N}u;\nconst Q: u32 = {Q}u;\nconst D: u32 = {}u;\nconst K: u32 = {}u;\n{TANGENT}\n{}",
            3 * N,
            size.div_ceil(64),
            if self.mixed { MIXED } else { MATERIAL },
        );
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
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
            pipeline,
            points: Q,
            size,
            batches,
            host: vec![0.0; cells.len() * size],
        })
    }
}
