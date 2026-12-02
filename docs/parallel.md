# Multi-core meshing and solving

The mesher and the solver run on one core in the Web Worker. This plan uses all the cores of the device, on desktop computers and on modern phones. The solver is first, because its hot loops are already independent for each row, element or node. The mesher is second, and it uses the same thread pool and the same parallel helpers.

## 1. Platform

| Item        | Decision                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Threads     | WebAssembly threads: a shared `WebAssembly.Memory` and a pool of Web Workers that run the same module. Rayon on top, with `wasm-bindgen-rayon` to start the pool from the existing core worker                                                                                                                                                                                                                                                                                                                                                                 |
| Isolation   | Shared memory needs a cross-origin isolated page (`crossOriginIsolated === true`). GitHub Pages cannot set the COOP and COEP headers, so the service worker of the app (`src/sw.js`, refer to `docs/development.md`) adds them to each response. It sets `Cross-Origin-Embedder-Policy: require-corp`, because Safari does not support `credentialless`. The first visit reloads the page once, so that the service worker controls it. Supported: Chrome Android 88+, Safari iOS 15.2+, desktop browsers. The dev server sets the headers in `vite.config.ts` |
| Two builds  | `pkg` (single thread, as now) and `pkg-threads` (atomics, bulk memory, `build-std`). The core worker loads `pkg-threads` when `crossOriginIsolated` and `SharedArrayBuffer` exist and the shared memory can be made. Else it loads `pkg`. The Rust code is the same; a `threads` Cargo feature selects the pool                                                                                                                                                                                                                                                |
| Toolchain   | `pkg-threads` needs pinned `nightly-2025-11-20` with `rust-src`, `-Z build-std=std,panic_abort` and `-C target-feature=+atomics,+bulk-memory`. The pin is for that build only. The tests, clippy and `pkg` stay on stable. No stable alternative exists now. Since nightly 2025-10-03, the linker also needs `--shared-memory`, `--import-memory`, the TLS exports and `--max-memory=4294967296`. `scripts/build-threads.sh` has the full command. The threaded package keeps its `package.json`, which Vite needs for the pool worker import                  |
| Pool start  | `initThreadPool` runs in the core worker, not on the main thread. The P1 spike passed on headless Chromium 145 and Firefox 148: a sum on 4 threads from the Vite module worker completed under `require-corp`. Safari still needs a manual check                                                                                                                                                                                                                                                                                                               |
| Pool size   | `min(navigator.hardwareConcurrency, 8)`, minus 1 for the core worker, at least 1. Safari reports only 4 or 8, and Chrome reports the logical cores (with the efficiency cores), so the value is an upper limit. On a phone, at most 4 workers. A setting "Use N cores" in an advanced view. Ceiling: no thermal adaptation. Upgrade: measure the time of each chunk and decrease the pool                                                                                                                                                                      |
| Memory      | The shared memory must declare a maximum, and no fixed value is safe on all devices. Desktop: 4 GiB (the wasm32 limit), then 1 GiB if it fails. Phone: 1 GiB first (iPhones failed with 2 GiB, and iOS has a soft limit of about 1.5 GB for each tab), then 512 MiB, then the single-thread build. The mesh and DOF limits of `PLAN.md` section 8.1 use the maximum that was allocated                                                                                                                                                                         |
| Main thread | Unchanged. The pool lives under the core worker, so `Atomics.wait` is allowed and the UI does not block                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| Stop        | With the threaded build, a large rotation solve reads a shared stop flag in its progress callback and keeps the last converged load step. The other solves terminate the core worker as now. Without isolation, Stop still terminates the core worker                                                                                                                                                                                                                                                                                                          |

## 2. Shared helpers

A new module `crates/core/src/par.rs`. All the parallel code uses only these functions, so the code is the same with and without the `threads` feature (without it, they are plain loops).

| Helper                                | Use                                                                                                     |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `for_chunks(len, chunk, f)`           | Independent work on index ranges: mat-vec rows, axpy, element matrices, stress recovery, quality checks |
| `map_reduce(len, chunk, map, reduce)` | Sums and maxima: dot products, norms, residuals, the minimum dihedral angle                             |
| `scatter_colored(colors, f)`          | Work that adds into shared nodes: the assembly and the nodal averaging. Each color has no shared node   |
| `color_elements(cells)`               | A greedy coloring of the elements so that no two elements of one color share a node                     |

| Rule          | Decision                                                                                                                                                                                                                                   |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Deterministic | The chunks have a fixed size (not the pool size), and `map_reduce` combines the chunk results in chunk order. Thus the result is the same bit for bit with 1, 2 or 8 threads. The tests compare the threaded and the serial result exactly |
| Small work    | The helpers run serially when the work has only one chunk. The caller sets the chunk size from the cost of one item, because the start cost of a parallel loop is about 10 to 50 µs on the web. See `docs/parallel-performance.md`         |
| Native        | `cargo test` with the `threads` feature uses Rayon with native threads, so the parallel code is tested without a browser                                                                                                                   |

## 3. Solver (first)

| Stage          | Change                                                                                                                                                                                                                                                                                                         | Expected speedup on 4 cores |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------- |
| Mat-vec        | `BsrMatrix::mat_vec_into`: `for_chunks` over the block rows. Each row writes only its own 3 values                                                                                                                                                                                                             | 2.5 to 3.5× (memory bound)  |
| Vector ops     | Dot products, norms and axpy in `solver/pcg.rs` and `solver/chebyshev.rs`: `map_reduce` and `for_chunks`. The constraint projection: `for_chunks` over the nodes                                                                                                                                               | 2 to 3×                     |
| Preconditioner | The p-multigrid prolongation and restriction (`solver/pmg.rs`): `for_chunks` over the coarse nodes (gather form, so no shared writes). The Chebyshev smoother uses the parallel mat-vec. Ceiling: the coarse direct solve stays serial. Upgrade: a parallel coarse solve if it gets more than 20 % of the time | 2 to 3×                     |
| Assembly       | `assemble` and `assemble_skin`: compute the element matrices with `for_chunks` into a buffer, then add them with `scatter_colored`. The same for the coarse matrix and for the geometric stiffness of `docs/buckling.md`                                                                                       | 3×                          |
| Post           | The stress recovery, the safety values and the nodal averaging (`fem/post.rs`): the same pattern as the assembly                                                                                                                                                                                               | 3×                          |
| Contact        | The loop is unchanged. The gap and force checks for each node use `for_chunks`                                                                                                                                                                                                                                 | Small                       |

## 4. Mesher (second)

The Delaunay mesher of `docs/mesh_delaunay.md` has stages with independent work and stages that change one shared mesh.

| Stage                                    | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Stage 3, surface remeshing               | The feature edges are locked, so each STL face is remeshed alone: `for_chunks` over the faces, with the largest faces first. The face meshes are joined at the locked edge nodes. This is the largest gain on parts with many faces                                                                                                                                                                                                                                                                                                                      |
| Size field and BVH                       | The size at the points and the BVH of each face: `for_chunks`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Quality and checks                       | The dihedral angles, the volume check and the warnings: `map_reduce`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| TET10 midside nodes                      | The edge list is made serially, the projection of each midside node to the surface uses `for_chunks`                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Smoothing                                | Block Gauss-Seidel in node order. `for_chunks_mut` computes the moves of all the nodes of a block from the same positions. Then each node in the block takes its move in order. A node computes its move again if a node of its tetrahedra moved earlier in the block or if the sign of the volume error changed. Thus the mesh is the same bit for bit with 1, 2, 4 or 8 threads                                                                                                                                                                        |
| Feature separation                       | Build the first scan with `map_reduce` over fixed tet chunks. After each bisection, update only the changed element and edge contributions. Keep the candidate sort deterministic                                                                                                                                                                                                                                                                                                                                                                        | Fewer full scans, parallel first scan |
| Delaunay insertion, recovery, refinement | Serial. The point location walks from the last new tetrahedron. A tetrahedron that does not conflict with the new point gets a mark, so the cavity search does not test it again. A hash map on the base edges joins the new faces. Refinement finds the encroaching surface triangles with a grid. Ceiling: one shared cavity structure. Upgrade: divide the box into octants with a layer of locked points, mesh each octant in parallel and join them. Do this only if the serial stages take more than half of the mesh time after the other changes |

## 5. Measurement

- [x] A `bench` page or test that prints the time of each stage (surface, Delaunay, refine, TET10, assembly, PCG, post) with 1, 2, 4 and 8 threads, for the bracket and one large part (about 300,000 tets).
- [x] The solve progress shows the core count ("Solving on 6 cores").
- [ ] The advanced view shows the stage times.
- [ ] Target: on a 4-core phone, 2× or more for the solve and 1.5× or more for the mesh. On an 8-core desktop, 4× or more for the solve.

The ignored `release_dot_benchmark` test measures `pcg::dot` through `map_reduce`. It runs 24 dot products on two vectors of 8,000,000 values. The native release result is below. Run it with `cargo test --release --features threads release_dot_benchmark -- --ignored --nocapture`.

| Threads |      Time | Speedup |
| ------: | --------: | ------: |
|       1 | 122.23 ms |   1.00× |
|       4 | 120.29 ms |   1.02× |

This single dot product does not reach the solve target. The solve measurements follow.

The ignored `release_thread_scaling_benchmark` tests in `bracket.rs` and `cantilever.rs` measure native stable release builds with the `threads` feature. Total time includes assembly, load and support construction, preconditioner construction and PCG. It excludes meshing and post-processing. The table gives one run on a 16-core host.

| Case                               |          1 thread |         2 threads |         4 threads |         8 threads |
| ---------------------------------- | ----------------: | ----------------: | ----------------: | ----------------: |
| Bracket, 283 tets                  | 114.96 ms (1.00×) | 122.18 ms (0.94×) | 114.13 ms (1.01×) | 113.42 ms (1.01×) |
| Cantilever `nz = 17`, 294,780 tets |  253.44 s (1.00×) |  221.69 s (1.14×) |  171.56 s (1.48×) |  139.19 s (1.82×) |

The bracket is below every parallel threshold. The large case has 1,253,175 DOFs and takes 99 iterations at every thread count.

The ignored `release_stage_timing_benchmark` test measures the large case at 1 and 8 threads. These stage times are seconds from one native release run with the timing wrappers active.

| Threads | Iterations | Assembly | Coarse matrix | PCG mat-vec | Chebyshev | Coarse solve | Vector ops | Post |
| ------: | ---------: | -------: | ------------: | ----------: | --------: | -----------: | ---------: | ---: |
|       1 |         99 |    20.91 |          0.84 |        8.16 |     58.07 |        81.85 |      41.02 | 1.80 |
|       8 |         99 |     2.72 |          0.19 |        4.28 |     30.03 |        42.26 |      24.31 | 0.93 |

PCG mat-vec includes only the outer PCG product. Chebyshev and coarse solve exclude nested categories, so these columns are additive apart from untimed work. The coarse solve and Chebyshev smoother take most of the time. Memory-bandwidth-bound mat-vec and vector work limit their speedup to about 2×.

### Mesh stages

The ignored `release_mesh_stage_benchmark` test measures the Delaunay mesher and TET10 conversion. Run it with `cargo test --release --features threads --test mesh release_mesh_stage_benchmark -- --ignored --nocapture --test-threads=1`.

The large cube uses `h_global = diagonal / 67` and has 304,851 tets. Times are from one native release run, in milliseconds. Quality excludes smoothing. The total includes feature sampling and TET10. Before parallelization, the serial surface stage took 454.7 ms on the bracket and 2,987.5 ms on the large cube.

| Case       | Threads | Size/BVH | Surface | Insert | Recover |  Refine | Quality | Smooth | Separate | Checks | TET10 |   Total | Speedup |
| ---------- | ------: | -------: | ------: | -----: | ------: | ------: | ------: | -----: | -------: | -----: | ----: | ------: | ------: |
| Bracket    |       1 |    104.4 |   553.4 |   14.2 |     6.7 |    61.0 |   140.5 |  130.2 |     26.8 |    6.5 |  38.9 | 1,085.5 |   1.00× |
| Bracket    |       2 |    101.7 |   365.6 |   14.0 |     7.0 |    61.8 |   137.6 |   85.6 |     23.9 |    5.3 |  34.5 |   838.5 |   1.29× |
| Bracket    |       4 |    102.6 |   156.1 |   13.8 |     6.8 |    66.9 |   138.7 |   60.0 |     20.8 |    4.6 |  31.8 |   603.0 |   1.80× |
| Bracket    |       8 |    102.8 |   105.2 |   12.8 |     6.7 |    57.7 |   136.5 |   50.7 |     21.1 |    4.6 |  33.5 |   532.8 |   2.04× |
| Large cube |       1 |      6.3 | 3,275.6 |   94.1 |    49.9 | 1,049.8 | 2,434.9 |   82.9 |    228.3 |  132.5 | 576.0 | 7,984.8 |   1.00× |
| Large cube |       2 |      6.3 | 1,712.0 |   93.2 |    48.0 | 1,055.7 | 2,387.2 |   64.1 |    153.4 |  107.4 | 573.9 | 6,229.8 |   1.28× |
| Large cube |       4 |      6.3 | 1,133.7 |   93.0 |    47.6 | 1,037.8 | 2,387.3 |   56.5 |    109.3 |   93.0 | 549.9 | 5,529.6 |   1.44× |
| Large cube |       8 |      6.6 |   672.1 |   91.4 |    49.2 | 1,029.8 | 2,371.9 |   65.6 |     94.3 |   87.9 | 548.8 | 5,026.7 |   1.59× |

Feature separation uses an incremental scan after the first full scan. Hash maps count the shared connectors and mesh edges. The first scan uses fixed chunks of 4096 tets. The complete candidate sort keeps the result independent of the thread count.

Times are from one native release run before the change and one after it, in milliseconds. Total time includes the other mesh stages and run-to-run variation.

| Case       | Threads | Separate before | Separate after | Total before | Total after |
| ---------- | ------: | --------------: | -------------: | -----------: | ----------: |
| Bracket    |       1 |           842.9 |           17.2 |      1,993.1 |     1,175.6 |
| Bracket    |       4 |           833.2 |           16.8 |      1,564.3 |       743.4 |
| Large cube |       1 |           285.8 |          231.1 |     16,086.6 |    16,843.2 |
| Large cube |       4 |           282.7 |          110.2 |     13,915.1 |    13,651.0 |

On the 16-core host with 8 threads, the mesh is 2.04× faster on the bracket and 1.59× faster on the large cube. With 4 threads, the speedups are 1.80× and 1.44×. Delaunay insertion, recovery and refinement stay serial. Feature separation keeps serial bisections. Smoothing is parallel and gives the same mesh for each thread count. On the large cube, the quality stage (without smoothing) and the surface stage take most of the time.

## 6. Tasks

- [x] `crates/core/Cargo.toml`: `rayon` and `wasm-bindgen-rayon` as optional dependencies under the `threads` feature.
- [x] `crates/core/src/par.rs`: the helpers of section 2, and `initThreadPool` in `api.rs` under the feature.
- [x] `package.json` and `.github/workflows/pages.yml` and `ci.yml`: the `pkg-threads` build with the pinned nightly. `vite.config.ts`: the COOP and COEP headers for the dev server and the preview. The service worker `src/sw.js` and its registration in `src/main.ts`.
- [x] `src/core.worker.ts`: the choice of the build, the memory fallback, the pool start, the core count in the progress.
- [x] `crates/core/src/fem/assembly.rs`, `fem/post.rs`, `solver/pcg.rs`, `solver/chebyshev.rs`, `solver/pmg.rs`: section 3.
- [x] `crates/core/src/mesh/surface.rs`, `size.rs`, `quality.rs`, `tet10.rs`: section 4.

## 7. Tests

- [x] `par.rs`: `map_reduce` gives the same sum bit for bit with 1 and 8 threads on 1,000,000 random values. `color_elements` gives colors with no shared node.
- [x] Solver: the bracket displacement and stress with the `threads` feature and 4 threads are equal bit for bit to the serial result. The same for the contact case and the skin case.
- [x] Mesher: the bracket mesh and the bracket wall layer mesh with 1, 2, 4 and 8 threads are equal to the serial meshes (the same nodes and cells in the same order).
- [x] Worker: without `crossOriginIsolated`, the worker loads `pkg` and the solve works. With a failed 1 GiB allocation, the worker tries 512 MiB, then `pkg`.
- [ ] Manual: the deployed page on an iPhone (Safari) and an Android phone (Chrome) shows `crossOriginIsolated === true`, the core count, and a faster solve of the bracket than the single-thread build.

## 8. Waves

| Wave | Content                                                                     | Files                                                                                                                                                                        | Needs                                   |
| ---- | --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| P1   | Section 1, section 2, the worker, the builds, the measurement, test 1 and 4 | `crates/core/Cargo.toml`, `crates/core/src/par.rs`, `crates/core/src/api.rs`, `src/core.worker.ts`, `package.json`, the workflows, `vite.config.ts`, `public/`, `index.html` | B1 (it changes `api.rs` and the worker) |
| P2   | Section 3, test 2                                                           | `crates/core/src/fem/*`, `crates/core/src/solver/*`                                                                                                                          | P1                                      |
| P3   | Section 4, test 3                                                           | `crates/core/src/mesh/*`                                                                                                                                                     | P1                                      |
| P4   | Test 5, the tuning of the pool size and the memory on phones                | `src/core.worker.ts`                                                                                                                                                         | P2 and P3, and a deploy to GitHub Pages |
