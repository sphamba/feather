# Optimize shape

Status: Done

In the Results step, below Refine, an "Optimize" subsection removes material that carries little load. It can make holes. The result is a new part that the user can mesh with the walls and the infill, solve, examine and download as an STL file.

## 1. Method

1. The core optimizes the shape as a **solid** part on a solid mesh (the design mesh): all material has the wall stiffness and the density 1. There are no walls and no infill in the optimization. The loads, the supports and the contacts come from the last solve. The last solve can have walls and infill. The design mesh is the mesh of the last solve if it has no prisms and no pyramids. Else the core makes a solid tetrahedral mesh of the part with the same mesh size, because the thin cells of the wall layers make the solves slow (bracket example: 52 353 nodes with walls, 6 s to 11 s for each solve, against about 1 s on the solid mesh).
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

| Item              | Decision                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ----------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Field             | `ψ` at the corner nodes of the design mesh (quadratic tets), from -1 to 1. Material is where `ψ > 0`. At the start, `ψ = 1` at all nodes. In each tet, the fields are linear between its 4 corner nodes                                                                                                                                                                                                                                                                                                                                                                                                         |
| Physical field    | The field that the solid volume and the surface use, with `r = 0.5 R`. 0. The signed distance to `ψ = 0`, smoothed: the mean over the corner nodes nearer than `R`, with the weight `1 - distance / R`. 1. Opening and closing of `ψ > 0` with the radius `r`: each step is a signed distance (to the linear cut of the field, up to `3r`) plus or minus `r`. Members thinner than `2r` and gaps narrower than `2r` go away. 2. Minus `max(0, r - boundary depth)`, so that a new surface meets the original boundary at about 135° (material side) and not at a thin wedge. 3. At least the skin field `s - d` |
| Solid volume      | If the 4 corners of a tet have the same sign of the physical field, all its volume is solid or void. Else the tet has 8 sample points of equal volume (the centroids of the 4 corner tets and of the 4 tets of the inner octahedron of its midpoint split), and the solid volume is the volume of the samples with a positive field                                                                                                                                                                                                                                                                             |
| Surface           | Marching tetrahedra on the tets at physical field = 0, plus the boundary faces of the design mesh where the field is positive. The cut point on an edge stays in the middle 60 % of the edge                                                                                                                                                                                                                                                                                                                                                                                                                    |
| Face ids          | A triangle on the original boundary keeps the face id of its boundary face. All triangles of the new surfaces get one new face id, the original face count. A face that the optimization removes stays as an empty face, so the face ids do not change. The edge and vertex ids come again from the feature detection                                                                                                                                                                                                                                                                                           |
| Skin              | Seeds: the nodes with a load, a support (fixed, rests on, lift, displacement), a contact or a support point, and the nodes of the faces, edges and vertices that the user freezes. The physical field is at least `s - d` at each node, with `d` the distance to the nearest seed and the skin thickness `s = wall thickness + 0.5 × mesh size` (section 6). `ψ = 1` stays at the nodes with `d < s` (the frozen nodes). If all nodes are frozen, `optimizeStart` gives an error                                                                                                                                |
| Filter radius `R` | `max(2 × wall thickness + line width, 1.5 × mesh size)`. It sets the smallest member (a member can hold two walls) and the smallest hole. With `1.0 × mesh size`, the compliance is at most 1.5 % lower, but the bracket at 0.5 has a gap of 0.2 mm that the mesher rejects, the solid mesh of the simple bracket at 0.7 fails, and the walls meshes have more nodes                                                                                                                                                                                                                                            |
| Symmetry plane    | Optional. The filtered sensitivity at a node becomes the mean of its value and of the linear value at its mirror point. If the mirror point is not in the design mesh, the node keeps its value. The seeds do not get their mirror points: the mirror image of a loaded face is not a loaded face, and a mirrored skin only adds material. Thus the result is symmetric, but the skin is only at the real seeds                                                                                                                                                                                                 |

## 3. Update rule

One iteration:

1. Solve `K(ψ) u = f` on the design mesh. The stiffness of a tet is the solid stiffness times `(V_solid + 10⁻⁶ V_void) / V`. `f` and the support state come from the last solve. The solve starts from `u` of the iteration before and stops at a relative residual of 10⁻³. Ceiling: the weight of the part in `f` does not change with `ψ`.
2. Sensitivity of each tet: `α_e = ½ u_eᵀ K_e u_e / V_e` with the solid stiffness (strain energy for each unit of volume). For a void tet, `α_e` is `10⁻⁶` times this value, so a hole stays open unless the strain near it is very large.
3. Filter: the value at a design node is the mean of `α_e` of the tets with a centre nearer than `R`, with the weight `V_e (1 - distance / R)`. With a symmetry plane, the mean with the mirror value (section 2). Then the mean with the filtered value of the iteration before (history average).
4. Volume target of the iteration: `V_k = max(V_target, 0.97 V_{k-1})`.
5. Update: `ψ ← clamp(½ (ψ + α̃ / α_ref - λ), -1, 1)` at the nodes that are not frozen. `α_ref` is the solid-volume-weighted mean of `α̃`. Find `λ` by bisection and false position (at most 30 steps) so that the solid volume of the new `ψ` is `V_k`.
6. Stop when the volume is at most 0.5 % above the target and the smallest compliance of the last 5 iterations is less than 0.5 % from the smallest compliance of the 5 iterations before, or at 60 iterations. The result is the last design of the last 6 iterations that is at the target volume and has a compliance at most 0.5 % above the smallest compliance of these designs. Near the end, a member can break and come back in a cycle of some iterations (bracket: +16 % compliance for 3 of 11 iterations). This rule does not wait for the cycle to stop and does not return a design with a broken member.
7. Lost load path: if the compliance of an iteration is more than 3 times the compliance of the iteration before, the field of the iteration before is the result.
8. Stall: if the volume is more than 0.5 % above the target and did not go down by 0.1 % in 5 iterations, the field with the smallest compliance of the last 6 iterations is the result.

After 7 or 8, the returned volume fraction is above the requested one.

The limits of `ψ` let holes start inside the part: a node with a low sensitivity goes below 0 in some iterations.

## 4. New geometry

- The extracted surface becomes the geometry of the part (`Geometry` with given face ids, as `set_geometry` does). The original stays for "Restore the original part".
- Before it becomes the geometry: remove the components with a volume below `R³` (a component with a frozen node stays), and smooth the vertices of the new surfaces (Taubin, 50 steps). A vertex with only new triangles moves with its neighbours if none of them is on an original face. A vertex where a new surface meets one original face moves along that border line (with its 2 neighbours on the line) and then goes back onto the original boundary at the nearest point. The vertices on 2 or more original faces and the vertices of the original faces do not move. A vertex goes back to its position before the smoothing if a triangle at it turns by 90° or more.
- The faces keep their ids, thus the supports and the loads on faces stay correct. A face with a support or a load is frozen, thus it stays complete. A frozen face of the user also stays complete. The edge and vertex ids and the picked points are new, thus the app does not optimize a part with a support, a load or a contact on an edge, a vertex or a point.
- The mesher gets the new geometry with the walls and the infill of the user. The curvature does not limit the element size on the new surface face (`Params::coarse_faces`), because the design mesh does not resolve a smaller detail. This stays until the geometry changes again.

## 5. Core API

The optimization keeps no state after `optimizeStart`.

| Function                                                                                                                | Function                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| ----------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `optimizeStart(volumeFraction, wallThickness, lineWidth?, frozenFaces, frozenEdges, frozenVertices, plane?, callback?)` | Needs a solved part. Runs the optimization on the CPU and replaces the geometry. The wall thickness and the line width (default: the wall thickness) are in part units and set `R`. `frozenFaces`, `frozenEdges`, `frozenVertices`: `Uint32Array` of geometry ids (can be empty). `plane`: `Float64Array` `[x, y, z, nx, ny, nz]` in part units, or `undefined`. `callback(iteration, volumeFraction, compliance)` after each solve; a truthy return value stops the run with an error and the part does not change. Returns the volume fraction that was reached |
| `stl()`                                                                                                                 | Binary STL of the current geometry                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

Order of calls for the app: solve, `optimizeStart`, `mesh` with the walls and the infill of the user, solve with the settings of the user. If `mesh` fails, the app shows the mesher error and keeps the optimized geometry: the user can change the walls or the mesh size, or restore the original part.

The supports, the loads and the contacts are always frozen. The app shows them as frozen and does not let the user remove them. The app disables the optimization when a support, a load or a contact is on an edge, a vertex or a point (section 4). The returned volume fraction is above the requested one if the run stopped at a lost load path, at a stall (section 3) or at 60 iterations. The app shows the reached value.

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

Simple bracket (mesh 8 mm, walls 2.4 mm, 30 % infill) and bracket example (mesh 6 mm, walls 1.2 mm, 20 % infill), line width 0.4 mm, -x fixed, pressure on +z (simple bracket) and on +y (bracket), no symmetry plane. The design mesh is the solid mesh (section 1).

- Frozen: the solid volume fraction with `ψ = -1` at all free nodes, the smallest volume that the optimization can reach.
- Genus: the number of through holes of the result. The original simple bracket has 0, the bracket 5 (4 bolt holes and the frame opening).
- Solid mesh: the volume and the compliance of a solid mesh of the result, against the optimization.
- Walls: the mesh of the result with the walls and the infill, mass and compliance relative to the original part with the same walls and infill.
- Reference: the original part with the infill that gives the same mass (at least the infill limit).
- Nodes: the walls mesh of the original part and of the result.

| Case                      | Iterations, time | Reached | Frozen | Genus | Solid mesh: volume, compliance | Walls: mass, compliance | Reference: infill, compliance | Nodes                   |
| ------------------------- | ---------------- | ------- | ------ | ----- | ------------------------------ | ----------------------- | ----------------------------- | ----------------------- |
| Simple bracket 0.5        | 33, 15 s         | 0.500   | 0.144  | 1     | 0.498, -0.4 %                  | 0.596, 3434 → 4183      | 7.9 %, 6451                   | 23 543 → 74 428 (3.16×) |
| Simple bracket 0.7        | 22, 9 s          | 0.701   | 0.144  | 0     | 0.700, -0.3 %                  | 0.731, 3434 → 3572      | 15.3 %, 4981                  | 23 543 → 31 710 (1.35×) |
| Simple bracket 0.85       | 13, 5 s          | 0.850   | 0.144  | 0     | 0.851, -0.1 %                  | 0.859, 3434 → 3437      | 22.3 %, 4106                  | 23 543 → 19 927 (0.85×) |
| Bracket 0.5               | 32, 29 s         | 0.500   | 0.301  | 3     | 0.503, +5.7 %                  | 0.636, 965 → 1684       | 2 % (limit), 1179             | 52 353 → 81 752 (1.56×) |
| Bracket 0.7               | 21, 18 s         | 0.700   | 0.301  | 3     | 0.706, +0.3 %                  | 0.781, 965 → 1058       | 7.6 %, 1132                   | 52 353 → 59 037 (1.13×) |
| Bracket 0.85              | 15, 11 s         | 0.849   | 0.301  | 4     | 0.853, 0.0 %                   | 0.890, 965 → 967        | 13.8 %, 1042                  | 52 353 → 57 742 (1.10×) |
| Bracket 0.7, walls 0.8 mm | 20, 18 s         | 0.700   | 0.271  | 3     | 0.705, -0.2 %                  | 0.769, 1229 → 1344      | 10.2 %, 1460                  | 47 138 → 54 337 (1.15×) |

All results mesh with the walls and solve. The times are from runs without other load, on 4 threads.

The bolt holes of the bracket are on the thin arms. Where the optimization removes the material around a bolt hole, the hole opens to the outside and the genus goes down.

### Skin thickness

Bracket at 0.7, the same settings. A skin with a thin infill core between its two walls makes the walls mesher use small elements.

| Skin `s`                            | Frozen | Iterations | Walls compliance | Nodes |
| ----------------------------------- | ------ | ---------- | ---------------- | ----- |
| wall + line (1.6 mm)                | 0.084  | 58         | 1023             | 1.67× |
| 2 × wall (2.4 mm)                   | 0.115  | 25         | 1028             | 1.93× |
| wall + 0.5 × mesh size (4.2 mm)     | 0.301  | 21         | 1058             | 1.13× |
| 2 × wall + 0.5 × mesh size (5.4 mm) | 0.401  | 20         | 1108             | 1.08× |
| wall + mesh size (7.2 mm)           | 0.503  | 20         | 1175             | 1.18× |

A thinner skin gives a lower compliance at 0.7, but the walls mesh has more nodes, and with wall + line the bracket at 0.5 loses its load path and stops at the volume 0.885. Thus the skin is wall + 0.5 × mesh size. On the 7 cases of the table above, 2 × wall + 0.3 × mesh size gives the same skin on the bracket with 1.2 mm walls. On the simple bracket, it gives fewer nodes (0.5: 45 310, 1.92×) but a higher compliance (0.5: 4230, 0.7: 3575). On the bracket with 0.8 mm walls, it gives more nodes (58 480).

### Block with the loads of the simple bracket

A solid block with the bounding box of the simple bracket (150 × 50 × 150 mm), mesh 8 mm, the same wall and line width for `R` and `s`. The fixed face and the loaded face of the simple bracket cover the full -x and +z sides of the box, thus the block has the same supports and the same pressure on its full -x and +z faces. Solid optimization, frozen 0.080.

| Volume fraction                   | Iterations, time | Reached | Compliance: block → optimized (solid mesh) | Genus |
| --------------------------------- | ---------------- | ------- | ------------------------------------------ | ----- |
| 0.5                               | 33, 23 s         | 0.501   | 294.7 → 476.8                              | 0     |
| 0.3                               | 50, 38 s         | 0.301   | 294.7 → 919.5                              | 1     |
| 0.556 (the simple bracket volume) | 30, 21 s         | 0.555   | 294.7 → 425.2                              | 0     |

The simple bracket as a solid part has the compliance 1275. Thus at the same mass, the optimized block is 3.0 times as stiff as the simple bracket. The result is a triangular gusset under the loaded face: a web on one side and deep pockets on the other side, not a strut.

### Symmetry plane

Plane through the centre of the bounding box, normal to the thickness. Simple bracket at 0.7: largest distance between the surface and its mirror image 0.28 × mesh size, walls mass 0.730, compliance 3577. Bracket at 0.7: walls mass 0.777, compliance 1067 against the reference 1137, 65 107 nodes (1.24×). The skin of the loaded +y face has no mirror image (section 2), thus the largest distance is 2.74 × mesh size.

## 7. Known limits

| Limit                       | Data                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Surface roughness           | The new surfaces have steps of the size of the design elements. Angle between adjacent new triangles, mean and 90th percentile: simple bracket at 0.7 9.2° and 19.3°, bracket at 0.7 16.1° and 41.4°. More smoothing steps (200) do not change it. A surface from `ψ` without the distance steps is rougher (bracket 17.5°) and has more small holes                                                                                                                                                                                                                      |
| Nodes of the walls mesh     | The simple bracket at 0.5 has 3.16× the nodes of the original walls mesh. Its solid mesh has 16 648 nodes (original 12 653), and its walls mesh has 45 532 tets in the infill core (original 10 634) and about the same prisms. The skin plates are `s = 6.4 mm` thick, thus the infill core between their two 2.4 mm walls is only 1.6 mm (0.2 × mesh size). The walls mesher makes small tets in a core this thin: without the size limit at thin infill, the mesh has 56 300 nodes. A thicker skin makes fewer nodes on this part, but a higher compliance (section 6) |
| Thin parts at a loaded face | A loaded or supported face keeps a skin of `s` (4.2 mm on the bracket). On the bracket, the pressure is on all the +y side, thus the skin is about 30 % of the volume. At 0.5, the optimization removes the material behind the skin, and the walls result (1684) is worse than the reference (1179)                                                                                                                                                                                                                                                                      |
| No holes at 0.7             | The simple bracket at 0.7 and 0.85 has no through hole. No rule holds the inner nodes: many free nodes deeper than `r` have a negative physical field at the end, but these regions connect to the outer surface. At 0.5, a hole comes. A block in the same design space makes a gusset with pockets and a web, not a strut                                                                                                                                                                                                                                               |
| Symmetry cost               | With a load that is not symmetric, the symmetric shape has a higher compliance (cantilever at 0.8 with a y force: about +10 % to +30 %). With a symmetric load, the plane changes the compliance by 0.2 %                                                                                                                                                                                                                                                                                                                                                                 |
| Lost load path and stall    | The result has a volume above the target. The caller compares the returned fraction with the requested one                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Inner corner                | A re-entrant corner of the original part (the inner corner of the simple bracket) stays as a notch, because the design space cannot add material                                                                                                                                                                                                                                                                                                                                                                                                                          |
| Model                       | Linear solve only. The weight of the part in `f` does not change with `ψ`. No overhang rule for printing                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |

## 8. User interface

Subsection "Optimize" in the Results step, after "Refine".

| Control                            | Function                                                                                                                                                                                                                           |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Slider "Volume to keep"            | 30 % to 95 %, default 70 %, of the volume of the solved part                                                                                                                                                                       |
| Frozen features                    | Faces, edges and vertices that keep their material. The supports, the loads and the contacts are always in the set. In the open subsection, the view shows the part without the result colours, with the frozen features in colour |
| Symmetry                           | None, or the plane through the centre of the bounding box normal to x, y or z. The material at the frozen features is not mirrored                                                                                                 |
| Button "Optimize shape"            | Runs `optimizeStart`, the mesh and the simulation. Disabled as "Refine simulation" is, and when a support, a load or a contact is on an edge, a vertex or a point                                                                  |
| Progress                           | Iteration and current volume in the progress display of the solve. "Cancel" restores the part before the run                                                                                                                       |
| Text after a run                   | The volume and the mass before and after the run, and the infill that gives the original part the same mass. The values before the run come from the study file after a reload (`part.optimized`)                                  |
| Button "Restore the original part" | `restoreOriginal`, then mesh. Shown after a run                                                                                                                                                                                    |
| Button "Download STL"              | Saves `stl()` in the unit of the part. Shown after a run                                                                                                                                                                           |

The summary of the subsection is "Not optimized" or the volume fraction. A study file keeps the optimized geometry as an edited part, and the solid volumes and the infill of the part before the run, the target and the reached volume fraction (`part.optimized`).

## 9. Tests

- Core: a cantilever block at 50 % volume. The volume is within 2 % of the target. The compliance is less than that of the same block with a uniform density change to the same volume. The loaded and the fixed faces are complete. The surface is closed and the mesher accepts it with walls.
- Core: a deep cantilever at 50 % volume gets a hole, and a frozen face stays complete.
- Core: a cantilever with a load that is not symmetric gives a symmetric shape with a symmetry plane and a shape that is not symmetric without it. A zero plane normal gives an error.
- Core: a cantilever at a volume that is too low stops at a lost load path with a connected result.
- Core, ignored by default: the simple bracket study and the bracket example at 70 % (they write the STL), 5 more cases of volume fraction and wall thickness, and the symmetry measurement on both parts. Each case optimizes, meshes with walls and solves.
- Core, ignored by default: a block with the bounding box, the supports and the loads of the simple bracket at 0.5, 0.3 and the volume fraction of the simple bracket. It writes the STL files and compares the compliance with the simple bracket as a solid part.
- App: a store test of the run order (start, mesh, solve), of cancel, and of the disabled button with a support on an edge. A study test that the values of the text open again. One e2e test on the simple bracket example.

## 10. Waves

| Wave | Content                                                                  | Files                |
| ---- | ------------------------------------------------------------------------ | -------------------- |
| O1   | Core: sections 2 to 5 and the core tests                                 | `crates/core`        |
| O2   | App: worker messages, store, subsection, STL download, study file, tests | `src`, `e2e`, `docs` |
| O3   | Review on the example parts, tuning of the constants, documentation      | All                  |
