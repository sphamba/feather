# Simplify geometry

Status: Done

Small features (short edges, thin faces, small chamfers and fillets, small holes) make the mesher put many small elements near them. The "Simplify geometry" option removes the features that are smaller than a size that the user sets. The supports, the loads and the mesh then use the simplified geometry.

## 1. Size

| Item            | Value                                                         |
| --------------- | ------------------------------------------------------------- |
| Slider position | `t` from 0 to 1, step 0.01                                    |
| Relative size   | `size = t²` (more precision for small sizes)                  |
| Default         | Off, `t = 0.1` (`size = 0.01`)                                |
| Absolute size   | `s = size · d`, `d` = diagonal of the STL bounding box        |
| Source          | The original STL `Geometry`. Each change starts again from it |
| `size = 0`, off | The original `Geometry`, with no change                       |

## 2. Operations

The STL mesh and the feature graph (`Geometry::edges`, `Geometry::vertices`) change. Operations 0, 1 and 2 move STL vertices. Operation 3 only changes the face ids. Do operations 0 to 2 in rounds (at most 5). Each round finds the operations on the current `Geometry`, applies the ones that do not touch the same triangles, and makes the `Geometry` again with `Geometry::from_mesh`. A round does operation 0 first. If it applies a strip, the round stops there. Else it does operations 1 and 2, and if the result has more edges or vertices, the simplification keeps the `Geometry` from before that round. If a round changes the volume of the part by 1 % or more, the simplification keeps the `Geometry` from before that round. Stop when a round applies no operation.

| #   | Feature     | Condition                                                                                                                                                                                                                                                                                                                                                               | Change                                                                                                                                                                                                                                                                      |
| --- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0   | Thin strips | A thin label, or a chain of adjacent thin labels (see below), between conserved labels. A label is thin if its width is less than `s`. The width is the largest distance from a point on its boundary with one neighbour to its boundary with an other neighbour. The points are the boundary vertices (segments at that vertex do not count) and the segment midpoints | Move each strip vertex to the position rule point of the conserved labels near it. Remove the flat strip triangles and weld their vertices. The strip becomes a sharp edge, a closed strip becomes one closed edge, and the end of a strip at a third face becomes a vertex |
| 1   | Close edges | A point `C` of an edge polyline is at a distance `δ < s` from a segment `PQ` of a different edge. The two edges touch the same face. `δ < g / 3`, `g` = shortest path from `C` to the closest point `C'` along the feature edges (`∞` if longer than `3 s`)                                                                                                             | If `C'` is nearer than `s / 4` to `P` or `Q`, use that point as `C'`. Else split the STL edge `PQ` at `C'`. Collapse `C` into `C'`. Example: `A-B` and `A-C` become `A-C'-B`                                                                                                |
| 2   | Short edges | An open edge with a polyline length `< s`                                                                                                                                                                                                                                                                                                                               | Collapse its points, one after the other, into its end vertex with more edges (the lower index if equal). The edge becomes a vertex                                                                                                                                         |
| 3a  | Small loops | A closed edge (first point = last point) with a bounding box diagonal `< s`                                                                                                                                                                                                                                                                                             | Merge its two faces                                                                                                                                                                                                                                                         |
| 3b  | Small faces | A face with a bounding box diagonal `< s`                                                                                                                                                                                                                                                                                                                               | Merge it into the adjacent face with the longest common edge                                                                                                                                                                                                                |

Labels for operation 0: each face is a label. A tangent fillet or a tangent chamfer strip is a face between its two planes (`docs/design/0006-seams.md`), so it is a strip. Adjacent thin labels make one chain if the angle between their triangles at the common edge is less than 30° (a tangent edge). Thin labels at a sharp edge are different strips. A rounded corner where three rounded edges meet is one face with six neighbours. It is thin, and it becomes three sharp edges and one vertex.

Position rule (operations 0, 1 and 2): the new position of a vertex is the point with the smallest sum of squared distances to the local planes of the conserved faces near it. A local plane goes through the nearest vertex of the face and has the angle-weighted normal of the face triangles at that vertex. The faces that close (the strip, or the common face of operation 1) do not count. Solve the 3x3 system with the eigenvalues of the plane normals. In a direction with an eigenvalue less than `1 - cos 20°` (one plane, or planes at less than 20°), keep the current coordinate. Thus a vertex on one conserved face moves in its plane, a vertex between two faces goes to their intersection line, and a vertex between three faces goes to their intersection point. For operation 0, the conserved faces are the faces that are wider than the strip (`w`, the largest width of its labels). A walk along the strip edges finds the conserved faces with a triangle nearer than `r = min(1.1 w, s)`. The walk follows a strip edge if the edge is nearer than `r` (long thin strip triangles do not stop it). Thus the planes of a strip do not change with `s`. The local plane of each face is at its nearest vertex that the walk reaches. Sort the planes by distance. Remove a plane at less than 20° to a nearer plane. Remove a plane of a face that touches the face of a nearer plane at a tangent edge (less than 30°). Thus a curved wall and a tangent flat wall give one plane. If the planes do not meet at one point (a residual more than `0.001 s`), remove the farthest plane and solve again. For operations 1 and 2, if the solution fails, use the target point of the operation.

Weld: collapse the shortest strip triangle edge if it is shorter than `s / 4`. Else split the longest edge at the opposite vertex and collapse. If a collapse is not possible (link condition, 120° pinch, 60° turn) and each remaining strip triangle has two vertices at the same position, the strip is applied. The rebuild of the round welds the vertices at the same position and removes the flat triangles.

Do the strips in the order of their width, the thinnest first. Limits of operation 0: skip the strip if a vertex has fewer than two independent planes, if a vertex moves more than `s`, if a conserved triangle turns more than 60°, if the weld leaves a strip triangle with an area or if the volume of the part then changes by 1 % or more. Then the strip has no change, and operations 1 and 2 do not change the triangles near it in that round. Two strips in one round must not move the same vertex, or a vertex nearer than `s` to a vertex of the other strip. A strip that waits is done in the next round.

Nearly tangent faces: if the two faces on the sides of a fillet are at less than 20°, there is no clear sharp edge. The fillet has one independent plane, so it has no change. On a curved conserved face (a chamfer on a hole of radius `R`), the local plane gives an error of approximately `w² / (2 R)`, `w` = strip width.

For each collapse, compare each remaining face at vertex `a` with each remaining face at vertex `b`. Average the STL triangle normals near each vertex for each face. Skip the collapse if one pair differs by 120° or more. Ignore the triangles of the collapsed STL edge and of the common face that closes. This prevents the closure of a thin wall.

Rules for each collapse (operations 1 and 2):

- The link condition: the common neighbors of the two vertices are only the third vertices of the triangles on their common STL edge. Else skip the collapse.
- Remove the triangles that become flat (zero area). Weld the vertices at the same position.
- Skip the collapse if the normal of a remaining moved triangle turns more than 60°. A move in the plane of a triangle does not turn it. A triangle of the face that closes can turn more, but it must not turn over (90° or more).
- Operation 1 needs a common face. Thus it closes a thin face. It does not close a thin wall (the two sides of a wall touch different faces).

Do operation 3 in one round. Merge all small loops with union-find in one step. For operation 3b, use the face sizes at the start of the round. A small face merges into the neighbor with the longest common edge. A large neighbor comes first. A large face can take more than one small face. Operation 3b does not touch a face merged by operation 3a.

After operation 3, make the edges and the vertices again from the merged face ids. An edge between two merged faces disappears. A vertex between two edges that now have the same faces and a small turn disappears (the rule of `Geometry::from_mesh`).

Ceiling: operations 1 and 2 do not check for self-intersections. Upgrade: a BVH test of the moved triangles against the other triangles.

## 3. Checks

- The result is closed and manifold (`features::check`).
- The volume changes by less than 1 %. Else return the original `Geometry` and an error message.

## 4. Implementation

- [x] Divide `Geometry::from_mesh` into the face segmentation and `Geometry::from_faces(mesh, triangle_face)`, which makes the edges and the vertices. `from_mesh` calls `from_faces`.
- [x] `crates/core/src/geometry/simplify.rs`: `simplify(geometry: &Geometry, size: f64) -> Result<Geometry, String>`, with the operations of section 2 and the checks of section 3. Reuse the helpers in `crates/core/src/geometry.rs` and the collapse checks of `crates/core/src/mesh/surface.rs` if they apply.
- [x] `Part` keeps the original `Geometry`. `Part::simplify(size)` makes `geometry` from the original, clears `bvh` and `fe`, and returns the same render data as `load_stl`.
- [x] Worker request `{ type: 'simplify', size }`. It returns the mesh as the `load` request does.
- [x] Store: `simplify` (boolean) and `simplifyT` (slider position). A change applies `size = simplify ? simplifyT² : 0`. It clears the volume mesh, the supports, the loads and the selection (the face, edge and vertex ids change). It keeps the result, the convergence study and the buckling result. The result keeps its old mesh for display. An import resets both values.
- [x] `PartStep.vue`, after "Size": a field "Simplify geometry" with a checkbox. If on: a range input (0 to 1, step 0.01) that applies on `change`, the label "Remove features smaller than X mm" and the help "Removes short edges, thin faces, small chamfers and fillets, and small holes. The supports and the loads are cleared." The controls stay on while it runs. A new change stops the running simplification (the worker restarts) and starts a new one. Show the error message if the checks fail.

## 5. Tests

- [x] Cube with a thin chamfer face on one edge (width `0.001 d`), `size = 0.01`: the chamfer face is gone, 6 faces, 12 edges, 8 vertices.
- [x] Plate with a hole of diameter `0.005 d`, `size = 0.01`: no loop edges, the STL triangles have no change.
- [x] Cube with one corner cut by a small triangle face: the cut becomes one vertex.
- [x] Plate with a thickness of `0.005 d`, `size = 0.01`: the volume changes by less than 1 % (the wall does not close).
- [x] `size = 0`: the same faces, edges and vertices as the original.
- [x] Bracket (`assets/bracket.stl`), `size = 0.01`, in release: closed and manifold, the volume within 1 %, the mesher gives a mesh. Write the feature edge and tet counts with and without simplification in this section.
- [x] Store test: a change of `simplifyT` clears the supports and the loads.
- [x] Store test: a change while a simplification runs stops it and starts a new one.
- [x] Cube with a 45° chamfer of width `0.001 d` on one edge: 6 faces, 12 edges, 8 vertices. The new edge is on the sharp cube edge within `1e-6 d`. The volume is the full cube volume within `1e-6`.
- [x] Cube with a tangent fillet of radius `0.002 d` (4 segments) on one edge: the same result.
- [x] L shape with a concave tangent fillet in its inner corner: a sharp inner corner.
- [x] Cube corner with three chamfered edges: one vertex at the sharp corner.
- [x] Cylinder boss with a chamfer on its top edge: one loop on the top plane and on the cylinder within the chord tolerance.
- [x] Plate with a large hole and a small chamfer on the hole top edge: one loop at the hole edge, on the top plane and on the cylinder within the chord tolerance.
- [x] Step of 10° (less than 20°) narrower than `s`: no change.
- [x] Cube with one rounded edge (radius `0.005 d`, 3 and 12 segments): 6 faces, 12 edges, 8 vertices, a sharp cube edge.
- [x] Cube with one rounded edge of radius `0.05 d` (wider than `s`): the fillet stays.
- [x] Cube with a tangent chamfer strip and a fillet on one edge (a chain): one sharp edge.
- [x] Cube corner with three rounded edges and a spherical corner: one vertex at the sharp corner.
- [x] Cylinder (4 000 segments) with a thin chamfer at the top, `size = 0.01`, in release: the time is less than 2 s. Each collapse uses only the triangles near its vertices, so the time does not increase with the triangle count of the part.

The simplified bracket results are closed and manifold. Their volume changes are less than 1 %.

| Size | Feature edges | Vertices | Tets     | Minimum angle | Minimum area  |
| ---- | ------------- | -------- | -------- | ------------- | ------------- |
| Off  | 41            | 20       | 10 036   | 0.065 822°    | 0.958 450 mm² |
| 0.01 | 41            | 20       | 10 036   | 0.065 822°    | 0.958 450 mm² |
| 0.03 | 41            | 20       | 10 036   | 0.065 822°    | 0.958 450 mm² |
| 0.1  | 30            | 20       | 0, error | 0.065 822°    | 0.958 450 mm² |

At size 0.1, the mesh has no elements and meshing returns an error, so use a smaller simplification size. The minimum angle is already present before simplification.

## 6. Waves

| Wave | Content                                                     | Files                                                                                                                       | Needs |
| ---- | ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ----- |
| S1   | `from_faces`, `simplify`, Rust tests                        | `crates/core/src/geometry.rs`, `crates/core/src/geometry/simplify.rs`                                                       | None  |
| S2   | `Part::simplify`, worker, store, `PartStep.vue`, store test | `crates/core/src/api.rs`, `src/core.worker.ts`, `src/core.ts`, `src/stores/project.ts`, `src/components/steps/PartStep.vue` | S1    |

S1 touches no file of waves 7a to 7e. It can run at the same time as them. S2 touches `api.rs`. Do not run it at the same time as a wave that changes `api.rs`.
