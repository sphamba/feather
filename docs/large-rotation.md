# Large rotations

An opt-in solve mode for parts that turn a lot but stay at a small strain, for example the flexures of a compliant mechanism. The linear solve moves each point along a straight line, so a flexure that bends by more than about 5° gets a wrong path, a wrong stiffness and a wrong stress.

## 1. Interface

| Item    | Decision                                                                                                                                                                                                                                                                                                 |
| ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Switch  | A "Large rotations" toggle in the Solve step, below the mesh quality. Off by default                                                                                                                                                                                                                     |
| Hint    | Below the toggle: "Useful for compliant mechanisms and thin flexures that bend a lot. The strain must stay small. The solve takes about 10 times longer."                                                                                                                                                |
| Advice  | When the toggle is off and the linear result has a rotation of more than 5° or a displacement of more than 5 % of the smallest bounding box size, the Results step shows: "The part turns a lot. Solve again with Large rotations for an accurate result." with a button that sets the toggle and solves |
| Strain  | When the toggle is on and the maximum Green-Lagrange strain is more than 3 %, the Results step shows: "The strain is large. The material model is not accurate at this strain."                                                                                                                          |
| Store   | `largeRotation: boolean` in the store. A change keeps the result, the convergence study and the buckling result. The next "Run simulation" uses the value                                                                                                                                                |
| Results | The same fields as the linear solve. The deformation scale default is 1 (true scale), because the shape is the real deformed shape                                                                                                                                                                       |

## 2. Solver

| Item          | Decision                                                                                                                                                                                                                                                                                                             |
| ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Formulation   | Total Lagrangian with the Saint Venant-Kirchhoff material: the second Piola-Kirchhoff stress is the current `D` matrix (skin, core and solid regions, the orthotropic layers) times the Green-Lagrange strain. Correct for large rotations and small strains. Ceiling: no large strain. Upgrade: neo-Hookean for TPU |
| Element       | TET10 with the same quadrature. At each point: the deformation gradient `F`, the strain `E`, the stress `S`, the internal force and the tangent (material part with the nonlinear `B` and geometric part with `S`)                                                                                                   |
| Skin membrane | The same total Lagrangian update for the TRI6 membrane of `fem/membrane.rs` (in-plane `F`, `E`, `S`, geometric stiffness)                                                                                                                                                                                            |
| Newton        | Full Newton with the tangent assembled again at each iteration. Converged when the residual norm is less than 1e-6 × the external force norm and the displacement correction is less than 1e-6 × the bounding box diagonal. At most 20 iterations for each step                                                      |
| Linear solve  | The existing PCG with the p-multigrid and Chebyshev preconditioner, built again at each Newton iteration. The PCG tolerance follows the Newton residual (an inexact Newton: `min(0.1, sqrt(residual ratio))`)                                                                                                        |
| Load steps    | The load is applied in steps. Start with 5 steps. If a step does not converge, halve the step (at most 5 times). A converged step can increase the next step by 1.5 times when it took fewer than 5 iterations                                                                                                       |
| Loads         | Dead loads: the force vectors and the gravity keep their direction. Pressure follows the deformed surface (a follower load, with its tangent term). Ceiling: an edge or vertex force does not follow the rotation. Upgrade: a "follows the part" option on the force card                                            |
| Contact       | The active-set loop of `fem/contact.rs` runs inside each load step, with the gap on the deformed position. The nodal fallback of the lift condition stays                                                                                                                                                            |
| Stress output | The Cauchy stress `σ = F S Fᵀ / det F`, in the global frame, so the safety factor and the layer rule (`nodeFailure`) do not change. The layer normal turns with the part: the print direction is mapped by `F` at each node before the layer check                                                                   |
| Stop          | "Stop" keeps the last converged load step as the result, with the note "The result is at N % of the load"                                                                                                                                                                                                            |
| Failure       | If the step size gets too small, the solve stops with "The solve stopped at N % of the load. The part can snap through or buckle at this load." and keeps the last converged step. Ceiling: no arc-length method. Upgrade: arc-length for snap-through                                                               |
| Progress      | The stages "Load step k of n" and "Newton iteration i", with the progress from the load fraction                                                                                                                                                                                                                     |

## 3. API

- [x] `api.rs`: a `largeRotation` flag in the solve input. The result gets `loadFraction` (1 when complete) and `maxStrain`.
- [x] `src/core.ts` and `src/core.worker.ts`: pass the flag and the new values. The progress messages show the stages of section 2.

## 4. Tasks

- [x] `crates/core/src/fem/nonlinear.rs`: the TET10 and TRI6 internal force and tangent, the Newton loop, the load steps.
- [x] `crates/core/src/fem/mod.rs`, `fem/loads.rs`: the nonlinear path and the follower pressure.
- [x] `crates/core/src/fem/contact.rs`: the nonlinear contact loop and the deformed gap.
- [x] `crates/core/src/fem/post.rs`: the Cauchy stress and the turned layer normal.
- [x] `src/stores/project.ts`, `src/components/steps/SolveStep.vue`, `src/components/steps/ResultsStep.vue`: the toggle, the hint, the advice and the strain note.

## 5. Tests

- [x] Patch test: a rigid rotation of 90° of a cube gives zero stress and zero internal force (the linear solve gives a large false stress).
- [x] A small load gives the linear result within 0.5 %.
- [x] Tangent check: the tangent agrees with a finite difference of the internal force within 1e-5 for a random deformed TET10 and TRI6.
- [x] Cantilever with a tip moment `M = π E I / L`: the beam bends to a half circle. The tip position agrees with the elastica within 2 %.
- [x] Cantilever with a large tip force: the tip deflection agrees with the elastica table (for example `F L² / (E I) = 2` gives a vertical deflection of 0.493 L) within 2 %.
- [x] Pressure on a deformed face: the resultant follows the deformed normal.
- [x] Contact: a beam that bends down to a resting face gets no penetration, and the contact force balances the load.
- [x] Stop and failure: a load beyond a snap-through gives a partial result with `loadFraction` less than 1.
- [x] Store: the toggle keeps the result and study. The advice shows for a linear result with a rotation of 10°, and its button starts a solve with the toggle on.

## 6. Waves

| Wave | Content                                  | Files                                                                                                                 | Needs                                                                    |
| ---- | ---------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| NL1  | Section 2 without contact, tests 1 to 6  | `crates/core/src/fem/nonlinear.rs`, `fem/mod.rs`, `fem/loads.rs`, `fem/post.rs`, `api.rs`, `crates/core/tests/*`      | B1 of `docs/buckling.md` (the geometric stiffness in `fem/geometric.rs`) |
| NL2  | Contact, stop and failure, tests 7 and 8 | `crates/core/src/fem/contact.rs`, `fem/nonlinear.rs`, `crates/core/tests/*`                                           | NL1                                                                      |
| NL3  | Sections 1 and 3, test 9                 | `src/stores/project.ts`, `src/core*.ts`, `src/components/steps/SolveStep.vue`, `src/components/steps/ResultsStep.vue` | NL1, and CV1 (the store)                                                 |
