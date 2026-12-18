# Benchmarks

This page tells how to measure the time of the mesh and of the solve. It gives the multi-thread speed-up of the CPU code and the break-even points of the GPU. Refer to [GPU](../architecture/gpu.md) for the GPU code.

## Thread case

| Item      | Value                                                                                                          |
| --------- | -------------------------------------------------------------------------------------------------------------- |
| Part      | `assets/cylinder.stl`                                                                                          |
| Mesh      | `Part::mesh` with a wall of 1.2 mm and an infill of 20 %, then 3 passes of `Part::refine`. `Params::default()` |
| Solve     | One solve after each mesh (4 solves). Large rotation, large strain and plasticity are on                       |
| Material  | E = 3 500 MPa, ν = 0.36, yield stress 50 MPa, hardening 100 MPa                                                |
| Load      | Face 0 is fixed. A force of 6 000 N on face 1 causes plastic flow (maximum plastic strain 0.08)                |
| Last mesh | 6 406 nodes, 2 928 TET10, 273 prisms, 173 pyramids (19 218 DOF)                                                |

The release test `parallel_phase_times` in `crates/core/tests/api/parallel.rs` runs the case in a Rayon pool of `FEATHER_THREADS` threads:

```sh
FEATHER_THREADS=8 cargo test --release -p feather-core --features threads --test api parallel_phase_times -- --ignored --nocapture
```

`feather_core::util::par::phase` adds the wall time of each phase. The phases are:

| Phase          | Content                                                                    |
| -------------- | -------------------------------------------------------------------------- |
| surface        | Size field, feature nodes and surface remeshing                            |
| layer          | Wall layers and frozen core. This includes the volume mesh                 |
| volume mesh    | Delaunay core mesh                                                         |
| assembly       | Nonlinear assembly. The element kernels include the plastic return mapping |
| preconditioner | p-multigrid setup: coarse matrix, Jacobi inverses, λ_max estimate          |
| pcg            | Linear solves of the Newton corrections                                    |
| post           | Stress recovery                                                            |

## Protocol

- Native release build, Intel i7-10700K (8 cores, 16 hardware threads).
- One run at a time, with no other heavy work on the machine.
- 1, 2, 4 and 8 threads.
- 3 runs for each thread count (5 runs at 8 threads for some changes). The table gives the minimum.
- The run-to-run noise is 0.4 % at 1 thread and up to 4 % at 8 threads. A change must give a gain larger than the noise, and the results must not change.
- Measure each change alone against the state before it.

## Baseline

Times in seconds. S is the speed-up, E is the parallel efficiency.

| Phase          | 1     | 2     | 4     | 8     | S8 / E8    |
| -------------- | ----- | ----- | ----- | ----- | ---------- |
| surface        | 0.865 | 0.715 | 0.727 | 0.722 | 1.20 / 15% |
| layer          | 0.537 | 0.536 | 0.538 | 0.537 | 1.00 / 12% |
| assembly       | 18.50 | 18.47 | 18.52 | 18.68 | 0.99 / 12% |
| preconditioner | 1.335 | 1.336 | 1.348 | 1.372 | 0.97 / 12% |
| pcg            | 2.701 | 2.684 | 2.737 | 2.764 | 0.98 / 12% |
| mesh           | 1.438 | 1.288 | 1.301 | 1.296 | 1.11 / 14% |
| solve          | 22.59 | 22.55 | 22.66 | 22.88 | 0.99 / 12% |
| total          | 24.03 | 23.84 | 23.97 | 24.20 | 0.99 / 12% |

The solve did not become faster with more threads. The cause is the serial limit of 20 000 items in the `par` helpers. The case has fewer than 20 000 elements and fewer than 20 000 DOF, so all solver loops ran serially. In the assembly, the element kernels took 16.9 s, the matrix pattern 0.65 s, the element coloring 0.32 s and the scatter 0.89 s.

## Changes

Times at 8 threads unless the row gives the thread count.

| #   | Change                                                                                                                | Isolated result                                                                                          | In the code |
| --- | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ----------- |
| 1   | `for_chunks` runs in parallel when there is more than one chunk. The nonlinear element loops use chunks of 8 elements | Total 24.20 to 10.34 s. Element kernels 16.9 to 3.2 s. A chunk of 32 gave 4.4 s, a chunk of 2 gave 3.3 s | Yes         |
| 2   | Make the matrix pattern and the element colors one time for each solve, not for each Newton iteration                 | Total 24.04 to 22.97 s at 1 thread, 10.34 to 9.55 s at 8 threads                                         | Yes         |
| 3   | Scatter of the nonlinear element matrices with `scatter_colored_with_chunk` (chunks of 8 in each color)               | Scatter 0.69 to 0.33 s                                                                                   | Yes         |
| 4   | Mat-vec in chunks of 768 DOF, not 12 288                                                                              | No change alone: the 19 218 DOF are below the serial limit                                               | With 5      |
| 5   | `for_chunks_mut`, `for_chunks_mut2` and `map_reduce` use the same rule as change 1                                    | pcg 2.73 to 1.60 s, total 9.35 to 8.10 s. The cheap vector operations became 0.1 s slower                | Yes         |
| 6   | Column Jacobi apply in chunks of 256 blocks, not 4 096                                                                | pcg 1.42 to 1.18 s                                                                                       | Yes         |
| 7   | Coarse matrix in chunks of 64 rows, column Jacobi inverses in chunks of 256 blocks                                    | Preconditioner 1.01 to 0.52 s                                                                            | Yes         |
| 8   | Mat-vec in chunks of 192 DOF (64 rows)                                                                                | pcg 1.50 to 1.22 s. 96 DOF gave no more gain                                                             | Yes         |
| 9   | Serial path when the pool has one thread                                                                              | 23.46 to 23.36 s at 1 thread (0.4 %, in the noise)                                                       | No          |
| 10  | Keep the serial limit for chunks of 4 096 or more, so that cheap vector operations on small vectors stay serial       | 7.21 s against 7.12 s without it, slower in 5 of 5 alternated pairs                                      | No          |

All the changes in the code give the same result with 1, 2, 4 and 8 threads, and the same result as the baseline. The chunks have a fixed size, and `map_reduce` combines them in chunk order. Each colored scatter writes disjoint entries in one color, and the colors run in sequence.

## Final

| Phase          | 1     | 2     | 4     | 8     | S8 / E8    |
| -------------- | ----- | ----- | ----- | ----- | ---------- |
| surface        | 0.871 | 0.725 | 0.734 | 0.724 | 1.20 / 15% |
| layer          | 0.540 | 0.542 | 0.550 | 0.534 | 1.01 / 13% |
| assembly       | 17.59 | 9.433 | 5.526 | 3.966 | 4.44 / 55% |
| preconditioner | 1.363 | 0.862 | 0.578 | 0.519 | 2.63 / 33% |
| pcg            | 2.954 | 1.943 | 1.337 | 1.183 | 2.50 / 31% |
| mesh           | 1.449 | 1.306 | 1.327 | 1.297 | 1.12 / 14% |
| solve          | 22.00 | 12.33 | 7.540 | 5.765 | 3.82 / 48% |
| total          | 23.45 | 13.64 | 8.909 | 7.093 | 3.31 / 41% |

The total at 8 threads is 3.4 times shorter than the baseline.

## Limits

| Area            | Limit                                                                                                                                                                                                 |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Mesh            | 1.3 s at all thread counts, 18 % of the total at 8 threads. Surface remeshing is parallel for each CAD face only, and the cylinder has 3 faces. Wall layers and the Delaunay core are serial          |
| Coarse solve    | About 1 s of pcg at 1 thread, 1.25 times faster at 8 threads. The coarse vectors have about 3 300 DOF, so each step is too small for the start cost of a parallel loop                                |
| Element kernels | 5 times faster at 8 threads. The 8 cores run at a lower clock when all of them are busy                                                                                                               |
| Web             | The times are native. A parallel loop starts more slowly on the web. If small meshes become slower in the app, set a minimum work for each parallel loop in `par.rs` and measure again in the browser |

## Bench harness

One harness does the native runs and the browser runs. `feather_core::bench::run` (`crates/core/src/bench.rs`) meshes `assets/cylinder.stl` and solves one case at one size. It returns one JSON record. The native runner and the browser runner use the same function, so the cases are the same.

The results of this harness for the SIMD and GPU code are in [Performance](performance.md).

### Cases and sizes

The material, the fixed face 0 and the force of 6 000 N on face 1 are the same as in [Thread case](#thread-case). The load gives plastic flow in P and PL at all sizes, and PLC has an active contact set. The wall is 1.2 mm and the infill is 20 %.

| Case | Large rotation and strain | Plasticity | Contact                                 |
| ---- | ------------------------- | ---------- | --------------------------------------- |
| E    | no                        | no         | no                                      |
| EL   | yes                       | no         | no                                      |
| P    | no                        | yes        | no                                      |
| PL   | yes                       | yes        | no                                      |
| PLC  | yes                       | yes        | "Resting (can lift)" on the side face 2 |
| M    | Only the mesh             |            |                                         |

`Part::setMeshSize` sets `mesh::Params::h_global`. A size name is a global element size. A number in place of the size name is the element size in mm.

| Size | Element size (mm) | DOF     | Nodes  | TET10  | Prisms | Pyramids |
| ---- | ----------------- | ------- | ------ | ------ | ------ | -------- |
| 3.5k | 7.5               | 3 582   | 1 194  | 227    | 240    | 0        |
| 5k   | 3.6               | 4 983   | 1 661  | 392    | 312    | 0        |
| 20k  | 1.8               | 19 230  | 6 410  | 2 477  | 600    | 210      |
| 50k  | 1.2               | 47 985  | 15 995 | 6 976  | 1 468  | 256      |
| 100k | 0.9               | 98 157  | 32 719 | 15 261 | 2 916  | 350      |
| 200k | 0.68              | 203 337 | 67 779 | 33 568 | 5 589  | 521      |

A larger element size than 7.5 mm gives the same mesh, because the wall layers set the smallest mesh.

### Record

| Field                                                     | Content                                                                                                                                                                                                           |
| --------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `platform`, `variant`, `commit`, `browser`, `gpu`         | The run. The browser runs also give the browser version and the WebGPU adapter                                                                                                                                    |
| `tangent`, `solver`, `adapter`                            | The tangent and solver variants, and the adapter name that `initGpu` returns (empty when both are `cpu`)                                                                                                          |
| `report`, `init`                                          | The variants that ran after the [fallbacks](../architecture/gpu.md#fallbacks) (GPU build only), and the time of `initGpu` in seconds (browser only)                                                               |
| `case`, `size`, `mesh_size`, `threads`                    | The input                                                                                                                                                                                                         |
| `dof`, `nodes`, `tets`, `prisms`, `pyramids`              | The mesh                                                                                                                                                                                                          |
| `phases`                                                  | The `par::phase` times in s. `layer` includes `volume mesh`. In the linear case E, assembly, preconditioner, pcg and post are the linear solve. `gpu upload`, `gpu dispatch` and `gpu readback` are in `assembly` |
| `counts`                                                  | The number of calls of each phase, and `pcg iterations` (the PCG and GMRES iterations of the linear solves)                                                                                                       |
| `mesh`, `solve`, `total`                                  | Wall times in s. `mesh` includes the STL import                                                                                                                                                                   |
| `newton`, `pcg`                                           | The number of linear solves (one for each Newton correction and each contact step) and the number of PCG iterations                                                                                               |
| `kernels`                                                 | Native only: the PCG mat-vec, Chebyshev and vector operation times of `pcg::kernel_timing`                                                                                                                        |
| `max_displacement`, `max_von_mises`, `max_plastic_strain` | The check values                                                                                                                                                                                                  |
| `load_fraction`, `open_faces`                             | The solved load fraction, and the lift faces that are fully open                                                                                                                                                  |

### Lock

Other work on the machine changes the times. Each run and each heavy command (`cargo build`, `cargo test`, `wasm-pack`, `pnpm build`, a profiler) must hold the shared lock file:

```sh
flock "$FEATHER_LOCK" cargo build --release
```

`scripts/bench.ts` takes the lock for each run, not for all of the matrix. Thus other work can run between the runs. `--lock` sets the file. Set `FEATHER_LOCK` to the shared lock file (default `/tmp/feather-bench.lock`).

### Run

One native run (the record goes to standard output, or is added to the file `FEATHER_OUT`). `FEATHER_TANGENT` and `FEATHER_SOLVER` set the [GPU variants](#gpu-variants), and need the features `threads,gpu`:

```sh
FEATHER_CASE=PL FEATHER_SIZE=20k FEATHER_THREADS=8 FEATHER_VARIANT=baseline \
  flock "$FEATHER_LOCK" cargo test --release -p feather-core --features threads --test api bench_case -- --ignored --nocapture
FEATHER_CASE=PL FEATHER_SIZE=20k FEATHER_THREADS=8 FEATHER_TANGENT=f32 FEATHER_SOLVER=f32 \
  flock "$FEATHER_LOCK" cargo test --release -p feather-core --features threads,gpu --test api bench_case -- --ignored --nocapture
```

The browser runs use a production build with the extra page `bench.html`. `FEATHER_BENCH=1` adds the page. The normal build does not have it. `pnpm build` builds the two packages with the `gpu` feature (refer to [build](build.md#scripts)).

```sh
FEATHER_BENCH=1 flock "$FEATHER_LOCK" pnpm build
```

After a change of the Rust code only, this is sufficient:

```sh
flock "$FEATHER_LOCK" pnpm wasm
flock "$FEATHER_LOCK" pnpm wasm:threads
FEATHER_BENCH=1 flock "$FEATHER_LOCK" pnpm exec vite build
```

The matrix (default: all cases, all sizes, 1 and 8 threads, 3 runs) adds one JSON line for each run to `<out>/<platform>-<variant>.jsonl`. The native runner runs `cargo test` for each run, thus it builds the code again after a change:

```sh
node scripts/bench.ts native --cases PL --sizes 20k,50k --threads 8 --runs 3 --variant simd --out perf/results/simd
node scripts/bench.ts browser --cases PL --sizes 20k --threads 1,8 --variant simd --out perf/results/simd
```

After the first run, a run with a total time longer than `--long-run` seconds (default 120) stops the next runs of the same case, size and thread count.

The browser runner serves `dist/` with the cross-origin isolation headers. It starts `chrome-headless-shell` (`--chrome`, default in the Playwright cache) with WebGPU on Vulkan, and drives it with the DevTools protocol. A new browser profile in `/tmp` is used for each run, or the directory `FEATHER_PROFILE` when it is set. The runner removes `DISPLAY` from the browser environment, because with an X display that is not available, the browser has no WebGPU adapter. The page runs the case in a Web Worker: 1 thread uses `pkg`, more threads use `pkg-threads`. The runner stops if the page is not cross-origin isolated. The worker calls `initGpu` once before a GPU run, then `benchRunAsync`.

Compare two result files. The table gives the minimum time of each phase, the ratio and the noise of the first file (the largest time over the minimum), then the relative difference of the check values:

```sh
node scripts/bench.ts compare perf/results/a/native-baseline.jsonl perf/results/b/native-simd.jsonl
```

### GPU variants

| Option                      | Native            | Values                | Function                                                                                                                                                                                                               |
| --------------------------- | ----------------- | --------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--tangent` (default `cpu`) | `FEATHER_TANGENT` | `cpu`, `f32`, `mixed` | The [element tangent variant](../architecture/gpu.md#variants). Case E is linear and has no Newton tangent, thus a run with a GPU tangent skips E                                                                      |
| `--solver` (default `cpu`)  | `FEATHER_SOLVER`  | `cpu`, `mixed`, `f32` | The [linear solve](../architecture/gpu.md#v-cycle). It also applies to case E. `f32` is the [f32 solver](../architecture/gpu.md#f32-solver) and needs `--tangent f32`. With another tangent, it is the same as `mixed` |

A GPU variant adds the suffix `-<tangent>` (when it is not `cpu`) and `-solver-<solver>` (when it is not `cpu`) to the variant name. For example, `--variant gpu --tangent f32 --solver f32` writes `<platform>-gpu-f32-solver-f32.jsonl`. The record field `report` gives the variants that ran after the fallbacks.

```sh
node scripts/bench.ts browser --cases EL,PL --sizes 20k,100k --threads 8 --tangent f32 --solver f32 --variant gpu --out perf/results/gpu
node scripts/bench.ts browser --cases E --sizes 20k,100k --threads 8 --solver mixed --variant gpu --out perf/results/gpu
```

| Phase                                        | Content                                                                           |
| -------------------------------------------- | --------------------------------------------------------------------------------- |
| `gpu upload`, `gpu dispatch`, `gpu readback` | The GPU tangent. They are in `assembly`                                           |
| `gpu matrix`, `gpu upload`                   | The GPU matrices of the `mixed` solver. They are in `preconditioner`              |
| `mg gpu`                                     | The GPU V-cycle of the `mixed` solver. It is in `pcg preconditioner`              |
| `gpu system`                                 | The `f32` solver: the setup of the matrix pattern on the GPU, once for each solve |
| `pcg`                                        | With the `f32` solver, the full PCG on the GPU                                    |

### GPU protocol

- One run at a time, under the lock, with no other heavy work on the machine.
- 3 runs for each case, size, thread count and variant, or 1 run when a run is longer than 120 s. The tables give the median.
- Compare each GPU variant with `cpu`/`cpu` on the same platform and thread count. The check values (load fraction, maximum displacement, maximum von Mises stress, maximum plastic strain) must agree within the solver tolerances, and `report` must have no unexpected fallback.
- The number of Newton steps can change between platforms and variants, because the adaptive load steps follow another path after a small difference. Then compare the time for each linear solve.
- The browser runs are the reference for the app: headless Chrome on a production build, cross-origin isolated.

### GPU break-even

The minimum DOF counts of the app rule (`GPU_MIN_DOFS` in `src/engine/gpu.ts`, refer to [GPU](../architecture/gpu.md#app)) come from the bench cases in headless Chrome 159 on an i7-10700K with an NVIDIA GeForce RTX 5070 Ti (driver 620.73.04). "Measured" is the smallest measured size at which the GPU variant is faster than `cpu`/`cpu`. "Estimate" is the crossover from a linear interpolation of the speed-up in log(DOF).

| Case type                                 | GPU variant (tangent/solver) | 8 threads: measured | 8 threads: estimate | 1 thread: measured    | 1 thread: estimate |
| ----------------------------------------- | ---------------------------- | ------------------- | ------------------- | --------------------- | ------------------ |
| Linear (E)                                | `cpu`/`mixed`                | 19 230              | 12 000              | 19 230                | 10 000             |
| Nonlinear with large deformation (EL, PL) | `f32`/`f32`                  | 4 983               | 4 500               | 3 582 (model minimum) | below 3 600        |
| Nonlinear without large deformation (P)   | `f32`/`mixed`                | 19 230              | 12 000              | not measured          | as linear          |
| Nonlinear with contact (PLC)              | `f32`/`f32`                  | 4 983               | 4 600               | not measured          | as nonlinear       |
| Nonlinear with contact and couplings      | `f32`/`mixed`                | 19 230              | 13 000              | not measured          | as linear          |

The rule uses the `f32` solver from 5 000 DOF (3 500 DOF with 1 thread), and the `mixed` solver from 20 000 DOF (10 000 DOF with 1 thread). With 8 threads, the `mixed` solver gives only 1.00 (E) and 1.13 (P) of the `cpu` speed at 19 230 DOF in the final runs, thus the rule uses 20 000 DOF and not the estimate. To measure the break-even again, run each case at 3.5k, 5k, 20k, 50k and 100k with `cpu`/`cpu` and with the variant of the rule, at 1 and 8 threads.
