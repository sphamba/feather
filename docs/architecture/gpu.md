# GPU

The core can compute the element tangents of the nonlinear assembly and the V-cycle of the linear solves on the GPU with wgpu. The browser uses only WebGPU. The native tests use Vulkan, Metal or DX12. The app does not show the option yet.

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
| `initGpu()` (`createCore().initGpu()`) | Opens the adapter and the device in the calling thread. Returns the adapter name                                         |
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

## V-cycle

`gpu::set_solver(true)` selects the f32 V-cycle on the GPU for the linear solves of the calling thread. The benchmark harness has the option [`--solver`](../development/benchmarks.md#gpu-solver). The app does not use it yet. All solves with a symmetric matrix use it: case E, the Newton corrections and the linear contact solves. GMRES (nonsymmetric matrix) stays on the CPU.

| Part                                   | Device                                             |
| -------------------------------------- | -------------------------------------------------- |
| Outer PCG, residual, stop test         | CPU, f64                                           |
| Couplings (`Tied`)                     | CPU, f64. The coupling columns use the GPU V-cycle |
| Coarse matrix, Jacobi inverses         | CPU, f64. The CPU converts them to f32             |
| `lambda_max` (10 Lanczos steps)        | GPU, f32. The CPU adds the dot partials in f64     |
| Chebyshev smoother, residual, transfer | GPU, f32 (`src/gpu/solve.wgsl`)                    |
| Coarse CG                              | CPU, f64                                           |

Each V-cycle has two submits and two waits: the pre-smoothing, the residual and the restriction, then the read of the coarse right-hand side. After the coarse CG, the CPU writes the coarse solution, and the GPU does the prolongation and the post-smoothing. The CPU reads z back. The fine matrix, the projectors, the Jacobi blocks and the transfer lists are uploaded once for each preconditioner. The device has the buffer size limits of the adapter, so that the f32 matrix of a large mesh fits in one binding.

The outer PCG is flexible: `beta = z · (r - r_old) / (r_old · z_old)`. Thus a V-cycle that is not exactly the same linear operator at each iteration (f32 rounding, a coarse CG that stops on a tolerance) does not stop the convergence. The outer f64 PCG gives the requested tolerance, also `1e-8`. If a GPU operation fails, z is NaN and the PCG stops with the convergence error.

A new `GpuLevel` is made at each Newton iteration. Its drop destroys all its buffers. In the browser, the GPU memory of a buffer is otherwise released only when the JS garbage collector runs. A failed buffer allocation in WebGPU does not give an error to Rust. The readback then gives zeros, lambda is 0 and the load step is cut.

A native thread that opens the device must call `gpu::close()` before it ends. An open device in a thread-local can stop the exit of the process.

## Tests

| Test                                                              | Check                                                                                                                                                                                                                                                                              |
| ----------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `gpu_element_matrices_match_the_cpu_for_each_element_and_physics` | Each element type, both variants, five physics options: large rotation elastic, neo-Hookean, small-strain plastic, Green-Lagrange plastic and multiplicative plastic. Relative difference to the f64 matrix below `1e-4` (`f32`) and `1e-5` (`mixed`). The internal force is equal |
| `gpu_nonlinear_solve_matches_the_cpu_solve`                       | Nonlinear solve of a TET10 bar with Green-Lagrange plasticity and with neo-Hookean material, both variants. Newton iterations within 2 of the CPU, displacement within `1e-4`                                                                                                      |
| `gpu_v_cycle_matches_the_cpu_v_cycle`                             | One V-cycle on a TET10 with fixed and inclined projectors. Relative difference to the CPU V-cycle below `1e-5`                                                                                                                                                                     |
| `gpu_solver_check_values_match_the_cpu_solver` (`tests/bench.rs`) | Cases E, PL and PLC at 3.5k (TET10, PENTA15, PYRA13, couplings) with the GPU V-cycle. Check values within `1e-4` of the CPU                                                                                                                                                        |

`gpu_nonlinear_solve_matches_the_cpu_solve` also runs the `f32` tangent with the GPU V-cycle. Run them with `cargo test --release --features threads,gpu gpu_` in `crates/core`. Without an adapter they print a message and pass, thus CI does not need a GPU.

`crates/core/gpu-check/` is a browser check outside the app bundle. It loads a `pkg-gpu` package and solves a cube with `cpu`, `f32` and `mixed` in a Web Worker:

```sh
wasm-pack build crates/core --target web --no-pack --out-dir pkg-gpu -- --features gpu
cd crates/core && python3 -m http.server 8731
```

Open `http://127.0.0.1:8731/gpu-check/index.html`. The page shows the adapter and the iterations and maximum deformation of each variant. A headless Chromium needs `--enable-unsafe-webgpu --use-angle=vulkan --enable-features=Vulkan --disable-vulkan-surface` on Linux, and no forwarded X display.
