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

| Item              | Decision                                                                                                                                                         |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Field             | `ψ` at the corner nodes of the design mesh, from -1 to 1. Material is where `ψ > 0`. At the start, `ψ = 1` at all nodes                                          |
| Linear cells      | Each cell of the design mesh is split into linear tets (tet: 1, prism: 3, pyramid: 2). The diagonal of each quad face starts at its node with the smallest index |
| Surface           | Marching tetrahedra on the linear tets at `ψ = 0`, plus the boundary faces of the design mesh where `ψ > 0`                                                      |
| Face ids          | A triangle on the original boundary keeps the face id of its boundary face. All triangles of the new surfaces get one new face id                                |
| Depth             | Distance from a point to the current surface (`Bvh::closest` on the extracted surface)                                                                           |
| Frozen nodes      | `ψ = 1` stays at all nodes nearer than the filter radius to a face, an edge, a vertex or a point with a support, a load or a contact                             |
| Filter radius `R` | `max(2 × wall thickness + line width, 1.5 × mesh size)`. It sets the smallest member and the smallest hole                                                       |

## 3. Material band (phase 1)

Each cell has sample points (a barycentric lattice in each linear tet). Each sample point is one of three types.

| Type   | Condition                          | Stiffness                   | Density         |
| ------ | ---------------------------------- | --------------------------- | --------------- |
| Void   | `ψ ≤ 0`                            | `10⁻⁶ ×` the wall stiffness | 0               |
| Wall   | `ψ > 0` and depth ≤ wall thickness | The wall stiffness          | 1               |
| Infill | `ψ > 0` and depth > wall thickness | The infill stiffness        | Infill fraction |

The stiffness matrix `D` of a cell is the mean of the `D` of its sample points. The mass of a cell is its volume times the mean density. The wall stiffness is `part_d` and the infill stiffness is `core_material` (`fem/elastic.rs`). With no walls, the band has zero thickness and all material is infill.

Ceiling: the mean of `D` in a cell is an upper bound for the stiffness of a cell that the surface cuts. Phase 2 corrects it.

## 4. Update rule

One iteration:

1. Solve `K(ψ) u = f` with the supports, the loads and the solver of the linear solve. `f` and the support state come from the last solve. Ceiling: the weight of the part in `f` does not change with `ψ`.
2. Sensitivity of each cell: `α_e = (½ u_eᵀ K_e u_e) / m_e` (strain energy for each unit of mass). For a void cell, use the wall stiffness and the wall density, so that material can come back.
3. Filter: the value at a design node is the mean of `α_e` of the cells with a centre nearer than `R`, with the weight `V_e (1 - distance / R)`. Then take the mean with the filtered value of the iteration before (history average).
4. Mass target of the iteration: `m_k = max(m_target, 0.97 m_{k-1})`.
5. Update: `ψ ← clamp(ψ + s (α̃ / α_ref - λ), -1, 1)` at the nodes that are not frozen. `α_ref` is the mass-weighted mean of `α̃`. `s = 0.5`. Find `λ` by bisection so that the mass with the new `ψ` is `m_k`.
6. Stop when the mass is at `m_target` and the mean change of the compliance in the last 5 iterations is below 0.1 %, or at 60 iterations.

The limits of `ψ` let holes start inside the part: a node with a low sensitivity goes below 0 in some iterations.

Phase 2 uses the same steps 2 to 5. The cells, their energy and their mass come from the fitted mesh and its linear solve. The filter of step 3 takes the centres of the fitted cells and gives the values at the design nodes. The mass target stays `m_target`.

Known limits:

- The sensitivity is a heuristic. It ignores the change of the wall band when the surface moves.
- The objective is the stiffness for the loads of the last solve at full load. The safety factor is not a constraint. The user reads it in the result after the optimization.
- The optimization uses the linear solve. Plasticity, large deformations and buckling are in the last solve and in the checks of the user.
- No rule for overhangs. A closed void needs bridges when printed.

## 5. New geometry

- The extracted surface becomes the geometry of the part (`Geometry` with given face ids, as `set_geometry` does). The original stays for "Restore the original part".
- Before it becomes the geometry: remove the components with a volume below `R³`, and smooth the vertices of the new surfaces (Taubin, 10 steps). The vertices on the original boundary do not move.
- The supports and the loads keep their face ids and their points. A face with a support or a load is frozen, thus it stays complete.
- The mesher gets the new geometry with no other change (`mesh` with the walls and the infill of the user).

## 6. Core API

`Part` keeps the design state (design mesh, `ψ`, filtered sensitivity, `f`, supports, mass history) from `optimizeStart` to `optimizeEnd`.

| Method                                                                             | Function                                                                                                                                                   |
| ---------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `optimizeStart(massFraction, wallThickness, infill, lineWidth, frozen…, callback)` | Needs a solved part. Runs phase 1. The callback gets the iteration, the mass fraction and the compliance. Replaces the geometry. Returns the mass fraction |
| `optimizeStep()`                                                                   | Needs a linear solve on a mesh of the current geometry. Runs one phase 2 update. Replaces the geometry                                                     |
| `optimizeEnd()`                                                                    | Drops the design state                                                                                                                                     |
| `stl()`                                                                            | Binary STL of the current geometry                                                                                                                         |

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
- App: a store test of the run order (start, 3 steps, end, mesh, solve) and of cancel. One e2e test on the bracket example.

## 9. Waves

| Wave | Content                                                                  | Files                |
| ---- | ------------------------------------------------------------------------ | -------------------- |
| O1   | Core: sections 2 to 6 and the core tests                                 | `crates/core`        |
| O2   | App: worker messages, store, subsection, STL download, study file, tests | `src`, `e2e`, `docs` |
| O3   | Review on the example parts, tuning of the constants, documentation      | All                  |
