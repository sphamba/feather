# Optimize shape

Status: Open

In the Results step, below Refine, an "Optimize" subsection removes material that carries little load. It can make holes. The result is a new part that the user can mesh with the walls and the infill, solve, examine and download as an STL file.

## 1. Method

1. The core optimizes the shape as a **solid** part on the mesh of the last solve (the design mesh): all material has the wall stiffness and the density 1. There are no walls and no infill in the optimization. The loads, the supports and the contacts come from the last solve. The last solve can have walls and infill. Its mesh is only the design space.
2. The core replaces the geometry with the optimized surface.
3. The app meshes the new geometry with the walls and the infill of the user (the normal mesher) and runs the normal solve. The user compares the result with the original part.

The design space is the original part. The optimization removes material, and it can put material back inside the original part. It does not add material outside the original part.

### Why a solid optimization

The earlier method optimized with a wall band (a wall material that follows the current surface, infill inside) and then corrected the mass with fitted meshes. Comparison at 70 % mass, with the same supports, loads and mesh sizes. Reference: the original part with less infill at the same mass. Ratio: compliance increase divided by mass decrease (smaller is better).

| Item                           | Simple bracket, solid | Simple bracket, walls + infill | Bracket, solid | Bracket, walls + infill |
| ------------------------------ | --------------------- | ------------------------------ | -------------- | ----------------------- |
| Optimization time              | 10 s                  | 30 s                           | 24 s           | 310 s                   |
| Fitted against band compliance | -0.1 %                | +2.3 %                         | +1.7 %         | +7.4 %                  |
| Ratio, optimized               | 0.25                  | 0.32                           | 1.54           | 9.4                     |
| Ratio, reference               | 3.2                   | 1.8                            | 3.2            | 0.84                    |

With walls and infill in the optimization, the sensitivity (strain energy per unit of mass) ignores that each new surface gets walls. Infill ranks low everywhere, the update removes infill, the new surfaces get walls, the mass does not go down, and the update must then cut through the walls of the load paths. The solid optimization has none of these problems, it is fast, and its model agrees with a mesh of its result. The walls and the infill come after it, from the mesher.

## 2. Design field

| Item              | Decision                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Field             | `ψ` at the corner nodes of the design mesh, from -1 to 1. Material is where `ψ > 0`. At the start, `ψ = 1` at all nodes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| Linear cells      | Each cell of the design mesh is split into linear tets (tet: 1, prism: 3, pyramid: 2). The diagonal of each quad face starts at its node with the smallest index                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Physical field    | The field that the solid volume and the surface use, with `r = 0.5 R`. 0. The signed distance to `ψ = 0`, smoothed: the mean over the corner nodes nearer than `R`, with the weight `1 - distance / R`. 1. Opening and closing of `ψ > 0` with the radius `r`: each step is a signed distance (to the linear cut of the field, up to `3r`) plus or minus `r`. Members thinner than `2r` and gaps narrower than `2r` go away. 2. Minus `max(0, r - boundary depth)`, so that a new surface meets the original boundary at about 135° (material side) and not at a thin wedge. 3. Frozen nodes keep at least `r` |
| Solid volume      | If the 4 corners of a linear tet have the same sign of the physical field, all its volume is solid or void. Else the tet has 8 sample points of equal volume (the centroids of the 4 corner tets and of the 4 tets of the inner octahedron of its midpoint split), and the solid volume is the volume of the samples with a positive field                                                                                                                                                                                                                                                                     |
| Surface           | Marching tetrahedra on the linear tets at physical field = 0, plus the boundary faces of the design mesh where the field is positive. The cut point on an edge stays in the middle 60 % of the edge                                                                                                                                                                                                                                                                                                                                                                                                            |
| Face ids          | A triangle on the original boundary keeps the face id of its boundary face. All triangles of the new surfaces get one new face id, the original face count. A face that the optimization removes stays as an empty face, so the face ids do not change. The edge and vertex ids come again from the feature detection                                                                                                                                                                                                                                                                                          |
| Frozen nodes      | `ψ = 1` stays at all nodes nearer than `R` to a seed. Seeds: the nodes with a load, a support (fixed, rests on, lift, displacement), a contact or a support point, and the nodes of the faces, edges and vertices that the user freezes. If all nodes are frozen, `optimizeStart` gives an error                                                                                                                                                                                                                                                                                                               |
| Filter radius `R` | `max(2 × wall thickness + line width, 1.5 × mesh size)`. It sets the smallest member (a member can hold two walls) and the smallest hole                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| Symmetry plane    | Optional. The seeds also get their mirror points. The filtered sensitivity at a node becomes the mean of its value and of the linear value at its mirror point. If the mirror point is not in the design mesh, the node keeps its value                                                                                                                                                                                                                                                                                                                                                                        |

## 3. Update rule

One iteration:

1. Solve `K(ψ) u = f` on the design mesh. The stiffness of a cell is the solid stiffness times `(V_solid + 10⁻⁶ V_void) / V`. `f` and the support state come from the last solve. The solve starts from `u` of the iteration before and stops at a relative residual of 10⁻³. Ceiling: the weight of the part in `f` does not change with `ψ`.
2. Sensitivity of each cell: `α_e = ½ u_eᵀ K_e u_e / V_e` with the solid stiffness (strain energy for each unit of volume). For a void cell, `α_e` is `10⁻⁶` times this value, so a hole stays open unless the strain near it is very large.
3. Filter: the value at a design node is the mean of `α_e` of the cells with a centre nearer than `R`, with the weight `V_e (1 - distance / R)`. With a symmetry plane, the mean with the mirror value (section 2). Then the mean with the filtered value of the iteration before (history average).
4. Volume target of the iteration: `V_k = max(V_target, 0.97 V_{k-1})`.
5. Update: `ψ ← clamp(½ (ψ + α̃ / α_ref - λ), -1, 1)` at the nodes that are not frozen. `α_ref` is the solid-volume-weighted mean of `α̃`. Find `λ` by bisection and false position (at most 30 steps) so that the solid volume of the new `ψ` is `V_k`.
6. Stop when the volume is at most 0.5 % above the target and the mean compliance of the last 5 iterations is less than 0.5 % from the mean of the 5 iterations before, or at 60 iterations.
7. Lost load path: if the compliance of an iteration is more than 3 times the compliance of the iteration before, the field of the iteration before is the result.
8. Stall: if the volume is more than 0.5 % above the target and did not go down by 0.1 % in 5 iterations, the field with the smallest compliance of the last 6 iterations is the result.

After 7 or 8, the returned volume fraction is above the requested one.

The limits of `ψ` let holes start inside the part: a node with a low sensitivity goes below 0 in some iterations.

## 4. New geometry

- The extracted surface becomes the geometry of the part (`Geometry` with given face ids, as `set_geometry` does). The original stays for "Restore the original part".
- Before it becomes the geometry: remove the components with a volume below `R³` (a component with a frozen node stays), and smooth the vertices of the new surfaces (Taubin, 50 steps). A vertex with only new triangles moves with its neighbours if none of them is on an original face. A vertex where a new surface meets one original face moves along that border line (with its 2 neighbours on the line) and then goes back onto the original boundary at the nearest point. The vertices on 2 or more original faces and the vertices of the original faces do not move. A vertex goes back to its position before the smoothing if a triangle at it turns by 90° or more.
- The supports and the loads keep their face ids and their points. A face with a support or a load is frozen, thus it stays complete. A frozen face of the user also stays complete.
- The mesher gets the new geometry with the walls and the infill of the user. The curvature does not limit the element size on the new surface face (`Params::coarse_faces`), because the design mesh does not resolve a smaller detail. This stays until the geometry changes again.

## 5. Core API

The optimization keeps no state after `optimizeStart`.

| Function                                                                                                                | Function                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| ----------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `optimizeStart(volumeFraction, wallThickness, lineWidth?, frozenFaces, frozenEdges, frozenVertices, plane?, callback?)` | Needs a solved part. Runs the optimization on the CPU and replaces the geometry. The wall thickness and the line width (default: the wall thickness) are in part units and set `R`. `frozenFaces`, `frozenEdges`, `frozenVertices`: `Uint32Array` of geometry ids (can be empty). `plane`: `Float64Array` `[x, y, z, nx, ny, nz]` in part units, or `undefined`. `callback(iteration, volumeFraction, compliance)` after each solve; a truthy return value stops the run with an error and the part does not change. Returns the volume fraction that was reached |
| `stl()`                                                                                                                 | Binary STL of the current geometry                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `sameMassInfill(wallVolume, coreVolume, mass)`                                                                          | Free function. The infill fraction that gives the original part (its `wallVolume` and `coreVolume`) the mass `mass` (optimized `wallVolume + infill × coreVolume`). The value can be below the infill limit or below 0: then no infill change gives that mass                                                                                                                                                                                                                                                                                                     |

Order of calls for the app: solve, `optimizeStart`, `mesh` with the walls and the infill of the user, solve with the settings of the user. If `mesh` fails, the app shows the mesher error and keeps the optimized geometry: the user can change the walls or the mesh size, or restore the original part.

The supports, the loads and the contacts are always frozen. The app shows them as frozen and does not let the user remove them. The returned volume fraction is above the requested one if the run stopped at a lost load path, at a stall (section 3) or at 60 iterations. The app shows the reached value.

Errors of `optimizeStart`:

| Text                                                                                    | Cause                                |
| --------------------------------------------------------------------------------------- | ------------------------------------ |
| The volume to keep must be more than 0 and less than 1.                                 | Bad `volumeFraction`                 |
| The wall thickness must not be negative.                                                | Bad `wallThickness` or `lineWidth`   |
| The normal of the symmetry plane must not be zero.                                      | Zero or not finite plane             |
| The symmetry plane must have 6 values: a point and a normal.                            | Bad `plane` length                   |
| Solve before optimizing the shape.                                                      | No solve                             |
| All the part is near a support, a load or a frozen feature. Make the mesh size smaller. | All nodes frozen                     |
| The loads give no strain energy to optimize.                                            | No load                              |
| The optimization was stopped.                                                           | The callback returned a truthy value |
| The optimization removed the whole part.                                                | Empty surface                        |
| A feature check error of the new geometry                                               | The surface is not valid             |

`restoreOriginal` goes back to the original part.

## 6. Results

Simple bracket (mesh 8 mm) and bracket example (mesh 6 mm), walls 1.2 mm, 20 % infill, -x fixed, 100 kPa on +y, no symmetry plane. "Solid mesh": the volume and the compliance of a solid mesh of the result, against the optimization. "Walls": the mesh of the result with the walls and the infill, mass and compliance relative to the original part with the same walls and infill. "Reference": the original part with the infill that gives the same mass (`sameMassInfill`, at least the infill limit).

| Case                      | Iterations, time  | Reached | Solid mesh: volume, compliance | Walls: mass, compliance | Reference: infill, mass, compliance |
| ------------------------- | ----------------- | ------- | ------------------------------ | ----------------------- | ----------------------------------- |
| Simple bracket 0.5        | 33, 39 s          | 0.500   | 0.500, -1.4 %                  | 0.596, 3434 → 4594      | 7.9 %, 0.596, 6458                  |
| Simple bracket 0.7        | 21, 21 s          | 0.699   | 0.702, -0.4 %                  | 0.732, 3434 → 3627      | 15.3 %, 0.732, 4970                 |
| Simple bracket 0.85       | 11, 11 s          | 0.850   | 0.850, 0.0 %                   | 0.859, 3434 → 3439      | 22.3 %, 0.859, 4107                 |
| Bracket 0.5               | 24 (stall), 172 s | 0.593   | 0.595, +3.5 %                  | 0.684, 965 → 4983       | 2 % (limit), 0.736, 1179            |
| Bracket 0.7               | 29, 196 s         | 0.700   | 0.701, +0.7 %                  | 0.763, 965 → 1367       | 6.5 %, 0.763, 1150                  |
| Bracket 0.85              | 14, 85 s          | 0.850   | mesher error (gap 0.137 mm)    | mesher error            | -                                   |
| Bracket 0.7, walls 0.8 mm | 24, 180 s         | 0.700   | mesher error (gap 0.002 mm)    | mesher error            | -                                   |

The times of the simple bracket 0.7 and the bracket 0.7 are from runs without other load. The other times are from 2 runs at the same time.

Symmetry plane through the centre of the bounding box, normal to the thickness: simple bracket at 0.7, largest distance between the surface and its mirror image 0.44 × mesh size (walls mass 0.732, compliance 3621). Bracket: the stall stop after 6 iterations at volume 1.000 (section 7).

## 7. Known limits

| Limit                              | Data                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Surface roughness                  | The new surfaces have steps of the size of the design elements. Simple bracket at 0.7, angle between adjacent new triangles: mean 9.1°, median 4.9°, 90th percentile 20.2°, 6.2 % above 30°. Bracket: mean 17.6°, 90th percentile 47.0°. A design mesh of half the size (simple bracket at 4 mm) is not clearly smoother (mean 7.5°) and takes 282 s                                                                                                                                                      |
| Gap at the end of a frozen zone    | On the bracket at 0.85 and at 0.7 with walls of 0.8 mm, the surface makes a gap narrower than the smallest element (0.137 mm and 0.002 mm) at the bridge above the bolt hole, where the frozen zone of the loaded +y face ends. The mesher rejects it. The app shows the mesher error and keeps the geometry                                                                                                                                                                                              |
| Large frozen zones                 | A loaded or supported face freezes all material nearer than `R` (9 mm on the bracket). On the bracket, the loaded +y face freezes about 45 % of the volume, so 0.5 is not reachable: the volume stops at 0.593, the compliance goes from 440 to 2907 as the volume goes down, and the stall stop returns that field. The walls result (compliance 4983) is worse than the reference (1179). With a symmetry plane normal to y, the mirror of this zone freezes almost all the part and nothing is removed |
| Symmetry cost                      | With a load that is not symmetric, the symmetric shape has a higher compliance (cantilever at 0.8 with a y force: about +10 % to +30 %). With a symmetric load, the plane changes the compliance by 0.2 %                                                                                                                                                                                                                                                                                                 |
| Lost load path and stall           | The result has a volume above the target. The caller compares the returned fraction with the requested one                                                                                                                                                                                                                                                                                                                                                                                                |
| Bracket result against less infill | At 0.7, the optimized bracket with walls is less stiff than the original with 6.5 % infill at the same mass (1367 against 1150). The simple bracket is better (3627 against 4970)                                                                                                                                                                                                                                                                                                                         |
| Time                               | Simple bracket 0.7: 21 s, bracket 0.7: 196 s, on 4 threads                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Inner corner                       | A re-entrant corner of the original part (the inner corner of the simple bracket) stays as a notch, because the design space cannot add material                                                                                                                                                                                                                                                                                                                                                          |
| Model                              | Linear solve only. The weight of the part in `f` does not change with `ψ`. No overhang rule for printing                                                                                                                                                                                                                                                                                                                                                                                                  |

## 8. User interface

Subsection "Optimize" in the Results step, after "Refine".

| Control                            | Function                                                                                                           |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| Slider "Volume to keep"            | 30 % to 95 %, default 70 %, of the volume of the solved part                                                       |
| Frozen features                    | Faces, edges and vertices that keep their material. The supports, the loads and the contacts are always in the set |
| Symmetry                           | None, or the plane through the centre of the bounding box normal to x, y or z                                      |
| Button "Optimize shape"            | Runs `optimizeStart`, the mesh and the simulation. Disabled as "Refine simulation" is                              |
| Progress                           | Iteration and current volume in the progress display of the solve. "Cancel" restores the part before the run       |
| Text after a run                   | "Mass: X g, was Y g", and "the same mass with X % infill" from `sameMassInfill`                                    |
| Button "Restore the original part" | `restoreOriginal`, then mesh. Shown after a run                                                                    |
| Button "Download STL"              | Saves `stl()` in the unit of the part. Shown after a run                                                           |

The summary of the subsection is "not optimized" or the volume fraction. A study file keeps the optimized geometry as an edited part.

## 9. Tests

- Core: a cantilever block at 50 % volume. The volume is within 2 % of the target. The compliance is less than that of the same block with a uniform density change to the same volume. The loaded and the fixed faces are complete. The surface is closed and the mesher accepts it with walls.
- Core: a deep cantilever at 50 % volume gets a hole, and a frozen face stays complete.
- Core: a cantilever with a load that is not symmetric gives a symmetric shape with a symmetry plane and a shape that is not symmetric without it. A zero plane normal gives an error.
- Core: a cantilever at a volume that is too low stops at a lost load path with a connected result.
- Core: `sameMassInfill` gives the mass.
- Core: the split of prisms and pyramids gives matching triangles on shared faces.
- Core, ignored by default: the simple bracket study and the bracket example at 70 % (they write the STL), 5 more cases of volume fraction and wall thickness, and the symmetry measurement on both parts. Each case optimizes, meshes with walls and solves.
- App: a store test of the run order (start, mesh, solve) and of cancel. One e2e test on the bracket example.

## 10. Waves

| Wave | Content                                                                  | Files                |
| ---- | ------------------------------------------------------------------------ | -------------------- |
| O1   | Core: sections 2 to 5 and the core tests                                 | `crates/core`        |
| O2   | App: worker messages, store, subsection, STL download, study file, tests | `src`, `e2e`, `docs` |
| O3   | Review on the example parts, tuning of the constants, documentation      | All                  |
