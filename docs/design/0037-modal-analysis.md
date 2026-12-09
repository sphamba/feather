# Modal analysis

Status: Done

A part that vibrates near a natural frequency can fail at a small load. The vibration check gives the lowest natural frequencies and their mode shapes of the part on its supports. The code is in `crates/core/src/fem/modal.rs`.

## 1. Start

| Item     | Decision                                                                                                                                                                              |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Option   | A **Modal** switch in the Solve step, below **Buckling**. The check runs after the static solve, and after the buckling check when both are on                                        |
| Modes    | A **Modes** field (1 to 10, default 3) shows under the switch when it is on. **Buckling** has the same field. The core accepts 1 to 10 modes for the two checks                       |
| Input    | The mesh, the material and the supports of the last static solve. The check does not solve again                                                                                      |
| Progress | The same as the buckling check: the progress bar of the step actions with "Assembly" and "Mode k of k", and **Stop**. A stopped check keeps the static result and the buckling result |
| File     | `solve.modal`, `solve.bucklingModes` and `solve.modalModes` are optional fields of `study.json`. A file without them uses `false`, 3 and 3. The format version does not change        |

## 2. Equation

The free vibration of the part without damping is `K φ = ω² M φ`. `K` is the linear stiffness of the solve and `M` is the mass matrix. The frequency in Hz is `f = ω / (2π)`.

LOBPCG (`solver/lobpcg.rs`) finds the largest eigenvalues of `A φ = θ B φ` with `B` symmetric positive definite. The check uses `A = M` and `B = K`, thus `θ = 1 / ω²`, and the largest `θ` are the lowest frequencies. This is the same form as the buckling check (`docs/design/0014-buckling.md`), so the check uses the same p-multigrid preconditioner of `K` and the same tolerance (1e-4).

The units are mm, N, t and s. The app gives the density in t/mm³ (the kg/m³ value × 1e-12), so `ω` is in rad/s. A density of 0 or less stops the check with an error.

## 3. Mass matrix

| Item       | Decision                                                                                                                                                                                |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Form       | Consistent mass, `M = ∫ ρ Nᵀ N dV`, with the shape functions `N` of the stiffness                                                                                                       |
| Quadrature | Collapsed Gauss rules that integrate the product of two quadratic shape functions exactly: 36 points for TET10, 27 points for PENTA15, the 36-point rule of the stiffness for PYRA13    |
| Density    | The walls (prisms, pyramids and the tets of a part with 100 % infill) use the density of the material. The core tets use the density × the infill fraction, the same as the self weight |
| Check      | The sum of all the entries of one direction is the mass of the part. A unit test does this check for each element type                                                                  |

Why consistent mass:

- Row-sum lumping of TET10 gives a negative mass at the corner nodes. A diagonal mass with negative entries is not positive definite and gives wrong modes.
- Diagonal scaling (HRZ) gives positive masses, but the frequencies converge more slowly than with the consistent mass.
- `M` has the block pattern of `K`, so the assembly and the matrix products reuse the stiffness code. LOBPCG needs only products with `M`. It does not need the inverse of `M`, so a diagonal mass has no speed advantage.
- The consistent mass gives an upper bound of each frequency, so a finer mesh gives lower values. This agrees with the stiffness, which also converges from above.

## 4. Supports

| Support            | Effect                                                                            |
| ------------------ | --------------------------------------------------------------------------------- |
| Fixed              | Holds the nodes                                                                   |
| Resting            | Holds the normal displacement in the two directions (bilateral)                   |
| Resting (can lift) | The same as Resting. The open faces of the static result are not used             |
| Contact            | No effect                                                                         |
| Loads, self weight | No effect. The check has no prestress, so the loads do not change the frequencies |

The check uses the generic constraint path of the solve: `resolve`, `contact_data` with the lift faces as rest faces, `selected_constraints` and `project_constraints`. A new support kind gets the same effect as in the static solve with no change here.

If the supports do not hold the rigid body modes (`rigid_body_held`), or the preconditioner finds that `K` is singular, the check stops with "The part can move freely (rigid body modes). Add a Fixed or Resting support."

## 5. Results

| Item  | Decision                                                                                                                                                                                              |
| ----- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Line  | "Lowest natural frequency: 124 Hz." and a note: "Resting supports hold the part in both directions. The loads and the contacts do not change the frequencies."                                        |
| Show  | A **Vibration** entry in **Show**. A **Mode** select list with "Mode 1, 124 Hz". The same list replaces the buckling segmented control, with "Mode 1, 3.2× the load"                                  |
| Shape | Each mode has a largest nodal displacement of 1. The viewer scales the shape to 10 % of the bounding box diagonal. The color map shows the magnitude of `φ`, with no unit                             |
| Play  | A vibration mode oscillates. **Pause** and **Play** stop and start the oscillation. With `prefers-reduced-motion`, the shape is static and the toggle does not show. A buckling mode is always static |
| Clear | The same as the buckling result: a new static result clears it. It is not part of the convergence study                                                                                               |
| File  | `modal.frequencies` in `study.json` and the arrays `vibration_mode_<n>` in `results.vtu` (`docs/reference/fea-format/README.md` section 3.15)                                                         |

## 6. Validation

Case MD-1 of `docs/design/0033-validation.md` compares the first two bending frequencies about the weak axis of a cantilever (10 × 15 × 200 mm) with Euler-Bernoulli, `f = β² / (2π L²) √(E I / (ρ A))`. The limits are 1 % for the first mode and 2 % for the second mode. The solid includes the shear deformation and the rotary inertia, so the fine meshes converge to values a small amount below the reference (approximately 0.15 % for `f_1` and 1 % for `f_2`). The case is in `--quick`.

## 7. Limits

- No prestress (the loads do not change `K`), no damping and no contact in the check.
- A resting face holds the part in the two directions, also when the static solve lifts it.
- The modes come from the linear stiffness of the original shape, also after a nonlinear solve.
- Ceiling: 10 modes. Upgrade: a larger block size in LOBPCG, or a shift for the modes above a frequency.
