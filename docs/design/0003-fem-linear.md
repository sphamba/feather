# Linear elastic solve

Status: Done

This document gives the plan for the first solve of milestone M1 in `docs/design/0001-plan.md`: linear elasticity, small strain, isotropic material, quadratic TET10 elements. The solve runs in the Web Worker. The large strain (M3) and the plasticity (M4) come later. They use the same shape functions, quadrature, assembly and solver.

## 1. Overview

| #   | Stage    | Input                        | Output                                   | Where                    |
| --- | -------- | ---------------------------- | ---------------------------------------- | ------------------------ |
| 1   | Checks   | Supports, loads, geometry    | Pass, or a message for each failed check | `src/stores`             |
| 2   | TET10    | TET4 mesh, geometry          | TET10 mesh with curved boundary          | `crates/core/src/mesh`   |
| 3   | Element  | Node positions, material     | Element stiffness `K_e` (30 × 30)        | `crates/core/src/fem`    |
| 4   | Assembly | TET10 mesh, material         | Global `K` (CSR), load vector `f`        | `crates/core/src/fem`    |
| 5   | Supports | Supports, TET10 mesh         | Projector at each node                   | `crates/core/src/fem`    |
| 6   | Solve    | `K`, `f`, projectors         | Displacement `u`                         | `crates/core/src/solver` |
| 7   | Post     | `u`, TET10 mesh, material    | Nodal `\|u\|`, nodal von Mises, maxima   | `crates/core/src/fem`    |
| 8   | Display  | Surface fields, displacement | Color map, legend, deformed shape        | `src/viewer`             |

## 2. Decisions

| Item          | Decision                                                                                         |
| ------------- | ------------------------------------------------------------------------------------------------ |
| Element       | TET10, node order of section 5                                                                   |
| Kernel        | Small strain: `K_e = Σ Bᵀ D B detJ w`. M3 adds a separate Total Lagrangian kernel.               |
| Boundary      | Curved: the boundary mid-edge nodes move to the STL surface                                      |
| Material      | Isotropic. `E = E_xy`, `ν = ν_xy` and the density of the filament preset. 100% infill, no walls. |
| Supports      | Fixed, Resting, Resting (can lift) (section 16)                                                  |
| Loads         | Pressure, force, self-weight                                                                     |
| Linear solver | PCG with a 3 × 3 block Jacobi preconditioner, no new dependency                                  |
| Thread        | The existing Web Worker (`src/core.worker.ts`)                                                   |
| Results       | Displacement magnitude, von Mises stress, deformed shape                                         |
| Tests         | Rust unit tests and the cantilever benchmark                                                     |

## 3. Units and frames

- [x] The core uses mm, N, MPa, tonne (`docs/design/0001-plan.md` section 3).
- [x] The STL is in the file unit. The solve request gives `scale = UNITS[unit]` (mm for each file unit). The core multiplies the node positions by `scale`. The core returns the displacement in mm.
- [x] The mesh is in the part frame. The UI converts the force directions and the gravity from the usage frame to the part frame with `usageToPart` before the request.
- [x] Density: `ρ [t/mm³] = ρ [kg/m³] × 1e-12`. Gravity: `g = 9810 mm/s²`. Body force: `b = ρ g` in N/mm³.

## 4. Checks (stage 1)

The support and load checks move from "Check & solve" to "Supports & loads" (`docs/design/0001-plan.md` section 7.5). They do not need the mesh.

- [x] Show the checks in `SupportsStep.vue`.
- [x] The "Next" button of "Supports & loads" stays disabled while a check fails. Change `canGo` so that steps 3 and 4 need all support and load checks.
- [x] If the current step is after "Supports & loads" and a check fails (for example, the user removes a support from the summary), go back to "Supports & loads".
- [x] Keep the mesh checks in "Check & solve".
- [x] Rigid-body check. Use the STL vertices of the supported entities:
  - Fixed face: all vertices of its triangles. Fixed edge: its polyline points. Fixed vertex: its point. Each point blocks the 3 directions.
  - Resting: each vertex of the face blocks the direction of the angle-weighted vertex normal of the face.
  - For each blocked direction `d` at a point `p`, add the row `[d, (p - c) × d] / s` to a 6-column matrix. `c` is the center of the bounding box and `s` is its diagonal.
  - Sum `AᵀA` (6 × 6). Compute its eigenvalues with the Jacobi method. The part is held if the smallest eigenvalue divided by the largest is more than `1e-10`.
  - If not, name the free motion from the eigenvector of the smallest eigenvalue ("The part can slide along X", "The part can turn around Z"). The animation of `docs/design/0001-plan.md` section 8.1 is a later upgrade.
- [x] Unit test (Vitest): a cube fixed on one face is held. A cube that rests on one face is not held (3 free motions). A cube that rests on 3 orthogonal faces is held.

## 5. TET10 (stage 2)

- [x] Make one mid-edge node for each tet edge. Use a map from the sorted node pair to the node index. Put the node at the edge midpoint.
- [x] Node order: corners 0 to 3, then the mid nodes of the edges (0,1), (1,2), (2,0), (0,3), (1,3), (2,3).
- [x] Make the boundary TRI6 faces from `boundary_triangles(&tets)`, with the order: corners 0 to 2, then the mid nodes of the edges (0,1), (1,2), (2,0). Keep `boundary_face_ids`.
- [x] Give each mid node a `Lock`:
  - Both ends on the same STL face, or the edge is on boundary triangles of only one face id: `Face(f)`.
  - Both ends on the same sharp edge `e` (`Edge(e)` or a corner at an end of `e`): `Edge(e)`.
  - Else: `Free`.
- [x] Move each `Face(f)` mid node with `project_face` and each `Edge(e)` mid node with `project_edge` (`mesh/quality.rs`). Make these two functions `pub(crate)`.
- [x] After each move, compute `detJ` at the 4 quadrature points and at the 10 nodes of each tet that contains the node. If one value is not positive, or if it is less than `0.1 ×` the value of the straight tet, put the node back at the midpoint.
- [x] Count the nodes that stay straight. Show a warning if they are more than 1% of the boundary mid nodes.
- [x] Keep the TET10 mesh in the Rust `Part` after the mesh request, so that the solve can use it. The mesh request returns the same render data as now.
- [x] Draw each TRI6 face as 4 linear triangles, so that the curved surface shows.
- [x] Unit test: the TET10 volume of a meshed `cylinder.stl` is nearer to the STL volume than the TET4 volume, with a relative error less than 0.2%.

## 6. Element (stage 3)

- [x] Add the module `crates/core/src/fem/` with `shape.rs` (TET10 and TRI6), `quadrature.rs`, `elastic.rs` (isotropic `D`, 6 × 6 Voigt), `element.rs`.
- [x] TET10 shape functions, with `L = 1 - ξ - η - ζ`: `N_0 = L(2L - 1)`, `N_1 = ξ(2ξ - 1)`, `N_2 = η(2η - 1)`, `N_3 = ζ(2ζ - 1)`, `N_4 = 4ξL`, `N_5 = 4ξη`, `N_6 = 4ηL`, `N_7 = 4ζL`, `N_8 = 4ξζ`, `N_9 = 4ηζ`.
- [x] TRI6 shape functions, with `L = 1 - ξ - η`: `N_0 = L(2L - 1)`, `N_1 = ξ(2ξ - 1)`, `N_2 = η(2η - 1)`, `N_3 = 4ξL`, `N_4 = 4ξη`, `N_5 = 4ηL`.
- [x] Analytical derivatives of the shape functions.
- [x] Quadrature:
  - TET10 stiffness and mass: 4 points, `a = (5 - √5) / 20`, `b = (5 + 3√5) / 20`, weights `1/24`. This rule is exact for `BᵀDB` on a straight tet.
  - TRI6 tractions: 3 points `(1/6, 1/6)`, `(2/3, 1/6)`, `(1/6, 2/3)`, weights `1/6`.
- [x] Use `[[f64; 3]; 3]` for `J`. Add `det3` and `inv3`. Do not add a linear algebra crate.
- [x] Engineering shear strain in the Voigt vector (`γ = 2ε`).
- [x] Unit tests:
  - [x] Partition of unity: `Σ N_i = 1` and `Σ ∂N_i = 0` at random points.
  - [x] Derivatives against central finite differences.
  - [x] Quadrature: exact integrals of the monomials up to degree 2 on the reference tet and triangle.
  - [x] `K_e` is symmetric and has rank 24 (30 - 6 rigid-body modes).
  - [x] Patch test: a linear displacement field on a 2-tet mesh with straight and with moved mid nodes gives a constant stress.

## 7. Assembly and loads (stage 4)

- [x] Make the CSR pattern once from the node adjacency of the tets. Use 3 × 3 blocks (BSR). Store the full matrix, not only one triangle, so that the matrix-vector product is simple.
- [x] Add each `K_e` into the blocks. Use a sorted column list in each row to find the position.
- [x] Self-weight: `f_i += ∫ N_i b dV` with the 4-point rule.
- [x] Pressure (dead load, `docs/design/0001-plan.md` section 7.3): `f_i += ∫ N_i p n dA` on each TRI6 face of the selected STL faces. Use `n dA = (∂x/∂ξ × ∂x/∂η) dξ dη` on the curved face. Push gives `p < 0` (along `-n`).
- [x] Force: the traction is `t = F / A`. `A` is the TRI6 area of all the selected faces, from the same 3-point rule. Then `f_i += ∫ N_i t dA`. Thus the sum of the nodal forces is exactly `F`.
- [x] Add the loads on the same face.
- [x] Unit test: the sum of the nodal forces of each load is equal to its resultant (force: `F`, pressure: `p ∫ n dA`, self-weight: `ρ g V`).

## 8. Supports (stage 5)

The solver works with a projector `P_n` (3 × 3) at each node. `P_n` removes the blocked directions. This is the same as the local rotation of the DOFs in `docs/design/0001-plan.md` section 11, but the matrix does not change.

- [x] Fixed face: all nodes of its TRI6 faces. Fixed edge: the nodes with `Edge(e)`, and the corner nodes at the ends of `e`. Fixed vertex: the node with `Corner(v)`. For these nodes, `P_n = 0`.
- [x] Resting face `f`: at each node of its TRI6 faces, block the area-weighted average of the TRI6 normals of `f` at that node.
- [x] More than one Resting at a node: block each normal. Orthonormalize the normals (Gram-Schmidt, drop a normal that is nearly parallel to the others). Three normals give `P_n = 0`.
- [x] Fixed wins: if a node is fixed, ignore its Resting normals.
- [x] `P_n = I - Σ n_k n_kᵀ`.

## 9. Solve (stage 6)

- [x] Add the module `crates/core/src/solver/` with `pcg.rs`.
- [x] Projected PCG: solve `P K P u = P f` with `u = P u`. Apply `P` to the residual and to the preconditioned residual.
- [x] Block Jacobi: at each node, invert `P_n K_nn P_n + (I - P_n)`, then apply `P_n`.
- [x] Start from `u = 0`. Stop when `‖r‖ / ‖P f‖ < 1e-4`. Stop with an error after `max(1000, 2 × n_dof)` iterations.
- [x] If `pᵀ K p ≤ 0`, stop with the error "The part can move. Add a support." (The check of stage 1 must prevent this.)
- [x] Send a progress message every 50 iterations: stage "Solve", iteration, relative residual.
- [x] Cancel: the UI terminates the worker and starts a new one. Keep the STL bytes in the store, so that the next request loads the part again. A shared cancel flag needs `SharedArrayBuffer` (`docs/design/0001-plan.md` section 4) and is a later upgrade.
- [x] Unit test: PCG on a small symmetric positive definite matrix gives the same result as a dense Cholesky solve in the test.

## 10. Post (stage 7)

- [x] Displacement magnitude at each node.
- [x] Stress `σ = D B u_e` at the 4 quadrature points of each tet. Von Mises from `σ`.
- [x] Nodal values: the 4 quadrature values give one linear field in the tet. Evaluate it at the 4 corners. Each mid node takes the average of its two corners. Average the values of the tets at each node, weighted by the tet volume.
- [x] Return the maximum displacement, the maximum von Mises stress (quadrature value, not the nodal value) and their positions.
- [x] Return the surface fields for the render vertices of stage 2 (displacement vector, `|u|`, von Mises). Send them as `Float32Array` and transfer them.

## 11. Display (stage 8)

- [x] Add the vertex attributes `scalar` (float) and `displacement` (vec3) to the mesh program.
- [x] Color map: a 256 × 1 texture with the colors of the current legend in `ViewPort.vue`. Map the scalar from `[0, max]`.
- [x] Two fields: "Stress" (`σ_vm` in MPa) and "Bend" (`|u|` in mm). Each legend goes from 0 to the maximum.
- [x] Deformed shape: `position + scale × displacement` in the vertex shader. The slider `p.scale` gives `scale`. Start with the scale that makes the maximum displacement 5% of the bounding box diagonal.
- [x] Show the numbers of the legend from the result. Show the maximum position with a marker.

## 12. API and worker

- [x] `Part::solve(input) -> Solution` in `api.rs`. Inputs as flat typed arrays:
  - `material: [E, ν, ρ]`, `gravity: [gx, gy, gz]` (zero if self-weight is off), `scale`.
  - Supports: `fixed_faces`, `fixed_edges`, `fixed_vertices`, `rests_on_faces` (`Vec<u32>`).
  - Loads: `load_faces` (`Vec<u32>`, the face ids of all loads), `load_offsets` (`Vec<u32>`, start of each load in `load_faces`), `load_values` (`Vec<f64>`, 4 values for each load: kind `0` pressure or `1` force, then `p, 0, 0` or `Fx, Fy, Fz`, in MPa or N).
- [x] If the `Part` has no mesh, `solve` makes it first (`docs/design/0001-plan.md` section 8.2).
- [x] `Result` keeps `maxBend` and `maxVonMises`. Remove `safetyFactor`, `weakest`, `cause` and the verdict from the store and from `ResultsStep.vue`. The failure index of M2 (`docs/design/0001-plan.md` section 14) adds a verdict again.
- [x] Add the request `{ type: 'solve', ... }` to `src/core.ts` and `src/core.worker.ts`.
- [x] Replace the placeholder `runSolve` in `src/stores/project.ts`. Add the material values to `FILAMENTS` (`E`, `nu`, `density` from `docs/reference/materials/README.md`). TPU uses `E = 30 MPa`, `ν = 0.49` until M3.

## 13. Cantilever benchmark

- [x] Integration test `crates/core/tests/cantilever.rs`. Make the TET4 mesh of a box in the test (structured, 6 tets for each hexahedron), not with the mesher, so that the test checks only the FEM.
- [x] Beam: `L = 100 mm`, `b = h = 10 mm`, `E = 2000 MPa`, `ν = 0.3`. Fix the face `x = 0`. Apply the force `P = 10 N` along `-z` on the face `x = L`.
- [x] Reference (Timoshenko): `δ = P L³ / (3 E I) + P L / (κ G A)`, `κ = 5/6`.
- [x] Meshes with 1, 2 and 4 elements through the height. The error decreases each time. The error on the finest mesh is less than 2%.
- [x] Equilibrium: the reactions `K u - f` at the fixed nodes sum to `-P`, with a relative error less than `1e-3`.
- [x] End-to-end in Rust: `assets/bracket.stl`, mesh, solve, no error, finite values.

## 14. Waves

Each wave ends with green tests and one commit.

| Wave | Content                                                    | Sections    |
| ---- | ---------------------------------------------------------- | ----------- |
| 1    | Checks in "Supports & loads", rigid-body check             | 4           |
| 2    | `fem`: shape functions, quadrature, `D`, `K_e`, unit tests | 6           |
| 3    | TET10 conversion, curved boundary, TRI6 faces              | 5           |
| 4    | Assembly, loads, supports, PCG, cantilever benchmark       | 7, 8, 9, 13 |
| 5    | Post, API, worker, store                                   | 10, 12      |
| 6    | Viewer: color map, legend, deformed shape                  | 11          |
| 7a   | Preconditioner interface, flexible CG, exact progress      | 17.2        |
| 7b   | p-multigrid transfer and Galerkin coarse matrix            | 17.3        |
| 7c   | Chebyshev smoother and eigenvalue estimate                 | 17.4        |
| 7d   | V-cycle preconditioner, coarse PCG, default solver         | 17.5        |
| 7e   | Benchmark and tuning                                       | 17.6        |

| 8 | Resting (can lift): active set contact | 16 |

Waves 1 and 2 do not depend on each other. Wave 3 needs wave 2 (the `detJ` check). Waves 7a to 7e are in sequence. 7b and 7c only need 7a and can run at the same time. Wave 8 needs wave 7d.

## 15. Later

| Item                                     | Add it when                                         |
| ---------------------------------------- | --------------------------------------------------- |
| Memory and DOF estimate before the solve | A part reaches the 4 GB WebAssembly limit           |
| SA-AMG below TET4 (section 17.7)         | The coarse PCG needs more than about 200 iterations |
| rayon element loop                       | M5 (threads)                                        |
| Transversely isotropic `D`               | M2                                                  |

## 16. Resting (can lift) (stage 9)

A "Resting (can lift)" face is frictionless contact with a rigid wall, with no gap at the start. The face can slide on the wall and can lift off, but it cannot go into the wall. At a node with the outward normal `n`:

| Condition      | Equation                 | Meaning                                        |
| -------------- | ------------------------ | ---------------------------------------------- |
| No penetration | `g = u · n ≤ 0`          | The node does not go into the wall             |
| Push only      | `λ = -(K u - f) · n ≥ 0` | The wall pushes on the part, it does not pull  |
| Complementary  | `λ g = 0`                | The wall pushes only where the node touches it |

The solver uses a primal-dual active set loop around the linear solve. Each step is a "Resting" solve (section 8) on the active faces only.

- [x] Support kind `lift` (UI "Resting (can lift)"), on the same targets as "Resting". Each face lifts independently. API: a new array `liftFaces`.
- [x] Decide contact for each TRI6 face first. The node forces of a TRI6 face are zero at the corners for a uniform pressure, so a node sign test is not reliable at the start. Face values: `λ_f` = sum of `λ` at its 6 nodes, `g_f` = `u · n` at the face center (TRI6 shape functions).
- [x] Start with all faces active (the same as "Resting"). After each solve: an active face stays active if `λ_f > 0`, an open face becomes active if `g_f > 0`. A node is blocked on a lift face if one or more active faces of that lift face use it.
- [x] If the face active set repeats, or if it does not change but a node fails the stop check, continue with one contact state for each node and each lift face. At a node on 2 lift faces (for example the corner of 2 walls), each face opens and closes on its own. An active state stays active if `λ > 0`, an open state becomes active if `g > 0`. A face is active if at least one of its nodes is active on its lift face. This permits contact on a part of a TRI6 face.
- [x] Node values: `g = u · n` with the normal `n` of the lift face at the node. `λ` is the multiplier of the lift face in the support reaction: `r = -Σ λᵢ nᵢ` on all normals that hold the node.
- [x] One normal for each node and each "Resting" or "Resting (can lift)" face: the area-weighted mean of the face normals at the node. On a curved face with coarse facets (for example a hole with 8 facets), the node can slide along the face.
- [x] Stop when the active set does not change, no blocked node has `λ < 0` and no free node has `g > 0`. Stop with the error "The contact did not converge." after 50 steps.
- [x] Start each PCG solve from the last `u` and solve to a tolerance of 1e-8. With a larger tolerance, the solve can stop at iteration 0, and the residual at a free node can be larger than its contact force.
- [x] Lift-off: after each update, do the rigid-body check of section 4 on the active set (port `src/rigid.ts` to Rust, 6 × 6). If the check fails, stop with "The part lifts off. Add a support or change the loads."
- [x] Stage 1 checks: a "Resting (can lift)" face counts as "Resting" (bilateral). The solve finds the lift-off.
- [x] Multigrid (wave 7): the projectors change at each step. Build the coarse matrix and the smoother again. Keep the rest.
- [x] Progress: stage "Contact k", then the PCG iterations.
- [x] Result: the state of each face of a "Resting (can lift)" support (touches or open). The viewer shows the open faces with a tint.
- [x] Tests:
  - A clamped cantilever with a "Resting (can lift)" face under its free end. An upward load: the face opens and the result is the same as with no face. A downward load: the face stays active, no node goes into the wall and the wall does not pull on a node that touches it.
  - A partial contact case: at the end, `g ≤ 1e-9 · size` at all nodes and `λ_f ≥ 0` on all active faces. With 3 mesh sizes, `λ ≥ 0` at all nodes that touch the wall.
- [x] Tests with more than one "Resting (can lift)" face. Each part has a linear test and a large-rotation test. The checks: `g ≤ 1e-9 · size` at all nodes, `λ ≥ 0` at all nodes that touch a wall, and the support reactions balance the load.
  - A beam on 3 lift pads.
  - A block between 2 opposite lift walls.
  - A plate with 2 pin holes. Each hole has 2 half-cylinder lift faces.
  - An L-part on 2 perpendicular lift walls, with a diagonal load.

### 16.1 Contact between 2 sides

A "Contact" support (kind `contact`) is frictionless contact between 2 regions of the part. Side A is faces, edges or vertices. Side B is faces. Both sides are deformable. The solve input `contacts` holds one block for each pair: the type of side A (0 face, 1 edge, 2 vertex), the count and the ids of side A, then the count and the face ids of side B.

- Node to surface, in 2 passes. The nodes of A cannot go through the faces of B. When A is faces, the nodes of B also cannot go through the faces of A. A node of the target face is not paired with that face. When 2 pairs give the same row (a node on a face of a matching mesh), the solver keeps one.
- For each node, the pair is the nearest point on the target faces (TRI6 shape functions `N_i` at the point). The normal `n` points from the target into the part. The row is `c = n` on the node and `-N_i n` on the face nodes. The gap is `g = Σ c · (X + u)`. The pair force is equal and opposite on the node and on the face nodes.
- A "Resting (can lift)" face is the same pair with a fixed rigid wall: the row has the node term only. Lift and contact use one code in `fem/contact.rs` (`ActiveSet`): the active set, the gap sign, the force sign, the stop rules, the tolerances and the plastic unload. With contact pairs, the active set starts in the node phase. An active pair stays active if `λ > 0`. An open pair becomes active if `g > 0`. On a node of a QUAD8 face of the slot, `λ` is the larger of the nodal force and the contact pressure `p` of `M p = f` (face mass matrix `M = ∫ Nᵢ Nⱼ dA` on the active nodes of the slot). The consistent forces of a uniform pressure are negative at the QUAD8 corners, but `p` is the same at each node. On the other nodes `λ` is the nodal force, because the consistent forces of a positive pressure on a TRI6 face are not negative. The solve converges when the set does not change and each active pair has `g ≤ 1e-10 · size`.
- The active pairs are ties in the PCG (`Couplings` in `solver/pcg.rs`). The projection removes the tie rows from the search space, and a Schur-complement preconditioner keeps the iteration count low. The tie force comes from the projected residual.
- Linear path: the pairs, the nearest points and the normals come from the start shape. The gap is the start gap plus the relative normal motion.
- Result: the faces of A and B that touch go into `openFaces`. The viewer does not show them with a color, because a color can be confused with the result color scale.
- Tests (`crates/core/tests/contact.rs`): 2 cantilevers with a gap of 0.2, a C-shape that closes on its arm, each linear and with large rotations, and a cantilever edge that closes on a face.

Friction (sticking up to `μ λ`) is a later item.

## 17. p-multigrid preconditioner (stage 10)

### 17.1 Design

The preconditioner is a two-level V-cycle. The sources and the comparisons are in `docs/design/0004-p-multigrid-research.md`. The fine level is the TET10 mesh (p = 2). The coarse level is the TET4 mesh on the corner nodes of the same tets (p = 1). The corner nodes are the first nodes of `Tet10Mesh::nodes` (section 5), so coarse node `i` is fine node `i`.

| Item          | Decision                                                                          |
| ------------- | --------------------------------------------------------------------------------- |
| Transfer      | `T = Q_f P Q_c`, restriction `T^T`                                                |
| `P`           | Corner: identity. Mid-edge node of edge `(a, b)`: `(u_a + u_b) / 2`               |
| `Q_c`         | The fine projector of the same corner node (section 8)                            |
| Coarse matrix | Galerkin `A_c = T^T A T`, plus `I - Q_c` on the diagonal blocks                   |
| Smoother      | Chebyshev, degree 2, on `D^-1 A`, `D` = projected 3 × 3 block Jacobi (section 9)  |
| Interval      | `[0.1 λ, 1.1 λ]`, `λ` = largest eigenvalue of `D^-1 A` from 10 Lanczos steps      |
| Cycle         | V(2, 2): 2 smoother calls before and 2 after the coarse correction                |
| Coarse solve  | PCG with block Jacobi on `A_c`, to a relative residual of `1e-2` or 30 iterations |
| Outer solver  | Flexible CG (the inner PCG is not a fixed linear operator)                        |
| Precision     | `f64` everywhere                                                                  |

Rules for all kernels, so that a later wave can add threads (WASM threads, `rayon`) with no change of algorithm:

- Each loop writes only the output rows that it owns (one BSR row, one node, or one coarse node). No `+=` into rows of other nodes in a hot loop. Use gathers, not scatters.
- Reductions (dot products, norms) use a fixed order.
- `apply` does not allocate. Keep the work vectors in the preconditioner struct (`&mut self`).

### 17.2 Interface, flexible CG, progress (wave 7a)

- [x] `BsrMatrix::mat_vec_into(&self, x, y)`: writes into `y`, no allocation. `mat_vec` calls it.
- [x] `BsrMatrix::pattern(n, cells)`: the sparsity of a mesh from its cells (TET10 or TET4). `assemble` uses it.
- [x] `trait Preconditioner { fn apply(&mut self, r: &[f64], z: &mut [f64]); }`. Move block Jacobi into `BlockJacobi`, which implements the trait. `pcg::solve` takes `&mut dyn Preconditioner`.
- [x] Flexible CG: `β = z_new · (r_new - r_old) / (z_old · r_old)` (Polak-Ribière). It is the same as the current `β` for a fixed preconditioner.
- [x] Progress every 10 iterations, and one last call with the exact iteration count at the end.
- [x] Test: the bracket and cantilever iteration counts with `BlockJacobi` stay within 2% of the current counts.

### 17.3 Transfer and coarse matrix (wave 7b)

File: `crates/core/src/solver/pmg.rs`.

- [x] `Transfer::new(n_nodes, tets, projectors)`: the number of corner nodes, the edge `(a, b)` of each mid-edge node, and for each corner the list of its mid-edge nodes (CSR). Check that all corner indices are lower than all mid-edge indices.
- [x] `prolong(z_c, z_f)`: loop over fine nodes. Corner `i`: `Q_f,i Q_c,i z_c,i`. Mid-edge node `m` of `(a, b)`: `Q_f,m (Q_c,a z_c,a + Q_c,b z_c,b) / 2`.
- [x] `restrict(r_f, r_c)`: loop over coarse nodes (gather). `r_c,i = Q_c,i (Q_f,i r_f,i + Σ_m Q_f,m r_f,m / 2)`, over the mid-edge nodes `m` of corner `i`.
- [x] `coarse_matrix(A)`: loop over coarse rows `i`. For each fine node `a` that `i` feeds (weight 1 or 1/2), for each block `A_ab`, for each corner `j` that feeds `b`: add `w_ia w_jb Q_c,i Q_f,a A_ab Q_f,b Q_c,j` to block `(i, j)`. Sparsity from `BsrMatrix::pattern` on the TET4 cells. Add `I - Q_c,i` to the diagonal blocks.
- [x] Tests:
  - `y · prolong(x) = restrict(y) · x` for random vectors.
  - A fixed mid-edge node gets zero from `prolong`.
  - `A_c` is symmetric.
  - On a straight mesh with no supports, `A_c` times each of the 6 rigid-body modes is near zero.

### 17.4 Smoother (wave 7c)

- [x] `lambda_max(A, D)`: 10 steps of block Jacobi PCG on a fixed pseudo-random projected vector. Make the Lanczos tridiagonal matrix from the CG `α` and `β`. Get its largest eigenvalue with Sturm bisection.
- [x] `Chebyshev { degree, low, high }`: the standard three-term recurrence for `x ← x + p(D^-1 A) D^-1 (b - A x)`. Apply `Q` after each step.
- [x] Tests:
  - On a small matrix, `lambda_max` is within 10% of the dense largest eigenvalue of `D^-1 A`, and not more than it.
  - The smoother operator is symmetric: `y · S x = x · S y`.
  - The smoother decreases `‖e‖_A` for a random error.

### 17.5 V-cycle (wave 7d)

- [x] `Multigrid::new(A, tets, projectors)`: the transfer, `A_c`, the two block Jacobi inverses, `lambda_max` and the work vectors.
- [x] `apply(r, z)`: `z = 0`. Two smoother calls. `r_c = restrict(r - A z)`. Coarse PCG on `A_c`. `z += prolong(z_c)`. Two smoother calls.
- [x] `solve_linear` uses `Multigrid`. `BlockJacobi` stays as the smoother scaling and the coarse preconditioner.
- [x] Tests:
  - The cantilever and bracket results stay within 0.5% of the block Jacobi results (max `|u|`, max von Mises).
  - The outer iteration count is less than 1/5 of the block Jacobi count.
  - All current tests pass.

The coarse PCG limit is 150 iterations. Release measurements selected this value over the initial limit of 30 iterations.

| Case                              | Coarse limit | Outer iterations | Setup (ms) | Solve (ms) |
| --------------------------------- | -----------: | ---------------: | ---------: | ---------: |
| Bracket, block Jacobi             |            - |              997 |       8.30 |      71.57 |
| Bracket, multigrid                |          150 |               44 |      10.02 |      68.91 |
| Cantilever `nz = 4`, block Jacobi |            - |            1 241 |     123.12 |   1 234.15 |
| Cantilever `nz = 4`, multigrid    |          150 |               38 |     156.51 |     734.96 |

### 17.6 Benchmark and tuning (wave 7e)

- [x] Release timings (setup, solve, iterations) for the bracket, the 3 cantilever meshes and one cantilever mesh with about 200 000 DOFs. Compare with block Jacobi.
- [x] Try these settings and keep the one with the lowest total time:
  - coarse solve: 5, 10 or 20 iterations, or `1e-2`,
  - Chebyshev degree 1, 2 or 3,
  - V(1, 1) or V(2, 2),
  - lower bound 0.1 or 0.3.
- [x] Write the table of results in this section.

The results use one native release run. Setup includes assembly, load and projector construction, and preconditioner construction. Solve includes the outer solve and all preconditioner calls. The coarse share is the coarse PCG time divided by the solve time.

| Case                |    DOFs | Preconditioner | Iterations | Setup (ms) | Solve (ms) | Coarse share |
| ------------------- | ------: | -------------- | ---------: | ---------: | ---------: | -----------: |
| Bracket             |   2 073 | Block Jacobi   |        997 |      10.83 |      70.86 |         0.0% |
| Bracket             |   2 073 | Multigrid      |         55 |      11.48 |      94.45 |        63.1% |
| Cantilever `nz = 1` |     567 | Block Jacobi   |        324 |       2.75 |       6.04 |         0.0% |
| Cantilever `nz = 1` |     567 | Multigrid      |         15 |       2.51 |       5.31 |        55.6% |
| Cantilever `nz = 2` |   3 075 | Block Jacobi   |        626 |      16.52 |      67.05 |         0.0% |
| Cantilever `nz = 2` |   3 075 | Multigrid      |         18 |      18.69 |      46.09 |        61.8% |
| Cantilever `nz = 4` |  19 683 | Block Jacobi   |      1 241 |     122.63 |   1 217.07 |         0.0% |
| Cantilever `nz = 4` |  19 683 | Multigrid      |         42 |     148.35 |     942.87 |        48.1% |
| Cantilever `nz = 9` | 196 023 | Block Jacobi   |      2 815 |   1 489.90 |  38 706.93 |         0.0% |
| Cantilever `nz = 9` | 196 023 | Multigrid      |         52 |   1 766.35 |  11 853.26 |        45.9% |

All multigrid results stay within 0.5% of block Jacobi for maximum deformation and maximum von Mises stress. The ignored `release_benchmark` tests in `bracket.rs` and `cantilever.rs` reproduce these measurements.

The tuning runs start with the wave 7d configuration. The coarse tolerance is `1e-2`. The table gives results for the large cantilever mesh. Timing varies with system load, so close settings need repeated runs.

| Coarse limit | Degree | Cycle   | Lower bound | Iterations | Setup (ms) | Solve (ms) | Total (ms) |
| -----------: | -----: | ------- | ----------: | ---------: | ---------: | ---------: | ---------: |
|            5 |      2 | V(2, 2) |         0.1 |      3 498 |   1 701.68 | 465 694.02 | 467 395.70 |
|           10 |      2 | V(2, 2) |         0.1 |        736 |   1 810.10 | 120 256.04 | 122 066.14 |
|           20 |      2 | V(2, 2) |         0.1 |        396 |   1 739.01 |  65 760.99 |  67 500.00 |
|          150 |      2 | V(2, 2) |         0.1 |         53 |   1 795.07 |  14 357.37 |  16 152.44 |
|          150 |      1 | V(2, 2) |         0.1 |         71 |   1 780.76 |  15 254.41 |  17 035.17 |
|          150 |      3 | V(2, 2) |         0.1 |         62 |   1 687.89 |  18 289.64 |  19 977.53 |
|          150 |      2 | V(1, 1) |         0.1 |         75 |   1 759.29 |  15 308.61 |  17 067.90 |
|          150 |      1 | V(1, 1) |         0.1 |         77 |   1 699.57 |  16 477.09 |  18 176.66 |
|          150 |      2 | V(2, 2) |         0.3 |         52 |   1 766.35 |  11 853.26 |  13 619.61 |

The kept setting uses coarse limit 150 with tolerance `1e-2`, Chebyshev degree 2, V(2, 2), lower bound 0.3 and upper bound 1.1. It has the lowest total time, with the large mesh as the main factor. The values are named constants in `pmg.rs`.

### 17.7 Later

| Item                                                             | Add it when                                            |
| ---------------------------------------------------------------- | ------------------------------------------------------ |
| Smoothed-aggregation AMG below TET4, with the 6 rigid-body modes | The coarse PCG needs more than about 200 iterations    |
| `f32` preconditioner                                             | Memory bandwidth limits the time (measure it first)    |
| Direct coarse solve (sparse Cholesky)                            | A symbolic factorization shows that the memory is safe |
| Threads                                                          | M5. The kernels of 17.1 are ready for them.            |
| Rebuild only `A_c` and `D` for each contact step                 | Wave 8                                                 |
