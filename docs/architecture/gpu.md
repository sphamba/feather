# GPU

The core can compute the element tangents of the nonlinear assembly and the V-cycle of the linear solves on the GPU with wgpu. The browser uses only WebGPU. The native tests use Vulkan, Metal or DX12. The Solve step has the option. Refer to [App](#app).

The mesh, the internal force, the stress recovery and the contact search stay on the CPU. There is no WebGL2 path and no double-single emulation. If WebGPU is not available, the Solve step disables the option and the CPU solves. The break-even points are measured on a desktop PC only, not on phones.

## Build

The Cargo feature `gpu` is off by default. It adds `wgpu`, `bytemuck` and `wasm-bindgen-futures`. `pnpm wasm` and `pnpm wasm:threads` build the app packages with the feature.

| Build                      | Command                                                                |
| -------------------------- | ---------------------------------------------------------------------- |
| `pkg` with the GPU         | `wasm-pack build crates/core --target web --no-pack -- --features gpu` |
| `pkg-threads` with the GPU | `FEATURES=gpu bash scripts/build-threads.sh`                           |
| Native check               | `cargo clippy --all-targets --features gpu -- -D warnings`             |

A build without the feature has no `initGpu` and no `solveAsync`. The worker then returns "This build has no GPU support.".

## API

| Call                                    | Function                                                                                                                                                                                       |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `initGpu()` (`createCore().initGpu()`)  | Opens the adapter and the device in the calling thread and compiles all pipelines (phase `gpu warm-up`). Returns the adapter name                                                              |
| `Part.solveAsync(..., tangent, solver)` | The arguments of `solve`, then the tangent `"cpu"`, `"f32"` or `"mixed"` and the solver `"cpu"`, `"mixed"` or `"f32"`. Returns a `SolveOutput` with `takePart`, `takeSolution` and `gpuReport` |
| `SolveOutput.gpuReport()`               | JSON `{"tangent": "...", "solver": "...", "fallback": null \| "..."}` with the variants that ran after the [fallbacks](#fallbacks)                                                             |
| `SolveInput.tangent`                    | The same option through the worker. Without it, or with `"cpu"`, the worker calls the synchronous `solve`                                                                                      |

The device stays in a thread-local of the worker thread (`src/gpu/mod.rs`). The rayon threads do not use it. The browser maps the readback buffers only through the event loop, thus the Newton solve is async (`solve_nonlinear_device`). The synchronous calls run the same future with `par::block_on`. `solveAsync` takes the part during the solve and gives it back in `SolveOutput`.

The browser hides the adapter name, thus `initGpu` returns only `(BrowserWebGpu)` there.

The `f32` solver needs the `f32` tangent. With another tangent, it is the `mixed` solver. The warm-up moves the shader compile time from the first solve into `initGpu`. In Chrome (PL 5k, 8 threads), `initGpu` takes 0.39 s instead of 0.15 s, and the first solve takes 0.48 s instead of 0.58 s.

## Variants

| Variant | CPU (f64)                                                                                                     | GPU (f32)                                                                                                                                                                          |
| ------- | ------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cpu`   | All                                                                                                           | Nothing                                                                                                                                                                            |
| `f32`   | Internal force, residual, material update, plastic state, scatter                                             | Full element tangent from the displacement and the committed plastic state: material tangent (elastic, J2 return map, neo-Hookean, multiplicative), B^T C B and the geometric term |
| `mixed` | Internal force, residual, material update and material tangent C per quadrature point, plastic state, scatter | B^T C B and the geometric term from C, F and S of each quadrature point                                                                                                            |

All element types of the nonlinear assembly run on the GPU: TET10, PENTA15 and PYRA13. The kernels are `src/gpu/shaders/tangent.wgsl` (common), `src/gpu/shaders/material.wgsl` (`f32`) and `src/gpu/shaders/mixed.wgsl` (`mixed`). One workgroup of 64 invocations computes one element matrix.

Data flow:

- Once for each solve: node coordinates, connectivity, raw or core flag of each tetrahedron and the material parameters.
- Once for each load step (`f32` with plasticity): the committed plastic state.
- Once for each Newton iteration: the displacement (`f32`), or C, F and S of each quadrature point (`mixed`).
- The CPU reads back the f32 element matrices and adds them into the f64 BSR matrix (not with the [f32 solver](#f32-solver)) with the same element colors as the CPU path. When the tangent is symmetric (all material kinds except the multiplicative plasticity), the GPU computes and returns only the upper triangle. This is the same rule as the CPU `add_btcb`.

In the `f32` variant, the CPU computes the internal force while the GPU computes the tangents. A large mesh uses more than one dispatch, so that no buffer is larger than the buffer binding limit of the device. The kernels use no subgroups and no f16.

`par::phase` records the phases `gpu upload`, `gpu dispatch` and `gpu readback`, also in Wasm. `gpu readback` is the wall time until the mapped data is available, thus it includes the wait for the GPU. The three phases are in the `assembly` phase. The [benchmark harness](../development/benchmarks.md#gpu-variants) has the option `--tangent`.

## V-cycle

`gpu::select("mixed")` (solver `"mixed"` of `solveAsync`) selects the f32 V-cycle on the GPU for the linear solves of the calling thread. The benchmark harness has the option [`--solver`](../development/benchmarks.md#gpu-variants). All solves with a symmetric matrix use it: case E, the Newton corrections and the linear contact solves. GMRES (nonsymmetric matrix) stays on the CPU.

| Part                                   | Device                                             |
| -------------------------------------- | -------------------------------------------------- |
| Outer PCG, residual, stop test         | CPU, f64                                           |
| Couplings (`Tied`)                     | CPU, f64. The coupling columns use the GPU V-cycle |
| Coarse matrix, Jacobi inverses         | CPU, f64. The CPU converts them to f32             |
| `lambda_max` (10 Lanczos steps)        | GPU, f32, one submit. The CPU reads r z and p A p  |
| Chebyshev smoother, residual, transfer | GPU, f32 (`src/gpu/shaders/solve.wgsl`)            |
| Coarse CG                              | GPU, f32, 57 steps                                 |

The coarse CG has a fixed number of steps (57) and the coarse Jacobi preconditioner. The dots reduce on the GPU, and the scalars of the CG stay in a GPU buffer. Thus each V-cycle is one submit and one wait. The CPU writes r and reads z back. With 20 or 30 steps, the outer PCG needs more iterations, and the PLC benchmark needs more Newton iterations. The device has the buffer size limits of the adapter, so that the f32 matrix of a large mesh fits in one binding.

The outer PCG is flexible: `beta = z · (r - r_old) / (r_old · z_old)`. Thus a V-cycle that is not exactly the same linear operator at each iteration (f32 rounding, a coarse CG that stops on a tolerance) does not stop the convergence. The outer f64 PCG gives the requested tolerance, also `1e-8`. If a GPU operation fails, z is NaN and the PCG stops with the convergence error.

The `GpuLevel` stays in a thread-local after each solve. The next solve with the same matrix pattern, transfer lists and Jacobi blocks uses its buffers again and uploads only the matrix values, the projectors, the Jacobi inverses and the coarse matrix. A different pattern (another mesh, or a change between the V-cycle and the f32 solver) makes a new level. The drop of a level destroys all its buffers. In the browser, the GPU memory of a buffer is otherwise released only when the JS garbage collector runs.

## f32 solver

`gpu::select("f32")` with the `f32` tangent selects the f32 solver for the Newton corrections (benchmark option `--solver f32`). The full linear solve runs on the GPU in f32:

- The `scatter` kernel (`src/gpu/shaders/scatter.wgsl`) adds the f32 element tangents into an f32 BSR matrix on the GPU. One thread adds one 3×3 block. The element colors prevent write conflicts, because WGSL has no f32 atomics. There is no readback of the tangents.
- The `galerkin` kernel computes the coarse matrix from the fine matrix. The `invert` kernel inverts the Jacobi blocks of both levels in f32 (Gauss-Jordan, one thread for each block). There is no readback. The CPU makes the lists of the Jacobi blocks once for each solve.
- The outer PCG is flexible and runs in f32 with one submit and one read of 5 scalars for each iteration. Its tolerance is at least `1e-5`.

The Newton loop with the f64 residual on the CPU is the outer loop (inexact Newton). The CPU makes the lists of the matrix pattern once for each solve (`pmg::GpuSystem`, phase `gpu system`). In the f32 solver, the matrix of the contact solution is empty. Thus a solve without large deformation (the buckling check uses its matrix) uses the `mixed` solver. See also [Fallbacks](#fallbacks).

## Fallbacks

`gpu::start_report` starts the report of each solve with the requested variants. Each fallback changes the report, and `fallback` holds the reason of the last one.

| Condition                                                                       | Result                                       |
| ------------------------------------------------------------------------------- | -------------------------------------------- |
| No device, or the device is lost before the solve                               | `cpu` tangent and `cpu` solver               |
| Element buffers larger than the buffer binding limit, or a failed tangent setup | `cpu` tangent                                |
| Matrix lists larger than the buffer limit, or a failed f32 solver setup         | `mixed` solver                               |
| Large deformation with pressure or moment loads                                 | `mixed` solver                               |
| No large deformation (the buckling check needs the matrix)                      | `mixed` solver                               |
| Contact step with couplings (`Tied`)                                            | `mixed` solver for that step                 |
| GPU failure in a Newton step or a linear contact step                           | The step runs again with `mixed`, then `cpu` |

A GPU failure is an error in the out-of-memory or validation error scope around the buffer creation and the submits, a failed or lost readback, lambda 0, a NaN in z when r has no NaN, or a movement error of the GPU invert. Too many workgroups for one dispatch is also a failure. A step that does not converge is not a GPU failure. With the `f32` solver, each error of the GPU solve is a GPU failure, except the movement error of the f32 PCG and of `lambda_max` (a matrix that is not positive definite). The CPU PCG stops with the same error, thus the load step cut handles it, as on the CPU. `gpu::fail` records a GPU failure, and the Newton step or the contact step runs again from its start values. After a `mixed` retry that converges, the next steps use `mixed`. If the `mixed` retry fails without a GPU failure, the report goes back to `f32` and the next steps use `f32`. After a CPU fallback, the next steps use the CPU.

Each submit unmaps its readback buffers before the copy. A step that stops before its readback can leave a buffer mapped or with a pending map, and the next submit with this buffer is then a validation error.

A native thread that opens the device must call `gpu::close()` before it ends. An open device in a thread-local can stop the exit of the process. The NVIDIA driver can block for all time when one thread destroys its device while other threads of the same process use their devices. Thus the unit tests open the GPU with `gpu::test::open()`: the tests open one device at a time, and the drop of the returned value closes the GPU, also after a panic.

## App

`src/engine/gpu.ts` has the rule that selects the variants from the degrees of freedom (3 for each node), the physics of the case and the thread count. The rule selects the same solver as the core, and the minimum DOF count in `GPU_MIN_DOFS` depends on this solver. The values are the break-even points of the bench cases in headless Chrome. The data and the method to measure them again are in [benchmarks](../development/benchmarks.md#gpu-break-even).

| Case                                                                                    | `tangent` | `solver` | Minimum DOFs, 2 or more threads | Minimum DOFs, 1 thread |
| --------------------------------------------------------------------------------------- | --------- | -------- | ------------------------------- | ---------------------- |
| Large rotations or large strain                                                         | `f32`     | `f32`    | 5 000                           | 3 500                  |
| Large rotations or large strain with contact pairs or pressure                          | `f32`     | `mixed`  | 20 000                          | 10 000                 |
| Plasticity without large rotations or large strain (the core needs the buckling matrix) | `f32`     | `mixed`  | 20 000                          | 10 000                 |
| Linear                                                                                  | `cpu`     | `mixed`  | 20 000                          | 10 000                 |
| Below the minimum                                                                       | `cpu`     | `cpu`    |                                 |                        |

The overrides of the Advanced section replace the rule for each part. A linear solve always uses `cpu` for the tangent. The project store calls `initGpu` when the user turns on the option, and again before the first GPU solve in a new worker (`createCore().initGpu` keeps the result for the worker). `initGpu` also compiles the pipelines, so the first solve does not include this time. If `initGpu` fails, the store disables the option with the reason and solves on the CPU. The worker adds the JSON of `SolveOutput.gpuReport()` to the solution. The Solve step shows the variants of the last solve and the `fallback` sentence, if any. The settings are in the local storage key `feather-gpu`.

## Tests

| Test                                                                              | Check                                                                                                                                                                                                                                                                              |
| --------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `gpu_element_matrices_match_the_cpu_for_each_element_and_physics`                 | Each element type, both variants, five physics options: large rotation elastic, neo-Hookean, small-strain plastic, Green-Lagrange plastic and multiplicative plastic. Relative difference to the f64 matrix below `1e-4` (`f32`) and `1e-5` (`mixed`). The internal force is equal |
| `gpu_nonlinear_solve_matches_the_cpu_solve`                                       | Nonlinear solve of a TET10 bar with Green-Lagrange plasticity and with neo-Hookean material, both variants, also with the GPU V-cycle and the f32 solver. Newton iterations within 2 of the CPU, displacement within `1e-4`                                                        |
| `gpu_fallbacks_give_the_cpu_values_and_the_report`                                | Failed readbacks (first, later, all), a small buffer limit, the small-deformation rule, a pressure load and a lost device. Displacement within `1e-4` of the CPU and the expected report. The test switches are in `gpu::test`                                                     |
| `gpu_linear_solve_runs_again_on_the_cpu_after_a_gpu_failure`                      | Linear solve with a failed readback. Same displacement as the CPU and the report `cpu`, `cpu`                                                                                                                                                                                      |
| `gpu_contact_step_with_tied_nodes_uses_the_mixed_solver` (`tests/fem/contact.rs`) | Large-rotation contact with tied nodes and the `f32` solver. Report `f32`, `mixed`, displacement within `1e-4` of the CPU                                                                                                                                                          |
| `gpu_submit_after_a_submit_without_read_gives_the_cpu_matrix`                     | Element matrices after a submit without a read. Relative difference to the f64 matrix below `1e-4`                                                                                                                                                                                 |
| `gpu_v_cycle_matches_the_cpu_v_cycle`                                             | One V-cycle on a TET10 with fixed and inclined projectors. Relative difference to the CPU V-cycle below `1e-5`                                                                                                                                                                     |
| `gpu_solver_check_values_match_the_cpu_solver` (`tests/api/bench.rs`)             | Cases E, PL and PLC at 3.5k (TET10, PENTA15, PYRA13, couplings) with the GPU V-cycle. Check values within `1e-4` of the CPU                                                                                                                                                        |

`gpu_nonlinear_solve_matches_the_cpu_solve` also runs the `f32` tangent with the GPU V-cycle. Run them with `cargo test --release --features threads,gpu gpu_` in `crates/core`. Without an adapter they print a message and pass, thus CI does not need a GPU.

`crates/core/gpu-check/` is a browser check outside the app bundle. It loads a `pkg-gpu` package and solves a cube with `cpu`, `f32` and `mixed` in a Web Worker:

```sh
wasm-pack build crates/core --target web --no-pack --out-dir pkg-gpu -- --features gpu
cd crates/core && python3 -m http.server 8731
```

Open `http://127.0.0.1:8731/gpu-check/index.html`. The page shows the adapter and the iterations and maximum deformation of each variant. A headless Chromium needs `--enable-unsafe-webgpu --use-angle=vulkan --enable-features=Vulkan --disable-vulkan-surface` on Linux, and no forwarded X display.
