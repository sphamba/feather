# GPU

The core can compute the element tangents of the nonlinear assembly on the GPU with wgpu. The browser uses only WebGPU. The native tests use Vulkan, Metal or DX12. The app does not show the option yet.

## Build

The Cargo feature `gpu` is off by default. It adds `wgpu`, `bytemuck` and `wasm-bindgen-futures`.

| Build                      | Command                                                                |
| -------------------------- | ---------------------------------------------------------------------- |
| `pkg` with the GPU         | `wasm-pack build crates/core --target web --no-pack -- --features gpu` |
| `pkg-threads` with the GPU | `FEATURES=gpu bash scripts/build-threads.sh`                           |
| Native check               | `cargo clippy --all-targets --features gpu -- -D warnings`             |

A build without the feature has no `initGpu` and no `solveAsync`. The worker then returns "This build has no GPU support.".

## API

| Call                                   | Function                                                                                                                 |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `initGpu()` (`createCore().initGpu()`) | Opens the adapter and the device with the default limits in the calling thread. Returns the adapter name                 |
| `Part.solveAsync(..., tangent)`        | The arguments of `solve`, then `"cpu"`, `"f32"` or `"mixed"`. Returns a `SolveOutput` with `takePart` and `takeSolution` |
| `SolveInput.tangent`                   | The same option through the worker. Without it, or with `"cpu"`, the worker calls the synchronous `solve`                |

The device stays in a thread-local of the worker thread (`src/gpu.rs`). The rayon threads do not use it. The browser maps the readback buffers only through the event loop, thus the Newton solve is async (`solve_nonlinear_device`). The synchronous calls run the same future with `par::block_on`. `solveAsync` takes the part during the solve and gives it back in `SolveOutput`.

The browser hides the adapter name, thus `initGpu` returns only `(BrowserWebGpu)` there.

## Variants

| Variant | CPU (f64)                                                                                                     | GPU (f32)                                                                                                                                                                          |
| ------- | ------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cpu`   | All                                                                                                           | Nothing                                                                                                                                                                            |
| `f32`   | Internal force, residual, material update, plastic state, scatter                                             | Full element tangent from the displacement and the committed plastic state: material tangent (elastic, J2 return map, neo-Hookean, multiplicative), B^T C B and the geometric term |
| `mixed` | Internal force, residual, material update and material tangent C per quadrature point, plastic state, scatter | B^T C B and the geometric term from C, F and S of each quadrature point                                                                                                            |

All element types of the nonlinear assembly run on the GPU: TET10, PENTA15 and PYRA13. The kernels are `src/gpu/tangent.wgsl` (common), `src/gpu/material.wgsl` (`f32`) and `src/gpu/mixed.wgsl` (`mixed`). One workgroup of 64 invocations computes one element matrix.

Data flow:

- Once for each solve: node coordinates, connectivity, raw or core flag of each tetrahedron and the material parameters.
- Once for each load step (`f32` with plasticity): the committed plastic state.
- Once for each Newton iteration: the displacement (`f32`), or C, F and S of each quadrature point (`mixed`).
- The CPU reads back the f32 element matrices and adds them into the f64 BSR matrix with the same element colors as the CPU path. When the tangent is symmetric (all material kinds except the multiplicative plasticity), the GPU computes and returns only the upper triangle. This is the same rule as the CPU `add_btcb`.

In the `f32` variant, the CPU computes the internal force while the GPU computes the tangents. A large mesh uses more than one dispatch, so that no buffer is larger than the default `maxStorageBufferBindingSize` (128 MiB). The kernels use no subgroups and no f16.

`par::phase` records the phases `gpu upload`, `gpu dispatch` and `gpu readback`, also in Wasm. `gpu readback` is the wall time until the mapped data is available, thus it includes the wait for the GPU. The three phases are in the `assembly` phase. The [benchmark harness](../development/benchmarks.md#gpu-tangent) has the option `--tangent`.

A native thread that opens the device must call `gpu::close()` before it ends. An open device in a thread-local can stop the exit of the process.

## Tests

| Test                                                              | Check                                                                                                                                                                                                                                                                              |
| ----------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `gpu_element_matrices_match_the_cpu_for_each_element_and_physics` | Each element type, both variants, five physics options: large rotation elastic, neo-Hookean, small-strain plastic, Green-Lagrange plastic and multiplicative plastic. Relative difference to the f64 matrix below `1e-4` (`f32`) and `1e-5` (`mixed`). The internal force is equal |
| `gpu_nonlinear_solve_matches_the_cpu_solve`                       | Nonlinear solve of a TET10 bar with Green-Lagrange plasticity and with neo-Hookean material, both variants. Newton iterations within 2 of the CPU, displacement within `1e-4`                                                                                                      |

Run them with `cargo test --release --features gpu gpu_` in `crates/core`. Without an adapter they print a message and pass, thus CI does not need a GPU.

`crates/core/gpu-check/` is a browser check outside the app bundle. It loads a `pkg-gpu` package and solves a cube with `cpu`, `f32` and `mixed` in a Web Worker:

```sh
wasm-pack build crates/core --target web --no-pack --out-dir pkg-gpu -- --features gpu
cd crates/core && python3 -m http.server 8731
```

Open `http://127.0.0.1:8731/gpu-check/index.html`. The page shows the adapter and the iterations and maximum deformation of each variant. A headless Chromium needs `--enable-unsafe-webgpu --use-angle=vulkan --enable-features=Vulkan --disable-vulkan-surface` on Linux, and no forwarded X display.
