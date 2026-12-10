# Arc-length control

Status: Done

A part that snaps through (an arch, a dome, a snap-fit feature) has a limit point: the load goes down after a peak, then up again. With load control, the Newton solve cannot pass the limit point and stops with "The part can snap through or buckle at this load." Arc-length control makes the load fraction an unknown of each step. Thus the solve follows the full load path through the limit points. The code is in `crates/core/src/fem/nonlinear.rs` (`ArcStep`, `LoadPath`).

## 1. Option

The Solve step has the switch **Follow snap-through (arc-length)** after **Large rotations**. When it is on:

- The solve uses large rotations. The **Large rotations** switch shows on and is disabled.
- The solve follows the load path with arc-length control.
- The study file has `solve.arcLength: true` (format 1.4.0). A file of an earlier version opens with the switch off.

The switch is not on by default. It costs more than a load-controlled solve: each Newton iteration has 2 linear solves, and the path can have many steps.

## 2. Method

The method is the cylindrical arc-length method of Crisfield with a bordered Newton solve.

| Item       | Decision                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Unknowns   | The displacement `u` and the load fraction `λ`. The loads, the gravity and the set displacements of the displacement items are `λ` × their full values                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Constraint | `‖u − u₀‖ = Δs`, with `u₀` the displacement at the start of the step. The load fraction is not in the constraint (cylindrical)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| Iteration  | 2 solves with the same tangent: `K δu_r = r` for the residual and `K δu_t = f` for the full load `f`, with the set displacements added to `δu_t`. Then `δu = δu_r + δλ δu_t`, and `δλ` is a root of the quadratic constraint                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Root       | Of the 2 roots, the root that keeps the direction of the step. In the first iteration this is the direction of the increment of the last step. Thus the path does not turn back at a limit point. The first iteration is the predictor. With displacement items, the tolerance of the later linear solves uses the residual after the predictor as the reference, because the residual at the start of the step is almost zero. The solve for `δu_t` then uses the tolerance of the linear solve with displacement items, because the set displacements make `δu_t` large and its error goes into each correction. Without displacement items, the start residual stays the reference: the tolerance is then 0.1, and the Newton iterations cost less than the tighter linear solves |
| Linear     | `K` is not positive definite after a limit point. The solve uses the nonsymmetric Krylov solve with the p-multigrid preconditioner (the same solve as for follower loads), not the conjugate gradient. The linear solve runs on the CPU. If the residual decrease of the last restart cannot get to the tolerance in the remaining iterations, the linear solve stops and the step is cut                                                                                                                                                                                                                                                                                                                                                                                            |
| Contact    | The constraint applies to each contact pass. The active set of the unilateral supports converges inside the step, as with load control                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Plasticity | The material history is committed at the end of each step. The steps on the path have no extrapolation from the last step and no line search                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |

## 3. Step control

| Item           | Rule                                                                                                                                                          |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| First step     | A load-controlled step. The set displacements move as in [0036](0036-displacement-control.md) section 5. Its displacement increment sets the arc length `Δs₀` |
| Larger step    | A step that converges in less than 5 Newton iterations makes the next `Δs` 1.5 times larger. `Δs` is not more than `2 Δs₀`                                    |
| Smaller step   | A step that does not converge is cut: `Δs` is halved. After 5 cuts the solve stops at the last converged step                                                 |
| Past full load | A step that ends above `λ = 1` is not kept. A load-controlled step then goes from the last step to `λ = 1`                                                    |
| Unload         | With plasticity, the unload to zero load after the path uses load control, as without arc-length control                                                      |

## 4. End rules

The solve stops at the first rule that applies. The Results step shows the note of the rule.

| Rule                                  | Note                                                                              |
| ------------------------------------- | --------------------------------------------------------------------------------- |
| `λ = 1` and the load went down before | "The load went down after X % and came back to 100 % of the load in N steps."     |
| `λ = 1` and the load did not go down  | "The load path got to 100 % of the load in N steps."                              |
| 200 steps                             | "The load path stopped after 200 steps at X % of the load."                       |
| 5 cuts of one step                    | "The solve stopped at X % of the load. A step of the load path did not converge." |
| Stop                                  | "The result is at X % of the load"                                                |

X % in the first note is the highest load fraction before the load went down. The 200 steps include the first step and not the unload steps.

## 5. Load history

The load history keeps all the steps of the path, also the steps where the load goes down. The step of the result is the last step at the load fraction of the result. The unload steps come after it. The curves of the load items and the time bar show the full path. Refer to [0038](0038-load-history.md).

## 6. Validation

AL-1 is a shallow clamped arch, `w₀ = (e/2)(1 − cos kx)`, `k = 2π/L`, with the load `q₀ cos kx` for each length. The load has the shape of the first symmetric mode, so the shallow-arch equation (Timoshenko and Gere, Theory of Elastic Stability) has an exact solution with this mode only. The method is the method of Fung and Kaplan (NACA TN 2840, 1952) for hinged arches. With `Q = 2q₀/(EIk⁴r)`, `ē = e/r` and `η̄ = η/r`:

`Q = ē − η̄ + η̄(ē² − η̄²)/16`

The limit points are at `η̄ = ±√((ē² − 16)/3)`. The arch snaps through when `ē > 4`. Below `ē = 5.72`, the antisymmetric buckling load is not reached. AL-1 uses `ē = 5` and the full load `Q = 2ē`. Then the apex deflection at the full load is `2e`.

The measured values are the upper and the lower limit loads and the apex deflection at the full load. The limits are 5 % for the limit loads and 2 % for the apex deflection. The shallow beam has no shear deformation and its sections are normal to the axis. The 3D solid has shear and vertical end faces, thus it is softer. On the second level, each family gives limit loads 2 % to 2.3 % below the reference, and the error does not go down with the mesh size. The load steps also set the resolution of the limit loads to approximately 0.5 %. Thus the limit loads have no expected rate. The apex deflection error goes down with the mesh size (`5.7e-3` and `3.8e-3` for TET10). Refer to [0033](0033-validation.md).

## 7. Limits

- The constraint has no load term. A path where the displacement does not change while the load changes cannot be followed.
- The solve has no detection of bifurcation points. A path that branches at a bifurcation point (for example an antisymmetric mode of a deep arch) stays on the symmetric branch if the mesh is symmetric.
- No GPU linear solve on the path. The GPU option gives the reason "The snap-through path needs GPU mixed for the linear solve."
- Ceiling: at most 200 steps. Upgrade: a larger limit, or a limit from the time.
- When a contact closes on a part of the path where the load goes down, the stop holds the displacement and the constraint gives a very large load change. The step does not converge and the solve stops with the note of the cuts. A contact that closes after the lower limit point is not affected.
- The unload uses load control. If the part snaps back during the unload, the permanent deformation is not available.
- The end rule is the full load. A path that does not come back to the full load stops at 200 steps.
