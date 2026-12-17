# Optimize shape

Status: Open

In the Results step, below Refine, an "Optimize" subsection removes material that carries little load. It can make holes. It changes the geometry of the part, so the walls and the infill are made again around each new surface. The result is a new part that the user can solve, examine and download as an STL file.

## 1. Method

The optimization has two phases.

| Phase         | Mesh                                         | Walls                                            | Cost of an iteration   | Iterations     |
| ------------- | -------------------------------------------- | ------------------------------------------------ | ---------------------- | -------------- |
| 1. Fixed mesh | The mesh of the last solve (the design mesh) | A material band that follows the current surface | 1 linear solve         | About 20 to 60 |
| 2. Fitted     | A new mesh of the current surface, each time | The wall cells of the mesher                     | 1 mesh, 1 linear solve | 3              |

Phase 1 finds the topology. Phase 2 corrects the error of the material band with the real wall mesh. After phase 2, the app makes the last mesh and runs the simulation with the settings of the user.

The design space is the original part. The optimization removes material, and it can put material back inside the original part. It does not add material outside the original part.

## 2. Design field

| Item              | Decision                                                                                                                                                                                                                                                                                                              |
| ----------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Field             | `ψ` at the corner nodes of the design mesh, from -1 to 1. Material is where `ψ > 0`. At the start, `ψ = 1` at all nodes                                                                                                                                                                                               |
| Linear cells      | Each cell of the design mesh is split into linear tets (tet: 1, prism: 3, pyramid: 2). The diagonal of each quad face starts at its node with the smallest index                                                                                                                                                      |
| Surface           | Marching tetrahedra on the linear tets at `ψ = 0`, plus the boundary faces of the design mesh where `ψ > 0`. The cut point on an edge stays in the middle 60 % of the edge                                                                                                                                            |
| Face ids          | A triangle on the original boundary keeps the face id of its boundary face. All triangles of the new surfaces get one new face id, the original face count. A face that the optimization removes stays as an empty face, so the face ids do not change. The edge and vertex ids come again from the feature detection |
| Depth             | Distance from a point to the current surface: the smaller of the distance to the new surfaces and the distance to the boundary of the design mesh                                                                                                                                                                     |
| Frozen nodes      | `ψ = 1` stays at all nodes nearer than the filter radius to a node with a load, a support (fixed, rests on, lift, displacement), a contact or a support point. If all nodes are frozen, `optimizeStart` gives an error                                                                                                |
| Filter radius `R` | `max(2 × wall thickness + line width, 1.5 × mesh size)`. It sets the smallest member and the smallest hole                                                                                                                                                                                                            |

## 3. Material band (phase 1)

Each linear tet has 8 sample points of equal volume: the centroids of the 4 corner tets and of the 4 tets of the inner octahedron of its midpoint split. Each sample point is one of three types.

| Type   | Condition                          | Stiffness                   | Density         |
| ------ | ---------------------------------- | --------------------------- | --------------- |
| Void   | `ψ ≤ 0`                            | `10⁻⁶ ×` the wall stiffness | 0               |
| Wall   | `ψ > 0` and depth ≤ wall thickness | The wall stiffness          | 1               |
| Infill | `ψ > 0` and depth > wall thickness | The infill stiffness        | Infill fraction |

The stiffness matrix `D` of a cell is the mean of the `D` of its sample points. The infill stiffness is the wall stiffness times `core_modulus(1, infill, n)`, thus the `D` of a cell is the wall `D` times a factor. The mass of a cell is its volume times the mean density. The wall stiffness is `part_d` and the infill stiffness is `core_material` (`fem/elastic.rs`). With no walls, the band has zero thickness and all material is infill.

Ceiling: the mean of `D` in a cell is an upper bound for the stiffness of a cell that the surface cuts. Phase 2 corrects it.

## 4. Update rule

One iteration:

1. Solve `K(ψ) u = f` with the supports, the loads and the solver of the linear solve. `f` and the support state come from the last solve. The solve starts from `u` of the iteration before and stops at a relative residual of 10⁻³. Ceiling: the weight of the part in `f` does not change with `ψ`.
2. Sensitivity of each cell: `α_e = (½ u_eᵀ K_e u_e) / m_e` (strain energy for each unit of mass). For a void cell, `α_e = 10⁻⁶ × (½ u_eᵀ K_e u_e) / V_e` with the wall stiffness, so a hole stays open unless the strain near it is very large.
3. Filter: the value at a design node is the mean of `α_e` of the cells with a centre nearer than `R`, with the weight `V_e (1 - distance / R)`. Then take the mean with the filtered value of the iteration before (history average).
4. Mass target of the iteration: `m_k = max(m_target, 0.97 m_{k-1})`.
5. Update: `ψ ← clamp(½ (ψ + α̃ / α_ref - λ), -1, 1)` at the nodes that are not frozen. `α_ref` is the mass-weighted mean of `α̃`. Find `λ` by bisection (30 steps) so that the mass with the new `ψ` is `m_k`.
6. Stop when the mass is at most 0.5 % above `m_target` and the mean compliance of the last 5 iterations is less than 0.5 % from the mean of the 5 iterations before, or at 60 iterations.

The limits of `ψ` let holes start inside the part: a node with a low sensitivity goes below 0 in some iterations.

Phase 2 uses the same steps 2 to 5. The cells, their energy and their mass come from the fitted mesh and its linear solve. The filter of step 3 takes the centres of the fitted cells and gives the values at the design nodes. The band mass target is the current band mass times `m_target` divided by the mass of the fitted mesh (both as fractions of the start), so that the fitted mass goes to `m_target`.

Known limits:

- The sensitivity is a heuristic. It ignores the change of the wall band when the surface moves.
- The 8 samples of a linear tet do not resolve a wall that is thinner than the tet. At the new surfaces, the band has less wall volume than the wall mesh (about 9 % less on the simple bracket example), thus the first fitted mesh has more mass than the band. The mass target of phase 2 corrects this.
- The objective is the stiffness for the loads of the last solve at full load. The safety factor is not a constraint. The user reads it in the result after the optimization.
- The optimization uses the linear solve. Plasticity, large deformations and buckling are in the last solve and in the checks of the user.
- No rule for overhangs. A closed void needs bridges when printed.

## 5. New geometry

- The extracted surface becomes the geometry of the part (`Geometry` with given face ids, as `set_geometry` does). The original stays for "Restore the original part".
- Before it becomes the geometry: remove the components with a volume below `R³` (a component with a frozen node stays), and smooth the vertices of the new surfaces (Taubin, 10 steps). The vertices on the original boundary do not move. A vertex goes back to its position before the smoothing if a triangle at it turns by 90° or more.
- The supports and the loads keep their face ids and their points. A face with a support or a load is frozen, thus it stays complete.
- The mesher gets the new geometry with the walls and the infill of the user. The curvature does not limit the element size on the new surface face (`Params::coarse_faces`), because the design mesh does not resolve a smaller detail. This stays until the geometry changes again.

Known limits:

- The mesher can reject a fitted geometry with walls: the quality improvement of the core mesh changes its boundary, or two new surfaces are nearer than the smallest element size. `mesh` then gives an error, and `optimizeRevert` goes back to the last geometry that meshed.
- With walls, a fitted mesh has more nodes than the design mesh (about 4 times on the bracket example), because the wall rules of the mesher make smaller elements at thin infill sections and narrow gaps.

## 6. Core API

`Part` keeps the design state (design mesh, `ψ`, filtered sensitivity, `f`, supports, mass history) from `optimizeStart` to `optimizeEnd`.

| Method                                                              | Function                                                                                                                                                                                                                                                                                                                                                                        |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `optimizeStart(massFraction, wallThickness, lineWidth?, callback?)` | Needs a solved part. The infill, the material, the supports, the loads and the gravity come from the last solve. Runs phase 1 on the CPU. The callback gets the iteration, the mass fraction and the compliance after each solve. If it returns a truthy value, the run stops with an error and the part does not change. Replaces the geometry. Returns the band mass fraction |
| `optimizeStep()`                                                    | Needs a linear solve (no large rotation, large strain or plasticity) on a mesh of the current geometry. Runs one phase 2 update. Replaces the geometry. Returns the mass fraction of the solved mesh                                                                                                                                                                            |
| `optimizeRevert()`                                                  | Goes back to the last geometry that was meshed and solved in phase 2, for example after a mesh error of a fitted geometry. Returns false, with no change, before the first `optimizeStep`                                                                                                                                                                                       |
| `optimizeEnd()`                                                     | Drops the design state                                                                                                                                                                                                                                                                                                                                                          |
| `stl()`                                                             | Binary STL of the current geometry                                                                                                                                                                                                                                                                                                                                              |

`restoreOriginal` also drops the design state.

## 7. User interface

Subsection "Optimize" in the Results step, after "Refine".

| Control                            | Function                                                                                                          |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Slider "Mass to keep"              | 30 % to 95 %, default 70 %, of the mass of the solved part                                                        |
| Button "Optimize shape"            | Runs phase 1, phase 2, the last mesh and the simulation. Disabled as "Refine simulation" is                       |
| Progress                           | Phase, iteration and current mass in the progress display of the solve. "Cancel" restores the part before the run |
| Text after a run                   | "Mass: X g, was Y g" (or percent if the mass is not known)                                                        |
| Button "Restore the original part" | `restoreOriginal`, then mesh. Shown after a run                                                                   |
| Button "Download STL"              | Saves `stl()` in the unit of the part. Shown after a run                                                          |

The summary of the subsection is "not optimized" or the mass fraction. A study file keeps the optimized geometry as an edited part.

## 8. Tests

- Core: a cantilever block at 50 % mass. The mass is within 2 % of the target. The compliance is less than that of the same block with a uniform density change to the same mass. The frozen faces are complete. The surface is closed and the mesher accepts it with walls and without walls.
- Core: a block in bending with walls and 20 % infill. The result has at least one hole (more than one surface component, or genus above 0).
- Core: the split of prisms and pyramids gives matching triangles on shared faces.
- Core, ignored by default: the simple bracket study and the bracket example run phase 1, 3 phase 2 steps and the last mesh (after a mesh error, `optimizeRevert` and the last mesh), and write the STL.
- App: a store test of the run order (start, 3 steps, end, mesh, solve) and of cancel. One e2e test on the bracket example.

## 9. Waves

| Wave | Content                                                                  | Files                |
| ---- | ------------------------------------------------------------------------ | -------------------- |
| O1   | Core: sections 2 to 6 and the core tests                                 | `crates/core`        |
| O2   | App: worker messages, store, subsection, STL download, study file, tests | `src`, `e2e`, `docs` |
| O3   | Review on the example parts, tuning of the constants, documentation      | All                  |
