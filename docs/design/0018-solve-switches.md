# Solve switches and result fields

Status: Done

## 1. Switches in the Solve step

| Switch          | Effect                                                                                                                                           |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Large rotations | `docs/design/0013-large-rotation.md`. Shows on and disabled when Large strain is on                                                              |
| Large strain    | `docs/design/0017-nonlinear-material.md` section 2                                                                                               |
| Plasticity      | `docs/design/0017-nonlinear-material.md` section 3                                                                                               |
| Buckling        | New. When on, the solve runs the buckling check of `docs/design/0014-buckling.md` after the static solve, with the same progress and Stop button |

- A click on a switch changes its state at once. It keeps the result, the convergence study and the buckling result. No confirmation dialog shows.
- The next "Run simulation" uses the switch values.
- The "Check buckling" button in the Results step goes. The buckling factor line and the mode field stay.
- Buckling stays linear (on the stress of the current result).

## 1a. Cores

- The "Cores" field sets the number of threads for the mesh and the solve, from 1 to `navigator.hardwareConcurrency`. It shows only when the page is cross-origin isolated (else the core uses 1 thread).
- The browser stores the value for each device. The study file does not keep it. With no stored value, the field shows the default of `docs/design/0015-parallel.md` section 1.
- A change restarts the core worker with the new pool size. The field and "Detect" are disabled during a mesh, a solve or a buckling check.
- "Detect" measures the memory throughput and sets the field to the smallest count that gives the full speed (`docs/design/0015-parallel.md` section 1). It takes a few seconds and shows "Detecting…" until it completes.

## 2. Result fields

The field select in the Results step:

| Field               | Shows when                 | Colour                              | Warp                                        |
| ------------------- | -------------------------- | ----------------------------------- | ------------------------------------------- |
| Stress              | Always                     | Failure index or stress (no change) | The loaded displacement                     |
| Deformation         | Always                     | Displacement (no change)            | The loaded displacement                     |
| Plastic deformation | The result has `ε̄p > 0`    | Equivalent plastic strain `ε̄p` (%)  | The permanent displacement after the unload |
| Buckling            | The Buckling switch was on | Mode shape (no change)              | The mode shape (no change)                  |

## 3. Permanent displacement

- The Permanent deformation switch shows under Plasticity and is on by default. When it is off, the solve stops at the last converged load step. There is no unload, no permanent displacement and no zero-load step in the load history. The Plastic deformation field then shows the plastic strain at the full load on the part without warp, with the legend "Plastic deformation (%)". The Results step does not show "The permanent deformation is not available."
- After the last converged load step with Plasticity and Permanent deformation on, one final stage named "Unloading" runs. The loaded displacement, stress, failure index and plastic strain do not change.
- With small strain and no lift supports, one linear elastic solve uses the same load, supports and regions. The permanent displacement is `u_perm = u_loaded - u_lin`.
- With large rotations, large strain or lift supports, one Newton solve first runs at load 0. It starts from the loaded displacement and committed loaded history. Its tolerance uses the full external load norm at load 1. It has at most 8 iterations.
- If the direct solve fails, at most 4 unload sub-steps run from the same loaded material history. Each sub-step starts from the latest converged displacement and has at most 40 iterations. As in the load steps, a correction is halved (at most 16 times) only if it makes the residual more than 2 times larger. A failed sub-step can be halved 2 times. The solver tries load 0 after each converged nonzero sub-step. Permanent displacement is available only after a sub-step converges at load 0.
- If this solve stops or fails, the loaded result stays and the Results step shows "The permanent deformation is not available." The Plastic deformation field then shows the part without warp, and its legend shows "Plastic deformation (%), permanent shape not available". Progress never goes back.
- Progress: with the Newton unload, the load steps use 0 to 50 % and the unload uses 50 to 100 % (from the load fraction). With the linear unload, the load steps use 0 to 100 %.
- Ceiling: reverse yielding during the unload is not modelled.

## 3a. What each field shows

| Field               | Mesh shape                              | Colour                  |
| ------------------- | --------------------------------------- | ----------------------- |
| Stress              | The loaded shape (load 1)               | The loaded stress       |
| Deformation         | The loaded shape (load 1)               | The loaded displacement |
| Plastic deformation | The unloaded shape (the permanent warp) | `ε̄p`                    |

## 4. Tests

1. A click on each switch turns it on and off in the browser DOM (not only in the store). With a study, the switch applies without a dialog and keeps the result and study.
2. A bar in tension past the yield, unloaded: the permanent strain is `ε - σ/E` within 0.5 %. A load below the yield gives a permanent displacement of zero.
3. The field select shows "Plastic deformation" only for a result with `ε̄p > 0`, and "Buckling" only when the Buckling switch was on.
4. A plastic solve of the bracket and of a cantilever past the yield ends in a bounded time. Its Stress and Deformation fields are not zero and equal the loaded state. Only the Plastic deformation field uses the permanent displacement.
5. The Buckling switch runs the buckling check after the solve, and Stop stops it.
6. A plastic cantilever with Large rotations or Large strain, past the yield: with a small rotation, the permanent tip displacement is within 3 % of the small strain result. With a large rotation, the permanent tip displacement is not zero and is less than the loaded tip displacement.
