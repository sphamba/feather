# Simplify geometry

Small features (short edges, thin faces, small holes) make the mesher put many small elements near them. The "Simplify geometry" option removes the features that are smaller than a size that the user sets. The supports, the loads and the mesh then use the simplified geometry.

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

The STL mesh and the feature graph (`Geometry::edges`, `Geometry::vertices`) change. Operations 1 and 2 move STL vertices. Operation 3 only changes the face ids. Do operations 1 and 2 in rounds (at most 5). Each round finds the operations on the current `Geometry`, applies the ones that do not touch the same triangles, and makes the `Geometry` again with `Geometry::from_mesh`. Stop when a round applies no operation.

| #   | Feature     | Condition                                                                                                                                                                                                                                                   | Change                                                                                                                                                                       |
| --- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Close edges | A point `C` of an edge polyline is at a distance `δ < s` from a segment `PQ` of a different edge. The two edges touch the same face. `δ < g / 3`, `g` = shortest path from `C` to the closest point `C'` along the feature edges (`∞` if longer than `3 s`) | If `C'` is nearer than `s / 4` to `P` or `Q`, use that point as `C'`. Else split the STL edge `PQ` at `C'`. Collapse `C` into `C'`. Example: `A-B` and `A-C` become `A-C'-B` |
| 2   | Short edges | An open edge with a polyline length `< s`                                                                                                                                                                                                                   | Collapse its points, one after the other, into its end vertex with more edges (the lower index if equal). The edge becomes a vertex                                          |
| 3a  | Small loops | A closed edge (first point = last point) with a bounding box diagonal `< s`                                                                                                                                                                                 | Merge its two faces                                                                                                                                                          |
| 3b  | Small faces | A face with a bounding box diagonal `< s`                                                                                                                                                                                                                   | Merge it into the adjacent face with the longest common edge                                                                                                                 |

For each collapse, compare each remaining face at vertex `a` with each remaining face at vertex `b`. Average the STL triangle normals near each vertex for each face. Skip the collapse if one pair differs by 120° or more. Ignore the triangles of the collapsed STL edge and of the common face that closes. This prevents the closure of a thin wall.

Rules for each collapse (operations 1 and 2):

- The link condition: the common neighbors of the two vertices are only the third vertices of the triangles on their common STL edge. Else skip the collapse.
- Remove the triangles that become flat (zero area). Weld the vertices at the same position.
- Skip the collapse if the normal of a remaining moved triangle turns more than 60°.
- Operation 1 needs a common face. Thus it closes a thin face. It does not close a thin wall (the two sides of a wall touch different faces).

Do operation 3 in one round. Merge all small loops with union-find in one step. For operation 3b, use the face sizes at the start of the round. Each face can merge only once. A small face merges only into a large neighbor. If all its neighbors are small, it does not merge. Operation 3b does not touch a face merged by operation 3a.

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
- [x] `PartStep.vue`, after "Size": a field "Simplify geometry" with a checkbox. If on: a range input (0 to 1, step 0.01) that applies on `change`, the label "Remove features smaller than X mm" and the help "Removes short edges, thin faces and small holes. The supports and the loads are cleared." The controls stay on while it runs. A new change stops the running simplification (the worker restarts) and starts a new one. Show the error message if the checks fail.

## 5. Tests

- [x] Cube with a thin chamfer face on one edge (width `0.001 d`), `size = 0.01`: the chamfer face is gone, 6 faces, 12 edges, 8 vertices.
- [x] Plate with a hole of diameter `0.005 d`, `size = 0.01`: no loop edges, the STL triangles have no change.
- [x] Cube with one corner cut by a small triangle face: the cut becomes one vertex.
- [x] Plate with a thickness of `0.005 d`, `size = 0.01`: the volume changes by less than 1 % (the wall does not close).
- [x] `size = 0`: the same faces, edges and vertices as the original.
- [x] Bracket (`assets/bracket.stl`), `size = 0.01`, in release: closed and manifold, the volume within 1 %, the mesher gives a mesh. Write the feature edge and tet counts with and without simplification in this section.
- [x] Store test: a change of `simplifyT` clears the supports and the loads.
- [x] Store test: a change while a simplification runs stops it and starts a new one.
- [x] Cylinder (4000 segments) with a thin chamfer at the top, `size = 0.01`, in release: the time is less than 2 s. Each collapse uses only the triangles near its vertices, so the time does not increase with the triangle count of the part.

The simplified bracket results are closed and manifold. Their volume changes are less than 1 %.

| Size | Feature edges | Vertices | Tets     | Minimum angle | Minimum area |
| ---- | ------------- | -------- | -------- | ------------- | ------------ |
| Off  | 41            | 20       | 10036    | 0.065822°     | 0.958450 mm² |
| 0.01 | 41            | 20       | 10036    | 0.065822°     | 0.958450 mm² |
| 0.03 | 41            | 20       | 10036    | 0.065822°     | 0.958450 mm² |
| 0.1  | 30            | 20       | 0, error | 0.065822°     | 0.958450 mm² |

At size 0.1, the mesh has no elements and meshing returns an error, so use a smaller simplification size. The minimum angle is already present before simplification.

## 6. Waves

| Wave | Content                                                     | Files                                                                                                                       | Needs |
| ---- | ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ----- |
| S1   | `from_faces`, `simplify`, Rust tests                        | `crates/core/src/geometry.rs`, `crates/core/src/geometry/simplify.rs`                                                       | None  |
| S2   | `Part::simplify`, worker, store, `PartStep.vue`, store test | `crates/core/src/api.rs`, `src/core.worker.ts`, `src/core.ts`, `src/stores/project.ts`, `src/components/steps/PartStep.vue` | S1    |

S1 touches no file of waves 7a to 7e. It can run at the same time as them. S2 touches `api.rs`. Do not run it at the same time as a wave that changes `api.rs`.
