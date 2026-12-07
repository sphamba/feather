# Buckling

Status: Partly done

A part with compression in thin walls or slender columns can buckle at a load below the strength limit. The safety factor of `docs/design/0008-safety.md` does not show this. This plan adds a linear buckling check first, then a nonlinear buckling solve.

## 1. Linear buckling

| Item        | Decision                                                                                                                                                                                                                                                                          |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Start       | A "Check buckling" button in the Results step, below the safety factor. It uses the mesh and the stress of the current result, so it does not solve again. It shows only when the result is up to date                                                                            |
| Equation    | `(K + λ K_σ) φ = 0`. `K` is the stiffness of the solve, `K_σ` is the geometric stiffness from the stress of the result. The buckling load factor is the smallest positive `λ`                                                                                                     |
| Form        | Solve `(−K_σ) φ = θ K φ` for the largest `θ`, then `λ = 1 / θ`. `K` is symmetric positive definite after the constraints, so it is the mass-like matrix. A `θ` of zero or less means no buckling under this load                                                                  |
| Eigensolver | LOBPCG for 3 modes, with the existing p-multigrid preconditioner of `K`. Converged when the residual of each mode is less than 1e-4. At most 200 iterations. Ceiling: 3 modes. Upgrade: more modes on request                                                                     |
| Constraints | The fixed and resting constraints of the solve (`project_constraints`). Contact: the active set of the result is frozen, so a contact face acts as a bilateral resting face. Ceiling: a face that lifts during buckling is not modeled. Upgrade: the nonlinear solve of section 3 |
| Elements    | `K_σ` for TET10 and PENTA15, with the Cauchy stress of each cell at its quadrature points. The same function serves the large rotation solve (`docs/design/0013-large-rotation.md`, the geometric part of the tangent)                                                            |
| Self weight | The gravity is part of the load, so it is scaled by `λ` too. Ceiling: no split into a fixed and a variable load. Upgrade: a "Scale self weight" switch                                                                                                                            |
| Progress    | "Check buckling" shows a progress bar with "Assembly" and "Mode k of 3", and a "Stop" button                                                                                                                                                                                      |

## 2. Display

| Item    | Decision                                                                                                                                                                                                                                                                                                                    |
| ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Line    | "Buckling at 4.2× the load." Below 1: in the fail color, "The part buckles before it gets to this load." From 1 to 3: in the warn color, "Real parts buckle at a lower load than this value (small defects). Keep a margin of at least 3." Above 3: in the safe color. With no positive `λ`: "No buckling under this load." |
| Compare | When `λ` is less than the safety factor, the summary gives buckling as the first failure: "At N× the load, the part buckles first."                                                                                                                                                                                         |
| Mode    | A new result field "Buckling mode" with a segmented control 1, 2, 3. The viewer shows the mode shape `φ`, normalized to a maximum of 10 % of the bounding box diagonal, with a back and forth animation (respect `prefers-reduced-motion`: a static shape). The color map shows the magnitude of `φ`, with no unit          |
| Clear   | The buckling result belongs to the displayed result. It stays during navigation and while a new solve runs. A successful solve clears the old buckling result when the new static result is ready. A failed or stopped solve keeps it. A new STL import clears it with the result. It is not part of the convergence study  |

## 3. Nonlinear buckling (later)

| Item         | Decision                                                                                                                                                      |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Needs        | The large rotation solve (`docs/design/0013-large-rotation.md`, NL1 and NL2)                                                                                  |
| Method       | An arc-length method (Crisfield), so the load can decrease after the buckling point                                                                           |
| Imperfection | The first linear mode, scaled to 10 % of the smallest wall thickness (or 1 % of the smallest bounding box size for a solid part), added to the node positions |
| Result       | The load and displacement curve at the point of the largest mode displacement, the peak load factor, and the deformed shape at each converged step            |
| Use          | Snap fits, bistable mechanisms, thin shells that are sensitive to defects                                                                                     |

## 4. API

- [x] `api.rs`: `checkBuckling(modes)` on the solver state of the last result. It returns `factors: Float64Array` (the `λ` of each mode, sorted) and `modes: Float32Array` (the surface displacement of each mode, the same layout as `displacement`).
- [x] `src/core.ts` and `src/core.worker.ts`: the call, the progress and the stop.

## 5. Tasks

- [x] `crates/core/src/fem/geometric.rs`: `K_σ` for TET10 and PENTA15, assembled in the existing BSR pattern.
- [x] `crates/core/src/solver/lobpcg.rs`: LOBPCG for the largest eigenvalues of `(A, B)` with a preconditioner, with the constraint projection.
- [x] `crates/core/src/fem/buckling.rs`: the frozen constraints, the call of LOBPCG, `λ = 1 / θ`, the mode normalization.
- [x] `src/stores/project.ts`: `buckling: { factors, modes } | null`, `checkBuckling()`, the clear.
- [x] `src/components/steps/ResultsStep.vue`, `src/viewer/viewer.ts`: the button, the line, the mode field and the animation.

## 6. Tests

- [x] `K_σ` is symmetric. For a uniform stress state, `uᵀ K_σ u` agrees with the integral of `σ : (∇uᵀ ∇u)` within 1e-10.
- [x] LOBPCG: on a small dense symmetric problem, the 3 largest eigenvalues agree with a dense solver within 1e-8.
- [x] Euler column: a slender square bar (L / b = 40), fixed at the bottom, with a compression force on the top face. The first `λ` agrees with `π² E I / (4 L²)` within 3 %. Modes 1 and 2 have the same `λ` (the square section) within 1 %.
- [x] The same column, pinned at both ends (resting faces with a free rotation): `λ` agrees with `π² E I / L²` within 3 %.
- [x] A bar in tension gives no positive `λ`.
- [x] Twice the load gives half the `λ`.
- [x] A column with a resting face at the bottom (contact) gives the same `λ` as the fixed case with a bilateral bottom face, within 1 %.
- [x] Store: `checkBuckling` sets `buckling`. A change of a load keeps it. Navigation from Solve or Results to an earlier step keeps it with the result and clears only the study. A running solve keeps the old result and buckling data until a new static result is ready. The summary gives buckling first when `λ` is less than the safety factor.

## 7. Waves

| Wave | Content                        | Files                                                                                                                                                      | Needs                                               |
| ---- | ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------- |
| B1   | Sections 1 and 4, tests 1 to 7 | `crates/core/src/fem/geometric.rs`, `crates/core/src/solver/lobpcg.rs`, `crates/core/src/fem/buckling.rs`, `crates/core/src/api.rs`, `crates/core/tests/*` | None                                                |
| B2   | Section 2, test 8              | `src/stores/project.ts`, `src/core*.ts`, `src/components/steps/ResultsStep.vue`, `src/viewer/viewer.ts`                                                    | B1, and C1 and L3 (they change the same files)      |
| B3   | Section 3                      | `crates/core/src/fem/nonlinear.rs`, the Results step                                                                                                       | B1, and NL2 of `docs/design/0013-large-rotation.md` |
