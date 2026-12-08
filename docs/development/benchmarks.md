# Benchmarks

This study measures the multi-thread speed-up of meshing and of the nonlinear solve, and records the changes that make the speed-up better.

## Case

| Item      | Value                                                                                                          |
| --------- | -------------------------------------------------------------------------------------------------------------- |
| Part      | `assets/cylinder.stl`                                                                                          |
| Mesh      | `Part::mesh` with a wall of 1.2 mm and an infill of 20 %, then 3 passes of `Part::refine`. `Params::default()` |
| Solve     | One solve after each mesh (4 solves). Large rotation, large strain and plasticity are on                       |
| Material  | E = 3 500 MPa, ν = 0.36, yield stress 50 MPa, hardening 100 MPa                                                |
| Load      | Face 0 is fixed. A force of 6 000 N on face 1 causes plastic flow (maximum plastic strain 0.08)                |
| Last mesh | 6 406 nodes, 2 928 TET10, 273 prisms, 173 pyramids (19 218 DOF)                                                |

The release test `parallel_phase_times` in `crates/core/tests/parallel.rs` runs the case in a Rayon pool of `FEATHER_THREADS` threads:

```sh
FEATHER_THREADS=8 cargo test --release -p feather-core --features threads --test parallel -- --ignored --nocapture
```

`feather_core::par::phase` adds the wall time of each phase. The phases are:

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
- 3 runs for each thread count (5 runs at 8 threads for the re-checks). The table gives the minimum.
- The run-to-run noise is 0.4 % at 1 thread and up to 4 % at 8 threads. A change is kept only if its gain is larger than the noise and the results do not change.
- Each change is measured alone against the state before it.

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

| #   | Change                                                                                                                | Isolated result                                                                                          | Decision |
| --- | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | -------- |
| 1   | `for_chunks` runs in parallel when there is more than one chunk. The nonlinear element loops use chunks of 8 elements | Total 24.20 to 10.34 s. Element kernels 16.9 to 3.2 s. A chunk of 32 gave 4.4 s, a chunk of 2 gave 3.3 s | Kept     |
| 2   | Make the matrix pattern and the element colors one time for each solve, not for each Newton iteration                 | Total 24.04 to 22.97 s at 1 thread, 10.34 to 9.55 s at 8 threads                                         | Kept     |
| 3   | Scatter of the nonlinear element matrices with `scatter_colored_with_chunk` (chunks of 8 in each color)               | Scatter 0.69 to 0.33 s (re-check)                                                                        | Kept     |
| 4   | Mat-vec in chunks of 768 DOF, not 12 288                                                                              | No change alone: the 19 218 DOF are below the serial limit                                               | With 5   |
| 5   | `for_chunks_mut`, `for_chunks_mut2` and `map_reduce` use the same rule as change 1                                    | pcg 2.73 to 1.60 s, total 9.35 to 8.10 s. The cheap vector operations became 0.1 s slower                | Kept     |
| 6   | Column Jacobi apply in chunks of 256 blocks, not 4 096                                                                | pcg 1.42 to 1.18 s (re-check)                                                                            | Kept     |
| 7   | Coarse matrix in chunks of 64 rows, column Jacobi inverses in chunks of 256 blocks                                    | Preconditioner 1.01 to 0.52 s (re-check)                                                                 | Kept     |
| 8   | Mat-vec in chunks of 192 DOF (64 rows)                                                                                | pcg 1.50 to 1.22 s (re-check). 96 DOF gave no more gain                                                  | Kept     |
| 9   | Serial path when the pool has one thread                                                                              | 23.46 to 23.36 s at 1 thread (0.4 %, in the noise)                                                       | Dropped  |
| 10  | Keep the serial limit for chunks of 4 096 or more, so that cheap vector operations on small vectors stay serial       | 7.21 s against 7.12 s without it, slower in 5 of 5 alternated pairs                                      | Dropped  |

All the kept changes give the same result with 1, 2, 4 and 8 threads, and the same result as the baseline. The chunks have a fixed size, and `map_reduce` combines them in chunk order. Each colored scatter writes disjoint entries in one color, and the colors run in sequence.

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

## Acceleration harness

The SIMD and GPU study ([plan](acceleration-plan.md)) uses one harness for the native runs and the browser runs. `feather_core::bench::run` (`crates/core/src/bench.rs`) meshes `assets/cylinder.stl` and solves one case at one size. It returns one JSON record. The native runner and the browser runner use the same function, so the cases are the same.

### Cases and sizes

The material, the fixed face 0 and the force of 6 000 N on face 1 are the same as in [Case](#case). The wall is 1.2 mm and the infill is 20 %.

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

`scripts/bench.ts` takes the lock for each run, not for all of the matrix. Thus other agents can build between the runs. Set `FEATHER_LOCK` to the shared lock file (default `/tmp/feather-bench.lock`).

### Run

One native run (the record goes to standard output, or is added to the file `FEATHER_OUT`):

```sh
FEATHER_CASE=PL FEATHER_SIZE=20k FEATHER_THREADS=8 FEATHER_VARIANT=baseline \
  flock "$FEATHER_LOCK" cargo test --release -p feather-core --features threads --test bench -- --ignored --nocapture
```

The browser runs use a production build with the extra page `bench.html`. `FEATHER_BENCH=1` adds the page. The normal build does not have it.

```sh
FEATHER_BENCH=1 flock "$FEATHER_LOCK" pnpm build
```

The matrix (default: all cases, all sizes, 1 and 8 threads, 3 runs) adds one JSON line for each run to `<out>/<platform>-<variant>.jsonl`:

```sh
node scripts/bench.ts native --cases PL --sizes 20k,50k --threads 8 --runs 3 --variant simd --out perf/results/w1
node scripts/bench.ts browser --cases PL --sizes 20k --threads 1,8 --variant simd --out perf/results/w1
```

### GPU tangent

`--tangent cpu|f32|mixed` (default `cpu`) sets the [element tangent variant](../architecture/gpu.md#variants). With `f32` or `mixed`, the variant name gets the suffix `-f32` or `-mixed`, thus the records go to `<platform>-<variant>-<tangent>.jsonl`. The linear case E has no Newton tangent and always uses the CPU, thus the GPU runs skip E.

The native runner reads `FEATHER_TANGENT` and needs the features `threads,gpu`:

```sh
FEATHER_CASE=PL FEATHER_SIZE=20k FEATHER_THREADS=8 FEATHER_TANGENT=f32 \
  flock "$FEATHER_LOCK" cargo test --release -p feather-core --features threads,gpu --test bench -- --ignored --nocapture
```

The browser runs need both packages with the `gpu` feature. The normal app build does not have it.

```sh
flock "$FEATHER_LOCK" wasm-pack build crates/core --target web --no-pack -- --features gpu
FEATURES=gpu flock "$FEATHER_LOCK" bash scripts/build-threads.sh
FEATHER_BENCH=1 flock "$FEATHER_LOCK" pnpm exec vite build
node scripts/bench.ts browser --cases PL --sizes 20k --threads 8 --tangent mixed --variant gpu --out perf/results/w3
```

The worker calls `initGpu` once, then `benchRunAsync`. Without the `gpu` feature, it stops with an error.

### GPU solver

`--solver cpu|mixed|f32` (default `cpu`, native `FEATHER_SOLVER`) sets the [V-cycle of the linear solves](../architecture/gpu.md#v-cycle). With `mixed`, the variant name gets the suffix `-solver-mixed`, and the record has `"solver":"mixed"`. The option also applies to case E. `mixed` can be used with each `--tangent` value. `f32` is the [f32 solver](../architecture/gpu.md#f32-solver). It needs `--tangent f32`, and with another tangent it is the same as `mixed`:

```sh
node scripts/bench.ts native --cases EL,PL --sizes 200k --threads 8 --tangent f32 --solver mixed --variant gpu --out perf/results/w4
```

The phase `mg gpu` is in `pcg preconditioner`. `gpu matrix` and `gpu upload` are in `preconditioner`. With `f32`, `gpu system` is the setup of the matrix pattern on the GPU (once for each solve), and `pcg` is the full GPU PCG.

After a run that is longer than `--long-run` seconds (default 120), the next runs of the same case, size and thread count are skipped.

The browser runner serves `dist/` with the cross-origin isolation headers. It starts `chrome-headless-shell` (`--chrome`, default in the Playwright cache) with WebGPU on Vulkan, and drives it with the DevTools protocol. A new browser profile in `/tmp` is used for each run, or the directory `FEATHER_PROFILE` when it is set. The runner removes `DISPLAY` from the browser environment, because with an X display that is not available, the browser has no WebGPU adapter. The page runs the case in a Web Worker: 1 thread uses `pkg`, more threads use `pkg-threads`. The runner stops if the page is not cross-origin isolated.

Compare two result files. The table gives the minimum time of each phase, the ratio and the noise of the first file (the largest time over the minimum), then the relative difference of the check values:

```sh
node scripts/bench.ts compare perf/results/w0-baseline/native-baseline.jsonl perf/results/w1/native-simd.jsonl
```
