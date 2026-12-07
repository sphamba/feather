# Refine simulation

Status: Done

At the end of the Results step, a "Refine simulation" button makes a new mesh and runs the simulation again. The new mesh is finer where the stress changes quickly. It has about 2 × the DOFs of the current mesh. The user can click the button again on the new result.

## 1. Error indicator

The indicator is the Zienkiewicz-Zhu (ZZ) estimate. The FE stress `σ_h` is not continuous between the elements. The recovered stress `σ*` is continuous. The difference is large where the stress changes quickly (where its derivative is large compared with the element size).

| Item            | Decision                                                                                                                 |
| --------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `σ*` at a node  | Volume-weighted average of `σ_h` of the elements at the node, all 6 components (reuse `post.rs` if it already does this) |
| `σ*` in a tet   | TET10 interpolation of the nodal `σ*`                                                                                    |
| `η_e`           | `(∫_e ‖σ* - σ_h‖² dV)^(1/2)` with the element quadrature                                                                 |
| Error density   | `ε_e = η_e / V_e^(1/2)`. For TET10 (p = 2), `ε_e` is proportional to `h_e²`                                              |
| `h_e`           | Mean length of the 6 corner edges of the tet                                                                             |
| When to compute | At the end of each solve. `Part` keeps `h_e` and `ε_e` for the next refinement                                           |

## 2. Target size

- New size of each tet: `h_new = h_e · clamp((ε_ref / ε_e)^(1/2), 1/4, 1)`. The mesh does not become coarser.
- Predicted node count: `N_new = Σ_e n_e (h_e / h_new)³`, with `n_e` = the number of corner nodes of the mesh divided by the number of tets.
- Find `ε_ref` by bisection on `log ε_ref`, so that `N_new = 2 N` (N = the current corner nodes). 40 steps.
- If all `ε_e` are below `1e-12` times the largest `ε_e`, or the largest is zero (the stress is the same everywhere), use `h_new = h_e / 2^(1/3)` everywhere.
- If `N_new` is more than `Params::max_refine_points`, decrease the target to that value, and tell the user "The mesh is at the size limit." If the current mesh is already at the limit, disable the button with this text.

## 3. Mesher input

The mesher already accepts `results: Option<&dyn Fn(Point) -> f64>`, which `SizeField::new` takes into the minimum.

- [x] Put the `h_new` values on a uniform grid with a cell of half the size-field cell. Each cell keeps the minimum `h_new` of the tets whose bounding box touches it. Empty cells give `f64::INFINITY`. The `results` function returns the value of the cell of the point. Ceiling: the size field has at most 64 cells for each axis, so a refinement smaller than about `bbox / 64` is spread. Upgrade: store `h` on an adaptive grid (the comment in `size.rs`).
- [x] `SizeField::new` uses the same thickness term as the first mesh when `results` is given. The indicator gives the refinement.
- [x] Measure the corner node count after the meshing. If it is outside `[1.5 N, 2.6 N]`, multiply `ε_ref` by `(N_actual / N_new)^(2/3)` and make the mesh one more time. Do not do more than one correction.

## 4. Implementation

- [x] `crates/core/src/fem/refine.rs`: `indicator(mesh, displacement, material) -> (h_e, ε_e)` and `target_size(h_e, ε_e, n_nodes, n_target, max_refine_points) -> (Vec<f64>, ε_ref, limited)`. Tests in the same file.
- [x] `crates/core/src/api.rs`: `Part::solve` keeps `h_e` and `ε_e`. `Part::refine(callback)` makes the grid of section 3, calls `mesh::mesh` with it, makes the TET10 mesh, and returns the same `VolumeMesh` as `Part::mesh`. It uses the same mesh progress stages.
- [x] `src/core.worker.ts`, `src/core.ts`: request `{ type: 'refine' }`, as `mesh`.
- [x] Store: `refine()` goes to the "Solve" step, makes the new mesh with the same mesh refs and progress as "Generate mesh", then calls the same solve as "Run simulation". The supports and the loads do not change (the face ids do not change). If the mesh or the solve fails, keep the current mesh and result, and show the error in the "Solve" step.
- [x] `ResultsStep.vue`, at the end: the button "Refine simulation", with the help "Makes a finer mesh where the stress changes quickly (about 2 × the nodes), then runs the simulation again." After a refinement, show "Mesh: N nodes, was M nodes".

### 4.1 Steps, progress and outdated results

| Item                       | Decision                                                                                                                                                                                                                                                                                                                                                          |
| -------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Step name                  | "Check & solve" becomes "Solve" (`STEPS` in `src/stores/project.ts`, `docs/design/0001-plan.md` sections 2 and 8)                                                                                                                                                                                                                                                 |
| Progress                   | The "Solve" step shows the mesh bar and the simulation bar, as for "Run simulation". "Refine simulation" goes to this step. The Results step does not show a progress bar                                                                                                                                                                                         |
| Old result while it runs   | `runSolve` keeps the current result and its buckling data, and sets `outdated = true`. A new result replaces the old result only when the solve succeeds. The old buckling data clears at the same time. The solve sets `outdated = false`                                                                                                                        |
| Fail or stop               | The old result and its buckling data stay, with `outdated = false` (the old result is still correct for its mesh)                                                                                                                                                                                                                                                 |
| Mesh of a result           | `Result` keeps the mesh it was solved on. The viewer draws the Results step with `result.mesh`, and the other steps with `volumeMesh`. `refine()` sets `volumeMesh` to the new mesh as soon as it exists, so the Solve step shows the new mesh and its statistics during the solve. If the solve fails or stops, `volumeMesh` goes back to the mesh of the result |
| Input change               | Input changes keep the result, the study and the buckling result. The next "Run simulation" uses the new values. Navigation from Solve or Results to an earlier step clears only the study. It keeps the result and its buckling data, and does not stop a running solve                                                                                          |
| Results step while it runs | The user can open it (`canGo(4)` is true if a result exists). It shows the old result with the text "Outdated: a new simulation is in progress." The "Refine simulation" button is disabled                                                                                                                                                                       |
| Timeline, "Solve" step     | While a mesh or a solve runs, the summary shows the stage and the percentage ("Generating mesh, 40 %", "Solving, 60 %"), and the step has a busy mark. It shows this on all steps                                                                                                                                                                                 |
| Timeline, Results step     | The summary is "Outdated" while `outdated` is true                                                                                                                                                                                                                                                                                                                |

- [x] Mesh of a result (the row above): replace the pending mesh of `refine()` with `result.mesh`.

## 5. Tests

- [x] Indicator: a bar in uniform tension gives `ε_e` near zero for all tets (target: uniform refinement). A cantilever gives the largest `ε_e` near the fixed end.
- [x] `target_size`: `N_new` is within 1 % of `2 N` on random `ε_e`. The clamp keeps `h_new` in `[h_e / 4, h_e]`.
- [x] Cantilever (release): one refinement gives between 1.5 × and 2.6 × the corner nodes. The tip displacement error against Timoshenko beam theory decreases.
- [x] Bracket (release): one refinement. The mean `h_e` near the point of the maximum von Mises stress decreases more than the mean `h_e` of all tets. The maximum von Mises stress changes by less than the change of the first refinement on a second refinement (convergence).
- [x] Store test: `refine()` keeps the supports and the loads, and replaces the mesh and the result. While it runs, `step` is the "Solve" step, `outdated` is true and the old result is still there. After a failure, the old result stays and `outdated` is false. While the refined solve runs, `volumeMesh` is the new mesh and `result.mesh` is the old mesh. After a failure, `volumeMesh` is the old mesh again.

R1 release results with the common thickness term:

| Case                        |    Corner nodes | Node ratio | Measurements                                                                                                         |
| --------------------------- | --------------: | ---------: | -------------------------------------------------------------------------------------------------------------------- |
| Cantilever first refinement |    480 to 1 160 |    2.416 7 | Tip 0.126 814 560 to 0.127 105 767 mm. Timoshenko error 1.560 6 % to 1.334 5 %. Largest indicator at x = 2.548 2 mm. |
| Bracket first refinement    |  2 714 to 6 577 |    2.423 4 | Mean `h_e` 3.781 868 to 2.547 863 mm. Mean `h_e` near the initial maximum stress 3.098 832 to 1.465 832 mm.          |
| Bracket second refinement   | 6 577 to 16 457 |    2.502 2 | Maximum von Mises 2.178 331, 2.473 083, 2.425 151 MPa. Changes 0.294 752 and 0.047 931 MPa.                          |

## 6. Waves

| Wave | Content                                                                                     | Files                                                                                                                                                                                         | Needs                                                  |
| ---- | ------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| R1   | Sections 1 to 3, `fem/refine.rs`, size-field change, Rust tests                             | `crates/core/src/fem/refine.rs`, `crates/core/src/fem/mod.rs`, `crates/core/src/mesh/size.rs`                                                                                                 | 7e (the solver files are stable)                       |
| R2   | `Part::solve` and `Part::refine`, worker, store, section 4.1, `ResultsStep.vue`, store test | `crates/core/src/api.rs`, `src/core.worker.ts`, `src/core.ts`, `src/stores/project.ts`, `src/components/steps/ResultsStep.vue`, `src/components/StepTimeline.vue`, `docs/design/0001-plan.md` | R1, S2 and wave 8 (they change `api.rs` and the store) |
