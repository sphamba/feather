# Plan: SIMD and GPU acceleration study

## Goal

Measure the speed gain of Wasm SIMD (`simd128`) and of a GPU path (wgpu, WebGPU backend) for each part of the solve and of the mesh. Keep each change that gives a gain. Ship the GPU path as an opt-in setting that is off by default.

## Decisions

| Item          | Decision                                                                                                                                                                                                                       |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Branch        | `exp/simd-gpu-perf`, worktree `.claude/worktrees/perf`. Rebase on `dev` and fast-forward `dev` at the end                                                                                                                      |
| Platforms     | Native first (release build, wgpu on Vulkan). Then confirm in headless Chrome on the Linux PC. No mobile measurement                                                                                                           |
| Physics cases | 5 cumulative cases (see [Cases](#cases))                                                                                                                                                                                       |
| Sizes         | `assets/cylinder.stl`, 6 sizes: approx. 2k, 5k, 20k, 50k, 100k and 200k DOF                                                                                                                                                    |
| Threads       | 1 and 8 threads for each variant. GPU variants run the CPU parts at 8 threads                                                                                                                                                  |
| SIMD          | `+simd128` in both Wasm builds. Then hand-written `core::arch::wasm32` code in the top hot spots of the solve and of the mesh                                                                                                  |
| GPU parts     | Element tangent kernels, internal force (residual), inner linear solve, stress recovery, contact search. The mesh stays on the CPU                                                                                             |
| GPU precision | Two variants for each part: `f32` (all of the part in f32 on the GPU) and `mixed` (f32 on the GPU, f64 residual, internal force, plastic state and outer refinement on the CPU). Keep both if the best one depends on the case |
| No GPU        | No WebGL2 path. No double-single emulation. If WebGPU is not available, the setting is disabled and the CPU path runs                                                                                                          |
| Acceptance    | Keep a change only if its gain is larger than the noise, and all tests and the validation cases pass. Rounding differences within the solver tolerances are accepted                                                           |
| Stop gate     | After W3: if the GPU tangent at 200k DOF is not faster than 8 threads with SIMD, both native and in Chrome, stop the GPU waves, then do W7                                                                                     |
| Report        | `perf-report.md` in the main checkout, not committed. The raw results stay next to it                                                                                                                                          |

## Cases

| Case | Elastic | Plastic | Large rotation and strain | Contact |
| ---- | ------- | ------- | ------------------------- | ------- |
| E    | yes     | no      | no                        | no      |
| EL   | yes     | no      | yes                       | no      |
| P    | yes     | yes     | no                        | no      |
| PL   | yes     | yes     | yes                       | no      |
| PLC  | yes     | yes     | yes                       | yes     |

Use the material, supports and load of `docs/development/benchmarks.md`. Scale the load so that P and PL have plastic flow at all sizes. PLC adds a rest or lift support that gives an active contact set.

## Protocol

- Same rules as `docs/development/benchmarks.md`: one run at a time, minimum of 3 runs, noise measured at each thread count, each change measured alone against the state before it.
- Phases: the existing `par::phase` times, plus GPU upload, dispatch and readback times as separate phases.
- Check for each run: Newton iterations, PCG iterations, maximum displacement, maximum von Mises stress, maximum plastic strain. Compare with the f64 CPU baseline.
- Only one measurement or heavy command (build, test, benchmark run) runs at a time on the machine. Each one runs under `flock /tmp/claude-1000/fem/bench.lock`.
- The browser runs use the production build (`pnpm build`) in headless Chrome with the flags that the environment check gives. The page must be cross-origin isolated.

## Waves

Implementations can run in parallel, in separate worktrees, when their changes merge easily. Measurements run one at a time. I check, merge, commit and start the next wave.

| Wave | Content                                                                                                                                                                                                                                                                                                                        | Output                     |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------- |
| W0   | Benchmark harness: case and size generator, native runner (release test, JSON output), browser runner (script that drives headless Chrome on the built app and collects the same JSON). Baseline for 5 cases × 6 sizes × 1 and 8 threads                                                                                       | Harness, baseline numbers  |
| W1   | `+simd128` in `pkg` and `pkg-threads`. Measure in Chrome                                                                                                                                                                                                                                                                       | Build change, numbers      |
| W2   | Profile. Hand-written `f64x2` code in the top hot spots: element kernels, return mapping, BSR mat-vec, Chebyshev, dots and AXPY, predicates, BVH, Delaunay. Measure each alone                                                                                                                                                 | Kept SIMD changes, numbers |
| W3   | wgpu setup behind a Cargo feature: async device in the worker, buffers, readback, native tests. GPU tangent kernels in `f32` and `mixed`. Measure. **Stop gate**                                                                                                                                                               | Prototype, gate decision   |
| W4   | GPU internal force and GPU inner linear solve (BSR mat-vec, Chebyshev, block Jacobi, dots, AXPY, one submit per iteration). The coarse level stays on the CPU                                                                                                                                                                  | Ports, numbers             |
| W5   | GPU stress recovery and GPU contact search                                                                                                                                                                                                                                                                                     | Ports, numbers             |
| W6   | Rule table (DOF and physics to parts on GPU and precision). Solve step: GPU checkbox next to the CPU core count, off by default, disabled when WebGPU is not available. Text that tells what runs on the GPU for the current case. Collapsible advanced section with an override for each part (Auto, CPU, GPU, and precision) | UI, rule table, tests      |
| W7   | Final runs of the kept combination, `perf-report.md`, update of `docs/development/benchmarks.md` and of the build docs, rebase and merge                                                                                                                                                                                       | Report, docs, merge        |

## Out of scope

- GPU meshing.
- WebGL2 and double-single emulation.
- Measurements on iOS and Android. Support on these platforms comes from the WebGPU status only.
