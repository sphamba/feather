# Solve switches and result fields

## 1. Switches in the Solve step

| Switch          | Effect                                                                                                                               |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| Large rotations | `docs/large-rotation.md`. Shows on and disabled when Large strain is on                                                              |
| Large strain    | `docs/nonlinear-material.md` section 2                                                                                               |
| Plasticity      | `docs/nonlinear-material.md` section 3                                                                                               |
| Buckling        | New. When on, the solve runs the buckling check of `docs/buckling.md` after the static solve, with the same progress and Stop button |

- A click on a switch changes its state at once. When a convergence study exists, the app-style dialog asks first. A cancel keeps the old state.
- Each switch clears the result, the same as the other solve settings.
- The "Check buckling" button in the Results step goes. The buckling factor line and the mode field stay.
- Buckling stays linear (on the stress of the current result).

## 2. Result fields

The field select in the Results step:

| Field               | Shows when                 | Colour                              | Warp                                        |
| ------------------- | -------------------------- | ----------------------------------- | ------------------------------------------- |
| Stress              | Always                     | Failure index or stress (no change) | The loaded displacement                     |
| Deformation         | Always                     | Displacement (no change)            | The loaded displacement                     |
| Plastic deformation | The result has `ε̄p > 0`    | Equivalent plastic strain `ε̄p` (%)  | The permanent displacement after the unload |
| Buckling            | The Buckling switch was on | Mode shape (no change)              | The mode shape (no change)                  |

## 3. Unload for the permanent displacement

- After the last converged load step with Plasticity on, the solver unloads in load steps from 1 to 0 with the same Newton loop and the committed history. The displacement at load 0 is the permanent displacement.
- The unload changes the reported loaded result in no way. The loaded fields, the failure index and the plastic strain note come from load 1.
- A failed unload step halves as in the load. If the unload does not converge, the result keeps the loaded fields and shows "The permanent deformation is not available." in the Results step.
- The Newton tolerance at load 0 uses the norm of the full external load at load 1 (a zero load has no norm). The unload has a fixed budget of load steps and Newton iterations, and the progress bar goes on from the load progress (it never goes back).
- Ceiling: one unload, no load cycles.

## 3a. What each field shows

| Field               | Mesh shape                              | Colour                  |
| ------------------- | --------------------------------------- | ----------------------- |
| Stress              | The loaded shape (load 1)               | The loaded stress       |
| Deformation         | The loaded shape (load 1)               | The loaded displacement |
| Plastic deformation | The unloaded shape (the permanent warp) | `ε̄p`                    |

## 4. Tests

1. A click on each switch turns it on and off in the browser DOM (not only in the store). With a study, the dialog cancel keeps the old state.
2. A bar in tension past the yield, unloaded: the permanent strain is `ε - σ/E` within 0.5 %. A load below the yield gives a permanent displacement of zero.
3. The field select shows "Plastic deformation" only for a result with `ε̄p > 0`, and "Buckling" only when the Buckling switch was on.
4. A plastic solve of the bracket and of a cantilever past the yield ends in a bounded time. Its Stress and Deformation fields are not zero and equal the loaded state. Only the Plastic deformation field uses the permanent displacement.
5. The Buckling switch runs the buckling check after the solve, and Stop stops it.
