# Performance report: SIMD and GPU

This report gives the speed of the solver with the Wasm SIMD code and with the GPU (WebGPU) code. The target is the browser (headless Chrome). Native runs are for comparison only. The raw records are not in the repository. To make new records, refer to [Benchmarks](benchmarks.md).

## Summary

All times are from headless Chrome on one desktop machine (refer to [Hardware and software](#hardware-and-software)). "Before" is the code at commit `07ee2d2` (no SIMD, no GPU). "CPU" is the final code without the GPU. "GPU" is the final code with the variant that the app rule selects. The ratios are speed-ups of the total time (mesh and solve). A value above 1 is faster.

| Case | Threads | Size | CPU / before | GPU / CPU (solve) | GPU / before (total) |
| ---- | ------- | ---- | ------------ | ----------------- | -------------------- |
| E    | 8       | 20k  | 1.93         | 1.00              | 1.92                 |
| E    | 8       | 200k | 1.68         | 1.41              | 1.99                 |
| EL   | 8       | 20k  | 1.93         | 1.91              | 3.22                 |
| EL   | 8       | 200k | 1.64         | 6.04              | 7.08                 |
| P    | 8       | 20k  | 2.10         | 1.13              | 2.33                 |
| P    | 8       | 200k | 1.69         | 1.83              | 2.85                 |
| PL   | 8       | 20k  | 1.88         | 2.32              | 3.54                 |
| PL   | 8       | 200k | 1.61         | 5.20              | 6.20                 |
| PLC  | 8       | 20k  | 2.24         | 2.17              | 4.75                 |
| PLC  | 8       | 100k | 1.88         | 4.55              | 8.07                 |
| PLC  | 8       | 200k | 1.80         | 5.35              | 9.36                 |
| E    | 1       | 100k | 2.02         | 1.74              | 2.74                 |
| PL   | 1       | 20k  | 3.54         | 3.35              | 10.03                |
| PL   | 1       | 100k | 2.90         | 5.80              | 14.06                |

Main facts:

- The CPU code is 1.6 to 2.3 times faster than before with 8 threads, and 1.6 to 4.7 times faster with 1 thread (refer to [Final code against the code before SIMD and GPU](#final-code-against-the-code-before-simd-and-gpu)). The causes are the Wasm `simd128` target feature, the hand-written `f64x2` element kernel, the `B^T (C B)` element product with symmetry and the `wasm-opt` inline limit. Refer to [SIMD](#simd-simd128) and [CPU changes](#cpu-changes).
- The GPU gives the largest gain for the nonlinear cases with large deformation (EL, PL, PLC). With 8 threads, the solve is 1.9 to 2.3 times faster at 20k and 3.7 to 6.0 times faster from 50k to 200k. With 1 thread, PL is 3.4 times faster at 20k and 5.8 times faster at 100k.
- For the linear case E and for the plastic case without large deformation P, the app uses the `mixed` solver. The gain is smaller: 1.3 to 1.4 times for E and 1.4 to 1.8 times for P from 50k with 8 threads.
- At 3.5k, the GPU is slower than the CPU with 8 threads (0.70 to 0.87). The app rule selects the CPU below 5 000 DOF (`f32` solver) and below 20 000 DOF (`mixed` solver) with 2 or more threads. Refer to [Rule of the app](#rule-of-the-app).
- The check values of the GPU runs are within 4.2e-6 of the CPU runs (E, `mixed` solver) and within 1.9e-8 for all nonlinear cases. No run has a fallback.
- With the `f32` solver, a Newton step with an indefinite matrix goes to the load step cut, the same as on the CPU. Before, the core solved such a step again with the `mixed` solver. This change makes PLC at 200k 2.2 times faster (142.8 s to 64.6 s total). Refer to [Indefinite matrix in the `f32` solver](#indefinite-matrix-in-the-f32-solver).

## Hardware and software

| Item             | Value                                                                                                    |
| ---------------- | -------------------------------------------------------------------------------------------------------- |
| CPU              | Intel Core i7-10700K, 8 cores, 16 hardware threads, 3.8 GHz (5.1 GHz maximum)                            |
| Memory           | 46 GB                                                                                                    |
| GPU              | NVIDIA GeForce RTX 5070 Ti, 16 GB (Blackwell). The machine also has an RTX 2070 SUPER, which no run used |
| GPU driver       | NVIDIA 620.73.04, Vulkan                                                                                 |
| Operating system | Arch Linux, kernel 7.3.6                                                                                 |
| Browser          | `chrome-headless-shell` 159 (HeadlessChrome/159.0.8154.6), WebGPU on Vulkan                              |
| Rust             | 1.100.0 (`pkg` and native), nightly-2025-11-20 (`pkg-threads`, for the Wasm threads)                     |
| GPU library      | wgpu 31 (native on Vulkan, WebGPU in the browser)                                                        |
| Node.js          | 24.19.0 (bench runner)                                                                                   |

## Protocol and noise

- Model: the cylinder of `crates/core/src/bench.rs`, with TET10, PENTA15 and PYRA13 elements and the wall layers. The sizes are labels of the element size. The DOF counts are 3 582 (3.5k), 19 230 (20k), 47 985 (50k), 98 157 (100k) and 203 313 (200k, 203 337 native).
- Cases:

| Case | Physics                                                                     | Solves                                   |
| ---- | --------------------------------------------------------------------------- | ---------------------------------------- |
| E    | Linear elastic                                                              | 1 linear solve                           |
| EL   | Elastic, large deformation                                                  | Newton                                   |
| P    | Plastic, small deformation                                                  | Newton                                   |
| PL   | Plastic, large deformation                                                  | Newton                                   |
| PLC  | Plastic, large deformation, contact support on the side face (no couplings) | Newton and contact steps, adaptive steps |

- Browser: `node scripts/bench.ts browser` starts a new headless Chrome with a new profile for each run, with `--enable-unsafe-webgpu --use-angle=vulkan --enable-features=Vulkan --disable-vulkan-surface` and no X display. The page loads the production build with `FEATHER_BENCH=1`. 1 thread uses `pkg`, 8 threads use `pkg-threads`. Both packages have the `gpu` feature, also for the `cpu` runs.
- Native: `node scripts/bench.ts native` runs `cargo test --release --features threads,gpu --test api bench_case` with a rayon pool of 8 threads.
- The time of `initGpu` (device and pipeline compile) is not in the solve time. The app does it one time for each worker, when the user turns on the GPU option. It is the field `init` of the records.
- `solve` is the time from the end of the mesh to the end of the post-processing. `total` also includes the mesh. The tables give the median of the runs.
- Runs: 3 runs for each group. After the first run, a run that is longer than 120 s stops the next runs of the group (1 run).
- Each build and each run held one lock. No two measurements ran at the same time.
- Check values: the solved load fraction, the maximum displacement, the maximum von Mises stress and the maximum plastic strain. The tables give the maximum relative difference to the `cpu` run of the same group.
- Noise: the spread (maximum minus minimum, divided by the median) of the total over 3 runs has a median of 2.3 %. The spreads above 10 % (up to 33 %) are all GPU runs with a total below 2 s.
- Machine time of the final runs: about 50 min. No size was removed.

## SIMD (`simd128`)

The two Wasm packages use the Wasm `simd128` target feature. Two Cargo features add hand-written `f64x2` code. Both are on by default. The ratios are time with the change / time without the change (below 1 is faster).

| Part                                    | Change                           | 1 thread                                                                  | 8 threads                                            | Results                                        | In the code          |
| --------------------------------------- | -------------------------------- | ------------------------------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------- | -------------------- |
| All code (compiler vector code)         | `simd128` target feature         | Nonlinear assembly 0.54 to 0.55, total 0.56 to 0.60. E total 0.86 to 0.89 | PL 200k assembly 0.64, total 0.78. E 200k total 0.81 | Identical                                      | Yes, both packages   |
| Element kernels (`B^T C B`, `add_btcb`) | `simd-kernel`, `f64x2` lanes     | Nonlinear total 0.59 to 0.65, E total 0.81 to 0.83                        | Total 0.92 to 0.93                                   | Identical                                      | Yes, default feature |
| BSR matrix-vector product (SpMV)        | `simd-spmv`, `f64x2` row product | `pcg` phase 0.87 to 0.92, total 0.98 to 1.00                              | `pcg` phase 0.96 to 0.97                             | Within 4.6e-13 (1 thread), 3.5e-11 (8 threads) | Yes, default feature |
| Vector work (dots, axpy of the PCG)     | `simd-vec`, `f64x2` lanes        | Total 0.98 to 1.00, no gain larger than the noise                         | Same                                                 | Within 1.1e-8                                  | No, removed          |
| Mesh                                    | `simd128`                        | 0.97 to 1.06 (noise)                                                      | Same                                                 | Identical                                      |                      |

Notes:

- The `simd-kernel` gain is in the assembly only. The lane code adds the same values in the same sequence as the scalar code, thus the results do not change.
- The `simd-spmv` gain is in the PCG and the smoother. The PCG count can change by rounding (PL 20k: 69 to 66).
- The two features add up. The combination gives a total of 0.59 to 0.81 with 1 thread and 0.91 to 0.94 with 8 threads.
- With 8 threads, the gains of the total are smaller, because the assembly is a smaller part of the total.
- A browser without Wasm SIMD cannot load the packages.

## CPU changes

The CPU code has these changes.

| Change                                                                                | Part            | Gain                                                                                                                                                                                                                                                     | Results                                             |
| ------------------------------------------------------------------------------------- | --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------- |
| `add_btcb` calculates `B^T (C B)`, and only the upper triangle when `C` is symmetric  | Element kernels | Browser: assembly 0.23 to 0.45, total 0.41 (PL 20k, 1 thread) to 0.77 (E 200k, 8 threads). Native: total 0.41 (PL 20k, 1 thread) to 0.72 (PL 200k, 8 threads)                                                                                            | Within 1.8e-11, the matrix is now exactly symmetric |
| `wasm-opt --one-caller-inline-max-function-size 1000`                                 | Element kernels | Assembly 0.89 to 0.90 with 1 thread (with the new kernel). Without the limit, `wasm-opt` inlines the kernels into the async solve function, and V8 keeps this function in the baseline tier. In the scalar build, the assembly was then 1.6 times slower | Identical                                           |
| Contact support data: built one time for each contact step, the last two results kept | Contact search  | PLC 200k native, 8 threads: contact phases -35 %. With the GPU (`f32`/`f32`), total 94.3 s to 92.1 s                                                                                                                                                     | Identical                                           |

## GPU

### Parts of the solver

The GPU code uses wgpu (WebGPU in the browser, Vulkan natively). The app selects a variant for the tangent (`cpu`, `f32` or `mixed`) and one for the linear solver (`cpu`, `mixed` or `f32`). Refer to [docs/architecture/gpu.md](../architecture/gpu.md) for the code.

| Part                                                          | `cpu`/`cpu`                        | `cpu`/`mixed` (E)                      | `f32`/`mixed` (P, contact pairs, pressure)      | `f32`/`f32` (EL, PL, PLC)                   |
| ------------------------------------------------------------- | ---------------------------------- | -------------------------------------- | ----------------------------------------------- | ------------------------------------------- |
| Internal force, residual, material update, plastic state      | CPU, f64                           | CPU, f64                               | CPU, f64                                        | CPU, f64                                    |
| Element tangent (material tangent, `B^T C B`, geometric term) | CPU, f64                           | CPU, f64                               | GPU, f32                                        | GPU, f32                                    |
| Assembly of the matrix                                        | CPU, f64                           | CPU, f64                               | CPU, f64 (readback of the f32 element matrices) | GPU, f32 (`scatter` kernel, no readback)    |
| Coarse matrix (Galerkin) and Jacobi inverses                  | CPU, f64                           | CPU, f64, then converted to f32        | CPU, f64, then converted to f32                 | GPU, f32                                    |
| `lambda_max` (Lanczos)                                        | CPU, f64                           | GPU, f32                               | GPU, f32                                        | GPU, f32                                    |
| V-cycle (Chebyshev smoother, residual, transfer)              | CPU, f64                           | GPU, f32                               | GPU, f32                                        | GPU, f32                                    |
| Coarse solve                                                  | CPU, f64, Jacobi CG to a tolerance | GPU, f32, Jacobi CG, 57 steps          | GPU, f32, Jacobi CG, 57 steps                   | GPU, f32, Jacobi CG, 57 steps               |
| Outer PCG                                                     | CPU, f64                           | CPU, f64, flexible                     | CPU, f64, flexible                              | GPU, f32, flexible, tolerance at least 1e-5 |
| Newton residual and stop test                                 | CPU, f64                           | CPU, f64 (one linear solve, no Newton) | CPU, f64                                        | CPU, f64                                    |

The `mixed` tangent (the CPU computes C, F and S, the GPU computes `B^T C B` and the geometric term) is in the code as an override of the app. It gives no gain: 0.94 to 1.03 of `cpu` (200k, 8 threads), because it uploads C, F and S for each quadrature point and the CPU waits for the GPU. The app rule does not select it.

### Gain of each part

Phase times in s, browser, 8 threads, median of the runs. "Assembly" includes the internal force and, with the GPU tangent, the upload, the dispatch and the readback. "Preconditioner" is the setup of the multigrid levels (with the GPU: the upload, the Jacobi inverses and `lambda_max`). "PCG" includes the V-cycles. "Other" is the rest of the solve (contact, post-processing, `gpu system`).

| Case | Size | Variant       | assembly s | preconditioner s |  pcg s | other s | solve s |
| ---- | ---- | ------------- | ---------: | ---------------: | -----: | ------: | ------: |
| E    | 100k | `cpu`/`cpu`   |       0.35 |             0.16 |   0.45 |    0.29 |    1.25 |
| E    | 100k | `cpu`/`mixed` |       0.35 |             0.17 |   0.11 |    0.30 |    0.93 |
| E    | 200k | `cpu`/`cpu`   |       0.66 |             0.29 |   1.18 |    0.49 |    2.62 |
| E    | 200k | `cpu`/`mixed` |       0.66 |             0.34 |   0.31 |    0.55 |    1.85 |
| EL   | 100k | `cpu`/`cpu`   |       2.77 |             2.26 |   3.37 |    0.36 |    8.76 |
| EL   | 100k | `f32`/`mixed` |       2.18 |             2.39 |   0.87 |    0.45 |    5.89 |
| EL   | 100k | `f32`/`f32`   |       0.72 |             0.18 |   0.50 |    0.55 |    1.94 |
| EL   | 200k | `cpu`/`cpu`   |       7.29 |             6.17 |  11.78 |    0.79 |   26.02 |
| EL   | 200k | `f32`/`mixed` |       4.48 |             6.15 |   1.95 |    0.89 |   13.47 |
| EL   | 200k | `f32`/`f32`   |       1.69 |             0.44 |   1.06 |    1.12 |    4.31 |
| P    | 100k | `cpu`/`cpu`   |       1.91 |             1.90 |   3.41 |    0.68 |    7.91 |
| P    | 100k | `f32`/`mixed` |       1.69 |             2.24 |   1.07 |    0.80 |    5.79 |
| P    | 200k | `cpu`/`cpu`   |       4.18 |             4.20 |   9.55 |    1.31 |   19.24 |
| P    | 200k | `f32`/`mixed` |       2.99 |             4.21 |   1.80 |    1.49 |   10.49 |
| PL   | 100k | `cpu`/`cpu`   |       3.40 |             2.47 |   4.51 |    0.39 |   10.77 |
| PL   | 100k | `f32`/`mixed` |       2.84 |             2.64 |   1.15 |    0.47 |    7.10 |
| PL   | 100k | `f32`/`f32`   |       1.16 |             0.20 |   0.64 |    0.58 |    2.58 |
| PL   | 200k | `cpu`/`cpu`   |       7.28 |             5.45 |  10.76 |    0.79 |   24.29 |
| PL   | 200k | `f32`/`mixed` |       5.41 |             5.59 |   1.96 |    0.92 |   13.89 |
| PL   | 200k | `f32`/`f32`   |       2.07 |             0.43 |   1.08 |    1.09 |    4.67 |
| PLC  | 100k | `cpu`/`cpu`   |      24.66 |            17.77 |  17.57 |    2.05 |   62.05 |
| PLC  | 100k | `f32`/`mixed` |      17.74 |            18.50 |   5.12 |    2.38 |   43.74 |
| PLC  | 100k | `f32`/`f32`   |       7.00 |             1.20 |   3.12 |    2.31 |   13.63 |
| PLC  | 200k | `cpu`/`cpu`   |     124.22 |            95.02 | 107.60 |    7.02 |  333.86 |
| PLC  | 200k | `f32`/`f32`   |      34.66 |             6.31 |  13.81 |    7.66 |   62.45 |

- The GPU tangent alone (`f32`/`cpu`) gives 0.85 to 0.92 of the `cpu` total at 200k with 8 threads, and 0.80 of the `cpu` solve for PL 100k with 1 thread. The readback of the element matrices and the CPU scatter stay on the critical path. Thus the tangent alone is not a large gain.
- The GPU V-cycle under the CPU PCG (`mixed` solver) divides the `pcg` phase by 3.8 (E 200k) to 5.3 (P 200k). The CPU still assembles the f64 matrix and builds the levels, so the preconditioner phase does not change.
- The `f32` solver removes the readback of the element matrices, the CPU scatter, the CPU level setup and the CPU PCG. For EL and PL at 200k, the assembly is 3.5 to 4.3 times faster, the preconditioner 13 to 14 times faster and the PCG 10 to 11 times faster.

### `f32` solver against `mixed` solver

Browser, 8 threads, final code. The `f32`/`mixed` runs of EL, PL and PLC are 1 run each. The two solvers give the same Newton and PCG counts and check values within 1.9e-8 of `cpu`.

| Case | Size | `cpu` solve s | `f32`/`mixed` solve s | Speed-up | `f32`/`f32` solve s | Speed-up | `f32`/`f32` against `f32`/`mixed` |
| ---- | ---- | ------------: | --------------------: | -------: | ------------------: | -------: | --------------------------------: |
| EL   | 100k |          8.76 |                  5.89 |     1.49 |                1.94 |     4.52 |                              3.04 |
| EL   | 200k |         26.02 |                 13.47 |     1.93 |                4.31 |     6.04 |                              3.13 |
| PL   | 100k |         10.77 |                  7.10 |     1.52 |                2.58 |     4.18 |                              2.75 |
| PL   | 200k |         24.29 |                 13.89 |     1.75 |                4.67 |     5.20 |                              2.97 |
| PLC  | 100k |         62.05 |                 43.74 |     1.42 |               13.63 |     4.55 |                              3.21 |

Thus the `f32` solver is about 3 times faster than the `mixed` solver for the same case. With `mixed`, the CPU still assembles the f64 matrix from the f32 element matrices and builds the multigrid levels for each Newton iteration.

| Item                  | `mixed` solver                                                                                                                              | `f32` solver                                                                   |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| Linear solve accuracy | The requested tolerance (f64 outer PCG), also `1e-8`                                                                                        | At least `1e-5` (f32). The Newton loop with the f64 residual corrects the rest |
| Final results         | Within 4.2e-6 of `cpu` (E)                                                                                                                  | Within 1.9e-8 of `cpu` (EL, PL, PLC)                                           |
| Matrix on the CPU     | Yes, f64                                                                                                                                    | No                                                                             |
| Speed                 | 1.3 to 1.8 times `cpu` from 50k                                                                                                             | 3.7 to 6.0 times `cpu` from 50k                                                |
| Cases                 | Linear solves, small deformation, contact pairs (couplings), pressure and moment loads with large deformation, retry after an `f32` failure | Large deformation without couplings and without pressure or moment loads       |

The app keeps the two solvers for these reasons:

- A linear solve has no Newton loop that corrects the f32 error. Thus E needs the f64 outer PCG of `mixed`.
- A solve without large deformation needs the f64 matrix of the solution on the CPU (the buckling check).
- The coupling columns of the contact pairs (`Tied`) are only in the CPU solve.
- Pressure and moment loads with large deformation follow the deformed part. The pressure adds a load stiffness to the CPU matrix.
- `mixed` is the first fallback when the `f32` solver fails in a step.

### Indefinite matrix in the `f32` solver

The f32 PCG and the f32 `lambda_max` stop with "The part can move" when the matrix is not positive definite (a curvature or `lambda_max` that is not positive). The CPU PCG does the same test. In PLC at 50k and 200k, this occurs only in Newton steps that diverge: the `mixed` retry of each such step also failed, and the core then cut the load step. Thus it is a real numeric failure of the step, not a GPU failure.

Before the change, the core took this error as a GPU failure and solved the step again with the `mixed` solver. Now this error goes to the load step cut, the same as on the CPU. All other errors of the `f32` solver (device, memory, validation, readback, no convergence) still go to the `mixed` retry.

| Platform | Size | Runs | Total before s | Total after s | Gain | Newton before/after (`cpu`) | PCG before/after | `mixed` retries before/after | Max rel. diff. to `cpu` after |
| -------- | ---- | ---: | -------------: | ------------: | ---: | --------------------------: | ---------------: | ---------------------------: | ----------------------------: |
| Browser  | 50k  |    3 |          18.27 |         14.38 | 1.27 |               291/264 (259) |          822/746 |                         27/0 |                       1.3e-09 |
| Browser  | 100k |    1 |          14.77 |         15.00 | 0.98 |               150/150 (151) |          398/398 |                          0/0 |                       3.8e-09 |
| Browser  | 200k |    1 |         142.75 |         64.62 | 2.21 |               533/388 (388) |        1664/1206 |                        145/0 |                       1.5e-09 |
| Native   | 200k |    1 |          92.17 |         46.04 | 2.00 |               533/388 (388) |        1660/1204 |                        145/0 |                       3.0e-10 |

The retries are the count of the `mg coarse matrix` phase (the CPU multigrid setup of the `mixed` solver). The load fraction is the same as with `cpu` (0.70 at 50k, 1.00 at 100k, 0.90 at 200k). PLC at 100k had no retry, thus the change has no effect there (the difference is noise).

## Final runs

Browser, median of 3 runs (1 run when a run is longer than 120 s). The GPU variant is the variant of the app rule, also below the rule threshold, so that the tables show the break-even. "n" is the number of runs (GPU/`cpu`). "Max rel. diff." is the maximum relative difference of the check values to `cpu`. "Report" is the variant that the core reports after the solve. The `f32`/`f32` rows of PLC at 50k and 200k are from the runs after the change of [Indefinite matrix in the `f32` solver](#indefinite-matrix-in-the-f32-solver). This change has no effect on the other rows, because only these two groups had a retry.

### Browser, 8 threads

| Case | Size |    DOF | GPU variant   |   n | `cpu` solve s | GPU solve s | Speed-up solve | `cpu` total s | GPU total s | Speed-up total | Newton `cpu`/GPU | PCG `cpu`/GPU | Max rel. diff. | Report    |
| ---- | ---- | -----: | ------------- | --: | ------------: | ----------: | -------------: | ------------: | ----------: | -------------: | ---------------: | ------------: | -------------: | --------- |
| E    | 3.5k |   3582 | `cpu`/`mixed` | 3/3 |         0.074 |       0.095 |           0.78 |         0.285 |       0.307 |           0.93 |              1/1 |           9/9 |        5.7e-08 | cpu/mixed |
| E    | 20k  |  19230 | `cpu`/`mixed` | 3/3 |         0.287 |       0.288 |           1.00 |         0.706 |       0.710 |           0.99 |              1/1 |           9/9 |        3.3e-07 | cpu/mixed |
| E    | 50k  |  47985 | `cpu`/`mixed` | 3/3 |         0.666 |       0.515 |           1.29 |         1.255 |       1.115 |           1.12 |              1/1 |           9/9 |        5.8e-07 | cpu/mixed |
| E    | 100k |  98157 | `cpu`/`mixed` | 3/3 |         1.253 |       0.929 |           1.35 |         2.386 |       2.067 |           1.15 |              1/1 |           8/8 |        4.2e-06 | cpu/mixed |
| E    | 200k | 203313 | `cpu`/`mixed` | 3/3 |         2.621 |       1.853 |           1.41 |         4.853 |       4.096 |           1.18 |              1/1 |         11/11 |        3.0e-06 | cpu/mixed |
| EL   | 3.5k |   3582 | `f32`/`f32`   | 3/3 |         0.391 |       0.533 |           0.73 |         0.602 |       0.734 |           0.82 |            18/18 |         70/70 |        4.2e-10 | f32/f32   |
| EL   | 20k  |  19230 | `f32`/`f32`   | 3/3 |         2.022 |       1.061 |           1.91 |         2.450 |       1.469 |           1.67 |            23/23 |         81/81 |        3.2e-10 | f32/f32   |
| EL   | 50k  |  47985 | `f32`/`f32`   | 3/3 |         5.575 |       1.198 |           4.65 |         6.171 |       1.779 |           3.47 |            25/19 |         90/67 |        1.3e-11 | f32/f32   |
| EL   | 100k |  98157 | `f32`/`f32`   | 3/3 |         8.763 |       1.939 |           4.52 |         9.897 |       3.070 |           3.22 |            19/19 |         66/66 |        8.6e-12 | f32/f32   |
| EL   | 200k | 203313 | `f32`/`f32`   | 3/3 |        26.021 |       4.309 |           6.04 |        28.328 |       6.561 |           4.32 |            25/25 |       115/105 |        1.9e-10 | f32/f32   |
| P    | 3.5k |   3582 | `f32`/`mixed` | 3/3 |         0.355 |       0.509 |           0.70 |         0.566 |       0.707 |           0.80 |            15/15 |         63/64 |        1.7e-09 | f32/mixed |
| P    | 20k  |  19230 | `f32`/`mixed` | 3/3 |         1.485 |       1.309 |           1.13 |         1.898 |       1.707 |           1.11 |            15/15 |         62/62 |        2.8e-09 | f32/mixed |
| P    | 50k  |  47985 | `f32`/`mixed` | 3/3 |         3.991 |       2.578 |           1.55 |         4.580 |       3.176 |           1.44 |            16/16 |         68/68 |        9.9e-09 | f32/mixed |
| P    | 100k |  98157 | `f32`/`mixed` | 3/3 |         7.907 |       5.793 |           1.36 |         9.035 |       6.922 |           1.31 |            16/17 |         64/77 |        1.0e-07 | f32/mixed |
| P    | 200k | 203313 | `f32`/`mixed` | 3/3 |        19.238 |      10.494 |           1.83 |        21.471 |      12.756 |           1.68 |            17/17 |         89/94 |        4.5e-10 | f32/mixed |
| PL   | 3.5k |   3582 | `f32`/`f32`   | 3/3 |         0.429 |       0.491 |           0.87 |         0.646 |       0.703 |           0.92 |            19/19 |         76/75 |        4.8e-10 | f32/f32   |
| PL   | 20k  |  19230 | `f32`/`f32`   | 3/3 |         1.864 |       0.805 |           2.32 |         2.274 |       1.211 |           1.88 |            20/20 |         66/69 |        1.9e-08 | f32/f32   |
| PL   | 50k  |  47985 | `f32`/`f32`   | 3/3 |         5.197 |       1.401 |           3.71 |         5.808 |       1.977 |           2.94 |            21/21 |         81/79 |        7.2e-10 | f32/f32   |
| PL   | 100k |  98157 | `f32`/`f32`   | 3/3 |        10.773 |       2.577 |           4.18 |        11.914 |       3.696 |           3.22 |            21/21 |         84/80 |        1.2e-09 | f32/f32   |
| PL   | 200k | 203313 | `f32`/`f32`   | 3/3 |        24.289 |       4.672 |           5.20 |        26.578 |       6.920 |           3.84 |            22/23 |       101/107 |        4.8e-10 | f32/f32   |
| PLC  | 3.5k |   3582 | `f32`/`f32`   | 3/3 |         0.807 |       0.930 |           0.87 |         1.023 |       1.137 |           0.90 |            44/44 |       130/130 |        3.1e-09 | f32/f32   |
| PLC  | 20k  |  19230 | `f32`/`f32`   | 3/3 |        18.403 |       8.469 |           2.17 |        18.796 |       8.862 |           2.12 |          239/238 |       659/657 |        8.1e-10 | f32/f32   |
| PLC  | 50k  |  47985 | `f32`/`f32`   | 3/3 |        51.070 |      13.789 |           3.70 |        51.665 |      14.379 |           3.59 |          259/264 |       729/746 |        1.3e-09 | f32/f32   |
| PLC  | 100k |  98157 | `f32`/`f32`   | 3/3 |        62.050 |      13.627 |           4.55 |        63.194 |      14.766 |           4.28 |          151/150 |       402/398 |        3.8e-09 | f32/f32   |
| PLC  | 200k | 203313 | `f32`/`f32`   | 1/1 |       333.859 |      62.449 |           5.35 |       336.040 |      64.619 |           5.20 |          388/388 |     1204/1206 |        1.5e-09 | f32/f32   |

### Browser, 1 thread

| Case | Size |   DOF | GPU variant   |   n | `cpu` solve s | GPU solve s | Speed-up solve | `cpu` total s | GPU total s | Speed-up total | Newton `cpu`/GPU | PCG `cpu`/GPU | Max rel. diff. | Report    |
| ---- | ---- | ----: | ------------- | --: | ------------: | ----------: | -------------: | ------------: | ----------: | -------------: | ---------------: | ------------: | -------------: | --------- |
| E    | 3.5k |  3582 | `cpu`/`mixed` | 3/3 |         0.064 |       0.090 |           0.72 |         0.262 |       0.284 |           0.92 |              1/1 |           9/9 |        5.7e-08 | cpu/mixed |
| E    | 20k  | 19230 | `cpu`/`mixed` | 3/3 |         0.328 |       0.249 |           1.32 |         0.699 |       0.612 |           1.14 |              1/1 |           9/9 |        3.3e-07 | cpu/mixed |
| E    | 100k | 98157 | `cpu`/`mixed` | 3/3 |         1.694 |       0.976 |           1.74 |         2.839 |       2.093 |           1.36 |              1/1 |           8/8 |        4.2e-06 | cpu/mixed |
| PL   | 3.5k |  3582 | `f32`/`f32`   | 3/3 |         0.664 |       0.578 |           1.15 |         0.868 |       0.769 |           1.13 |            19/19 |         76/75 |        4.8e-10 | f32/f32   |
| PL   | 20k  | 19230 | `f32`/`f32`   | 3/3 |         4.170 |       1.246 |           3.35 |         4.586 |       1.618 |           2.83 |            20/20 |         66/69 |        1.9e-08 | f32/f32   |
| PL   | 100k | 98157 | `f32`/`f32`   | 3/3 |        26.091 |       4.495 |           5.80 |        27.265 |       5.634 |           4.84 |            21/21 |         84/80 |        1.2e-09 | f32/f32   |

### Native, 8 threads (Vulkan)

For comparison only. 1 run each. The native mesh has 203 337 DOF.

| Case | Size |    DOF | GPU variant |   n | `cpu` solve s | GPU solve s | Speed-up solve | `cpu` total s | GPU total s | Speed-up total | Newton `cpu`/GPU | PCG `cpu`/GPU | Max rel. diff. | Report  |
| ---- | ---- | -----: | ----------- | --: | ------------: | ----------: | -------------: | ------------: | ----------: | -------------: | ---------------: | ------------: | -------------: | ------- |
| EL   | 200k | 203337 | `f32`/`f32` | 1/1 |        23.111 |       3.320 |           6.96 |        24.264 |       4.474 |           5.42 |            25/25 |       115/105 |        2.3e-10 | f32/f32 |
| PLC  | 200k | 203337 | `f32`/`f32` | 1/1 |       285.080 |      44.881 |           6.35 |       286.247 |      46.038 |           6.22 |          388/388 |     1202/1204 |        3.0e-10 | f32/f32 |

At 200k, the browser is 1.1 to 1.2 times slower than native with the CPU, and 1.3 to 1.5 times slower with the GPU.

### Notes

- The Newton count changes in some groups (EL 50k: 25 against 19, P 100k: 16 against 17, PLC 50k: 259 against 264). The f32 rounding changes the path of the adaptive load steps. The final values stay within the check limits.
- The PCG count of the `f32` solver is the count of the f32 PCG on the GPU.
- PLC stops at the load fraction 0.90 at 200k with all variants, the same as on the CPU.

### Final code against the code before SIMD and GPU

Browser, total time (mesh and solve), median of the runs. "Before" is the code at commit `07ee2d2` (no SIMD, no GPU). Before has 31 Newton iterations for PL 3.5k with 1 thread, against 19 now (adaptive load steps). Thus this gain is not only the code.

| Case | Size | Threads | Before total s | Final `cpu` total s | `cpu` / before | Final GPU total s | GPU / before |
| ---- | ---- | ------: | -------------: | ------------------: | -------------: | ----------------: | -----------: |
| E    | 3.5k |       8 |           0.44 |                0.28 |           1.55 |              0.31 |         1.44 |
| E    | 20k  |       8 |           1.36 |                0.71 |           1.93 |              0.71 |         1.92 |
| E    | 50k  |       8 |           2.65 |                1.25 |           2.11 |              1.12 |         2.38 |
| E    | 100k |       8 |           5.01 |                2.39 |           2.10 |              2.07 |         2.42 |
| E    | 200k |       8 |           8.16 |                4.85 |           1.68 |              4.10 |         1.99 |
| EL   | 3.5k |       8 |           1.01 |                0.60 |           1.68 |              0.73 |         1.38 |
| EL   | 20k  |       8 |           4.73 |                2.45 |           1.93 |              1.47 |         3.22 |
| EL   | 50k  |       8 |          10.67 |                6.17 |           1.73 |              1.78 |         5.99 |
| EL   | 100k |       8 |          16.57 |                9.90 |           1.67 |              3.07 |         5.40 |
| EL   | 200k |       8 |          46.48 |               28.33 |           1.64 |              6.56 |         7.08 |
| P    | 3.5k |       8 |           1.00 |                0.57 |           1.76 |              0.71 |         1.41 |
| P    | 20k  |       8 |           3.98 |                1.90 |           2.10 |              1.71 |         2.33 |
| P    | 50k  |       8 |           8.75 |                4.58 |           1.91 |              3.18 |         2.76 |
| P    | 100k |       8 |          17.16 |                9.04 |           1.90 |              6.92 |         2.48 |
| P    | 200k |       8 |          36.32 |               21.47 |           1.69 |             12.76 |         2.85 |
| PL   | 3.5k |       8 |           1.46 |                0.65 |           2.27 |              0.70 |         2.08 |
| PL   | 20k  |       8 |           4.28 |                2.27 |           1.88 |              1.21 |         3.54 |
| PL   | 50k  |       8 |           9.92 |                5.81 |           1.71 |              1.98 |         5.02 |
| PL   | 100k |       8 |          19.79 |               11.91 |           1.66 |              3.70 |         5.35 |
| PL   | 200k |       8 |          42.88 |               26.58 |           1.61 |              6.92 |         6.20 |
| PLC  | 3.5k |       8 |           1.95 |                1.02 |           1.90 |              1.14 |         1.71 |
| PLC  | 20k  |       8 |          42.11 |               18.80 |           2.24 |              8.86 |         4.75 |
| PLC  | 50k  |       8 |         103.06 |               51.66 |           1.99 |             14.38 |         7.17 |
| PLC  | 100k |       8 |         119.10 |               63.19 |           1.88 |             14.77 |         8.07 |
| PLC  | 200k |       8 |         605.09 |              336.04 |           1.80 |             64.62 |         9.36 |
| E    | 3.5k |       1 |           0.41 |                0.26 |           1.56 |              0.28 |         1.45 |
| E    | 20k  |       1 |           1.44 |                0.70 |           2.06 |              0.61 |         2.35 |
| E    | 100k |       1 |           5.74 |                2.84 |           2.02 |              2.09 |         2.74 |
| PL   | 3.5k |       1 |           4.07 |                0.87 |           4.69 |              0.77 |         5.30 |
| PL   | 20k  |       1 |          16.22 |                4.59 |           3.54 |              1.62 |        10.03 |
| PL   | 100k |       1 |          79.19 |               27.26 |           2.90 |              5.63 |        14.06 |

## Rule of the app

`src/engine/gpu.ts` selects the variants from the number of DOF, the physics and the thread count. The core uses the `mixed` solver for linear solves, small deformation, contact pairs (couplings) and pressure or moment loads with large deformation. The rule selects the same solver, and the minimum DOF count depends on this solver:

| Solver of the case | Tangent                           | Minimum DOF, 2 or more threads | Minimum DOF, 1 thread |
| ------------------ | --------------------------------- | ------------------------------ | --------------------- |
| `f32`              | `f32`                             | 5 000                          | 3 500                 |
| `mixed`            | `f32` (nonlinear), `cpu` (linear) | 20 000                         | 10 000                |
| Below the minimum  | `cpu`                             | `cpu`                          | `cpu`                 |

The values come from the break-even points of the bench cases in headless Chrome, sizes 3.5k, 5k, 20k, 50k and 100k. The estimate is a linear interpolation of the speed-up in log(DOF) between the two sizes around 1. The model has at least 3 582 DOF, thus there is no data below 3.5k.

| Case type                                | Variant       | 8 threads: first faster size | 8 threads: estimate | 1 thread: first faster size | 1 thread: estimate |
| ---------------------------------------- | ------------- | ---------------------------- | ------------------- | --------------------------- | ------------------ |
| Linear (E)                               | `cpu`/`mixed` | 19 230                       | 12 000              | 19 230                      | 10 000             |
| Large deformation (EL, PL)               | `f32`/`f32`   | 4 983                        | 4 500               | 3 582                       | below 3 600        |
| Small deformation (P)                    | `f32`/`mixed` | 19 230                       | 12 000              | not measured                |                    |
| Contact (PLC)                            | `f32`/`f32`   | 4 983                        | 4 600               | not measured                |                    |
| Contact with couplings (PLC with `Tied`) | `f32`/`mixed` | 19 230                       | 13 000              | not measured                |                    |

The final runs agree with the rule: with 8 threads, the `f32` solver is slower at 3.5k (0.73 to 0.87) and faster from 20k (1.9 to 2.3). The `mixed` solver is slower at 3.5k (0.70 to 0.78) and is 1.00 (E) and 1.13 (P) at 20k. Thus with 8 threads, the break-even of the `mixed` solver is near 20 000 DOF for E and near 15 000 DOF for P in the final runs. The rule uses 20 000 DOF for the `mixed` solver with 2 or more threads, and not the estimate of the table. With 1 thread, PL is 1.15 times faster at 3.5k and E is 1.32 times faster at 20k, thus the rule keeps 10 000 DOF for the `mixed` solver and 3 500 DOF for the `f32` solver.

## Limits and open points

| Item                 | Fact                                                                                                                                                                                                                                                                                                                                                             |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GPU memory           | Each buffer must be smaller than the buffer binding limit of the adapter. The device requests the limits of the adapter. If the element data or the matrix lists are larger, the core uses the `cpu` tangent or the `mixed` solver (fallback). The largest measured mesh is 203 313 DOF on a 16 GB GPU. Larger meshes and GPUs with less memory are not measured |
| Devices not measured | Mobile GPUs, integrated GPUs, other GPU vendors, Firefox and Safari. The break-even points are from one desktop machine. A slower GPU or a faster CPU moves them to larger meshes                                                                                                                                                                                |
| First GPU solve      | `initGpu` (device and pipeline compile) takes 0.37 to 0.43 s in each new worker (median of the final runs, new browser profile for each run). The app does it when the user turns on the option, not in the solve                                                                                                                                                |
| Fallbacks            | No GPU, a lost device, buffers larger than the limits, a failed `f32` setup and a GPU failure in a step go to `mixed` or to the CPU. The tests check them with test switches. The final runs have no fallback. A real GPU failure in the browser was not seen                                                                                                    |
| Readback wait        | The native readback waits for the GPU without a time limit. A GPU that stops without an error does not end the wait                                                                                                                                                                                                                                              |
| Native tests         | The NVIDIA driver can block when one thread destroys its device while other threads of the same process use their devices. The GPU unit tests open one device at a time (`gpu::test::open`). The app and the bench use one device for each worker, so this does not apply to them                                                                                |
| `mixed` tangent      | No gain (0.94 to 1.03 of `cpu`). It is only an override in the Advanced section                                                                                                                                                                                                                                                                                  |
| Noise                | Short GPU runs (total below 2 s) have a spread of up to 33 % between runs. Compare these sizes with care                                                                                                                                                                                                                                                         |
