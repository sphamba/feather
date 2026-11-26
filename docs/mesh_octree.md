# Volume mesh generation

This document gives the plan for the volume mesher in `crates/core/src/mesh/`. The mesher makes TET4 elements with isosurface stuffing (Labelle and Shewchuk, 2007) on a graded octree. Before the stuffing, it captures the corners and the sharp edges of the part. Section 10.5 of `PLAN.md` then converts the TET4 elements to TET10.

## 1. Overview

| #   | Stage         | Input                             | Output                                                       |
| --- | ------------- | --------------------------------- | ------------------------------------------------------------ |
| 1   | Size field    | Geometry, quality slider, results | Target size `h(x)`                                           |
| 2   | Feature nodes | Corners, edges, `h(x)`            | Obligatory points on the corners and the sharp edges         |
| 3   | Octree        | `h(x)`, feature nodes, conflicts  | Balanced graded octree                                       |
| 4   | BCC lattice   | Octree                            | Lattice points, lattice edges, background tets               |
| 5   | Feature warp  | Lattice, feature nodes            | Lattice points locked on the corners and edges, or conflicts |
| 6   | Stuffing      | Lattice, signs, cut points        | TET4 mesh                                                    |
| 7   | Verification  | TET4 mesh, geometry               | Accepted mesh, or conflicts                                  |
| 8   | Quality       | TET4 mesh                         | Improved TET4 mesh                                           |
| 9   | Tags          | TET4 mesh, geometry               | Corner, edge and face tags on the boundary nodes and faces   |

Stage 8 runs in each pass, before the dihedral angle check of stage 7. Thus a bad tet that the quality stage can repair does not cause a refinement. If stage 5 or 7 finds conflicts, the mesher refines the octree at the conflicts and starts again from stage 3. The loop stops after `max_passes` passes. If conflicts remain, the mesher keeps the last mesh and shows a warning.

The first mesh uses the smallest number of points that captures the features. Later meshes use a size field from the results of the previous solve (section 11).

## 2. Inputs

- [x] `Geometry` (`crates/core/src/geometry.rs`):
  - [x] `mesh`: STL triangles, merged vertices, consistent orientation.
  - [x] `faces`: the triangle groups, separated at the sharp edges.
  - [x] `edges`: the sharp edges as vertex polylines. An edge is a closed loop if its first point is the same as its last point. `faces` gives the adjacent faces.
  - [x] `vertices`: the corners (the points where edges meet).
- [x] Geometry tools (`PLAN.md` section 10.1): BVH, unsigned distance, winding number, local thickness.
- [ ] Quality slider: "Quick", "Normal" or "Accurate". It sets `h_global`.
- [ ] Optional: the size field from a previous solve.

Reject the part before meshing if an edge has 1 face (open boundary) or 3 or more faces (non-manifold). Tell the user to repair the STL file.

## 3. Conventions

- [x] Use `f64` for all positions.
- [x] The implicit function `f(x)` is the signed distance to the STL surface. Its sign is **positive inside** and negative outside. Get the sign from the generalized winding number. Get the magnitude from the BVH.
- [x] Each lattice point has a sign: `+`, `-` or `0`. A point with `f = 0` and all warped points get the sign `0`.
- [x] Each node has a lock level: `Corner`, `Edge(id)`, `Face(id)`, or `Free`. Stages 6 and 8 must not move a locked node off its entity.

## 4. Stage 1: size field

Make `h(x)` from the minimum of these values:

| Term      | Value                                                                | Source                      |
| --------- | -------------------------------------------------------------------- | --------------------------- |
| Global    | `h_global` from the quality slider                                   | User                        |
| Thickness | Local thickness × 2 (first mesh), local thickness / 2 (later meshes) | `PLAN.md` 10.2              |
| Curvature | Curvature radius × `k_curv`                                          | Face curvature from the STL |
| Results   | Size from the previous solve (section 11)                            | Error estimator             |

- [x] Limit the gradient: `h(y) <= h(x) + (g - 1) · |y - x|`, with `g = 1.5`.
- [ ] Scale `h` to stay in the DOF budget (`PLAN.md` 10.2).
- [x] For the first mesh, set `h_global` to a large value (the bounding box diagonal / 4). The features and the thickness then control the size.
- [x] The first mesh must be coarse and fast. Without a results term:
  - [x] The feature node rule of stage 3 uses `max(d_i, h(x))`, not `d_i`.
  - [x] Without graded surface mode, a conflict does not refine a leaf below `h(x)`. With graded surface mode, conflicts can refine to `max_depth` (section 6).
  - [x] Size-field refinement uses at most depth 6 (64 cells on each axis). The feature and conflict depth limits depend on the surface mode (section 6).
  - [x] Measured with graded surface mode disabled (release build): cube 432 tets, cylinder 1,951 tets, bracket 59,330 tets in 2.24 s.

## 5. Stage 2: feature nodes

The feature nodes are the obligatory points. Each one has a position and an owner (corner id, or edge id and arc length position).

### 5.1 Corners

Make one feature node at each `Geometry::vertices` entry.

### 5.2 Edges

For each edge polyline:

1. [x] Compute the cumulative arc length `s` and the cumulative turning angle `τ(s)`. The turning angle at a polyline point is the angle between the two adjacent segments.
2. [x] Compute the measure `m(s) = ∫ ds / h(s) + τ(s) / θ_max`, with `θ_max = 45°`.
3. [x] Compute the number of segments: `n = max(n_min, ceil(m(L)))`. Use `n_min = 1` for an open edge, and `n_min = 3` for a closed loop.
4. [x] Place the points at equal steps of `m`. Interpolate the position along the polyline.
5. [x] Do not duplicate the end points. The corners from 5.1 are the end points.

With `θ_max = 45°`, a full circle gets 8 segments. The chord height is then `1 - cos(22.5°) = 7.6 %` of the radius.

A closed loop without a corner has no fixed start point. Start at the polyline point with the largest turning angle.

### 5.3 Feature segments

Two consecutive points on an edge make a feature segment. Each feature segment must become a chain of mesh edges (stage 5).

## 6. Stage 3: octree

- [x] The root cube is the bounding box, made cubic and enlarged by 10 % on each side.
- [x] Refine a leaf of width `w` while one of these conditions is true:
  1. [x] `w > min h(x)` at the probe points of the leaf (the center and the 8 corners).
  2. [x] The leaf has a refinement request from a conflict (stages 5 and 7).
  3. [x] The leaf contains a feature node, and `w > d_i`. Here `d_i` is the distance from that feature node to the nearest other feature node. This a priori rule makes the conflicts less frequent.
- [ ] Apply the conditions of Labelle and Shewchuk, section 5:
  - [x] **Continuation condition** (graded surface mode disabled). If a leaf face has mixed signs (a `0` counts as both signs), the leaf on the other side of the face must have the same size. If a corner has the sign opposite to the center sign, or a zero sign, the 3 leaves that share faces at that corner must exist.
  - [x] **Weak balance condition.** If an octant `o` meets an octree edge `e` with `|e| < width(o) / 2`, make every child of `o` that meets the interior of `e`.
  - [ ] **Extra octant rule.** If a leaf has a violated center and a face with two opposite violated corners, add a leaf across that face.
- [x] Limit the depth to `max_depth`.

### 6.1 Graded surface mode

With `Params::graded_surface = true`:

- [x] Omit the continuation condition. Mixed-sign non-BCC background tets are allowed, and stage 6 clips them.
- [x] Keep the weak balance condition. The leaves on opposite sides of a mixed-sign face have a size ratio of at most 2:1.
- [x] On the first mesh, stop size-field refinement at depth 6. Feature-node targets based on `max(d_i, h(x))` and conflict refinement, including feature-warp conflicts, can continue beyond depth 6 to `max_depth`. The size-field limit stays at depth 6.

With graded surface mode disabled, the continuation condition makes sure that only BCC tets meet the surface. The feature warp of stage 5 then works on a locally uniform BCC lattice.

## 7. Stage 4: BCC lattice

- [x] Lattice points: the corners of the leaves (black points) and the centers of the leaves (red points).
- [x] Black edges join two black points, or two red points, along an axis. Their length is `w`. Red edges join a center to a corner. Their length is `√3/2 · w`.
- [x] Background tets, from Labelle and Shewchuk, figure 7 and figure 10:
  - [x] BCC tets between two face-adjacent leaves of the same size.
  - [x] Quadrisected BCC tets on the coarse side of a level change.
  - [x] Half-pyramids on the fine side. The half-pyramid diagonal must touch a corner or the center of the parent.
- [x] Store, for each lattice point: its position, its sign, its lock level, its adjacent lattice edges, and the width `w` of its leaf.

## 8. Stage 5: feature warp

This stage puts lattice points on the corners and the sharp edges before the standard stuffing.

### 8.1 Feature nodes

For each feature node `p`, corners first:

1. [x] Find the nearest lattice point `q` that is not locked.
2. [x] If `|q - p| > β · w(q)`, add a conflict.
3. [x] If another feature node also has `q` as its nearest point, add a conflict.
4. [x] Else, move `q` to `p`, set its sign to `0`, and lock it (`Corner` or `Edge(id)`).

### 8.2 Edge paths

For each feature segment `(p_k, p_k+1)`, with lattice points `q_k` and `q_k+1`:

1. [x] Find the shortest path from `q_k` to `q_k+1` in the lattice edge graph (Dijkstra). The cost of a lattice edge is its length plus `λ ×` the distance from its midpoint to the segment.
2. [x] The path must not go through a locked point, except at its two ends.
3. [x] Move each intermediate path point to the nearest point on the edge polyline between `p_k` and `p_k+1`. If the displacement is more than `β · w`, add a conflict. Else, set the sign to `0` and lock the point (`Edge(id)`).
4. [x] If no path exists, add a conflict.

### 8.3 Conflicts

Each conflict gives the leaves that contain the points involved. Stage 3 refines these leaves in the next pass. Do all the checks of a pass before the refinement, so that one pass collects all the conflicts.

## 9. Stage 6: stuffing

Follow Labelle and Shewchuk, section 3. The locked points have the sign `0`. The standard rules then keep them in place.

1. [x] **Signs.** Compute the sign of each lattice point that is not locked.
2. [x] **Cut points.** For each lattice edge with one `+` end and one `-` end, compute the intersection of the edge with the STL triangles (BVH segment query). If the edge cuts the surface more than once, add a conflict, because the lattice is too coarse there.
3. [x] **Warp.** A cut point `c` on edge `e` violates the end point `v` if `|c - v| < α · |e|`. Use `α_long` on same-color axis-aligned edges and `α_short` on all other edges. Move each violated point that is not locked to a violating cut point. Set its sign to `0`, and remove the cut points on its adjacent edges. Do the points in a fixed order (by lattice index), so that the result is deterministic. Do not warp a `+` point that anchors a locked point: a `+` point in a tet that has two locked vertices. Else no stencil keeps the locked points of an edge path.
4. [x] **Stencils.** For each BCC background tet with at least one `+` vertex, use the stencil table (81 sign cases, 12 stencils, figure 3 of the paper). In graded surface mode, use the stencils for every background tet with at least one `+` vertex, including non-BCC tets. Use the diagonal rules for the quadrilateral faces:
   - [x] A quad with a truncated black edge: use the diagonal that touches the cut point on that black edge.
   - [x] A quad with a whole black edge `ab` and two cut points `c` and `d` (diagonals `ac` and `bd`): use the parity rule. If `a` and `b` are black points, use `ac` if `a` has an odd number of coordinates greater than the coordinates of `c`. Else use `bd`. If `a` and `b` are red points, use the opposite choice.
   - [x] In graded surface mode, order the two candidate vertices by global lattice index before applying the diagonal rules. The quad diagonal is then deterministic and independent of the local tet vertex order.
5. [x] With graded surface mode disabled, output a non-BCC tet whole if it has at least one `+` vertex and no `-` vertex. A non-BCC tet with mixed signs adds a conflict. Graded surface mode uses its stencil instead.
6. [x] Discard the tets with 4 zero vertices, except an inside tet with a locked vertex (it keeps the volume that the feature nodes enclose). Option 4 of the paper (refine) is the upgrade path if this removes too much volume.

Default parameters: `α_long = 0.24999`, `α_short = 0.41189` (the "min dihedral, safe" set). Without features and with graded surface mode disabled, this set gives dihedral angles from 9.3171° to 161.6432°, and no background tet can invert.

## 10. Stages 7 to 9: verification, quality, tags

### 10.1 Verification

Add a conflict for each of these failures:

- [x] A feature segment chain is not a set of mesh edges.
- [x] A tet has a volume `<= 0`.
- [x] A tet has a minimum dihedral angle less than `θ_reject`.
- [x] A boundary face centroid is farther than `d_max · w` from the STL surface.

A mixed-sign non-BCC background tet is a conflict only with graded surface mode disabled. Graded surface mode clips it in stage 6; verification does not apply the continuation-mode conflict.

### 10.2 Quality

Stage 8 runs in each pass, between the stuffing and the dihedral angle check of stage 7. The bad tets come mostly from the feature warp and from the cut points near locked nodes.

- [x] Find the bad tets: minimum dihedral angle less than `θ_quality`, or maximum dihedral angle more than `180° - θ_quality`.
- [x] Edge flips (3-2, 4-4 and n-to-m by edge removal) and face flips (2-3) on the bad tets. Do not flip a boundary face or a feature edge chain (a mesh edge with two `Corner` or `Edge` nodes of the same edge).
- [x] Smoothing of the nodes of the bad tets: move the node to increase the minimum dihedral angle of its cavity (local optimization with a line search on the gradient). Move a `Free` node anywhere. Move a `Face` node in the tangent plane, then project it to its STL face. Move an `Edge` node along its edge polyline. Do not move a `Corner` node.
- [x] Do not accept a change that makes a tet invert, or that makes the minimum dihedral angle of the local cavity smaller.
- [x] Repeat flips and smoothing until no change improves the mesh, or for at most `quality_rounds` rounds.
- [x] Give the boundary nodes without a lock the level `Face(id)` before the smoothing (see 10.3), so that the smoothing keeps them on the surface.
- [ ] Target with the default parameters: no tet below `θ_reject` on the cube, the cylinder and the bracket, and the bracket conflicts are less than before stage 8. Report the min and max dihedral angles, and the time.
- [x] The time of stage 8 must stay small compared to the other stages (the bracket first mesh stays at a few seconds in a release build).

### 10.3 Tags

- [x] Tag each boundary node with its lock level. Tag the remaining boundary nodes with `Face(id)` from the nearest STL triangle (`Geometry::triangle_face`).
- [x] Tag each boundary face with its STL face (for supports, loads and skin elements).
- [x] Add the node tags and the boundary face tags to `TetMesh`, and to the `VolumeMesh` getters in `crates/core/src/api.rs`.
- [x] Compare the mesh volume with the STL volume. Show a warning if the difference is more than 1 %.

## 11. Refinement from the results

1. [ ] After a solve, compute a target size `h_e` for each element from an error estimator (for example Zienkiewicz-Zhu stress recovery).
2. [ ] Store `h_e` on the octree leaves of the previous mesh. Each leaf gets the minimum `h_e` of the elements whose centroid is in that leaf. The octree cubes are not deformed, so a point search goes down the tree directly.
3. [ ] Make a new mesh from the start (stages 1 to 9). In stage 1, get the "Results" term from the stored octree.
4. [ ] Transfer the fields to the new mesh if necessary (for example, the history for a restart).

Making a new mesh is simpler and more robust than a local refinement of the deformed mesh. If remeshing is too slow for large parts, refine only the leaves that change, and stuff again only these leaves and their neighbors.

## 12. Parameters

| Name                     | Default          | Function                                                                                                            |
| ------------------------ | ---------------- | ------------------------------------------------------------------------------------------------------------------- |
| `θ_max`                  | 45°              | Maximum turning angle for each edge segment                                                                         |
| `k_curv`                 | 0.5              | Curvature term of the size field (tune)                                                                             |
| `g`                      | 1.5              | Maximum size ratio between neighbors                                                                                |
| `α_long`                 | 0.24999          | Warp limit on same-color axis-aligned edges                                                                         |
| `α_short`                | 0.41189          | Warp limit on all other edges                                                                                       |
| `β`                      | 0.6              | Maximum feature warp, as a fraction of `w`. With 0.25, the cube corners stay free (8 conflicts, volume error 1.8 %) |
| `λ`                      | 4                | Distance weight in the edge path cost (tune)                                                                        |
| `θ_quality`              | 15°              | Stage 8 improves the tets below this angle (tune)                                                                   |
| `quality_rounds`         | 10               | Maximum number of flip and smoothing rounds                                                                         |
| `θ_reject`               | 2°               | Minimum dihedral angle after quality improvement (tune)                                                             |
| `d_max`                  | 0.1              | Maximum boundary deviation, as a fraction of `w` (tune)                                                             |
| `max_depth`              | 12               | Maximum octree depth; the first-mesh size field is capped at depth 6                                                |
| `max_passes`             | 6                | Maximum number of octree passes                                                                                     |
| `GRADED_SURFACE`         | `false`          | Global constant used by `Params::default()` to select graded surface mode                                           |
| `Params::graded_surface` | `GRADED_SURFACE` | Per-mesh override: `true` selects graded surface mode; `false` uses continuation mode                               |

## 13. Module layout

| File                          | Content                                             |
| ----------------------------- | --------------------------------------------------- |
| `crates/core/src/mesh/mod.rs` | Pass loop, public `mesh()` function, progress       |
| `mesh/size.rs`                | Size field                                          |
| `mesh/features.rs`            | Feature nodes and feature segments                  |
| `mesh/octree.rs`              | Graded octree, balance and continuation rules       |
| `mesh/lattice.rs`             | BCC lattice and background tets                     |
| `mesh/warp.rs`                | Feature warp and edge paths                         |
| `mesh/stuff.rs`               | Cut points, warp, stencil table                     |
| `mesh/quality.rs`             | Quality measures, flips, smoothing, verification    |
| `crates/core/src/api.rs`      | `Part::mesh()`, `VolumeMesh` getters for the viewer |

- [x] Send a progress message after each stage (`mesh()` argument `progress`).
- [x] Send the progress messages from `Part::mesh()` to JavaScript (`PLAN.md` section 4).
- [ ] Check for cancellation between the stages (`PLAN.md` section 4).

## 14. Tests

- [x] **Stencil table** (BCC tet, all 81 sign cases in both modes; graded non-BCC variants): All output tets have a positive volume. The shared faces of two tets agree.
- [x] **Smooth part** (Sphere): Dihedral angles in [9.3171°, 161.6432°] before the quality stage. Volume within 1 %.
- [x] **Graded conformity** (Icosphere): All output tets have positive volume. Each interior face has conforming orientation in its two adjacent tets.
- [x] **Corners and flat edges** (Cube, both modes): 8 corner nodes at the exact positions. 12 edges are mesh edge chains. Volume within 0.1 %.
- [x] **Curved edges** (Cylinder, both modes): At least 8 nodes on each circle. Both circles are mesh edge chains. Volume within 1 %.
- [x] **Dual-mode integration** (Cube, cylinder and bracket): Run each part with graded surface mode enabled and disabled. The bracket test checks positive dihedral angles and volume within 2 %. It is ignored in debug builds and runs in release builds.
- [ ] **Thin part** (Plate, thickness 1 mm): At least 2 elements through the thickness (TET10).
- [ ] **Concave edge** (L-bracket): The concave edge is a mesh edge chain. No inverted tets.
- [ ] **Acute corner** (Cone or thin wedge): The mesher ends. It shows a warning if conflicts remain.
- [ ] **Refinement** (Cantilever beam): The new mesh is finer at the support. The tip displacement converges.
- [x] **Determinism** (Cube, both modes): Two runs give the same mesh.

## 15. Known limits

- [ ] Near the feature warps, the angle bounds of the paper do not apply. Stage 7 detects bad elements, and stage 3 refines them.
- [ ] At acute corners and acute edges (dihedral angle less than approximately 60°), the warp and the path search can fail at all depths. The mesher then keeps the best mesh and shows a warning.
- [ ] A lattice point has 14 lattice edges. A corner where many edges meet can need a deeper octree before all its edge paths exist.
- [ ] The graded bracket does not meet the `θ_reject` target. In the release test, its dihedral range after 6 passes rounds to 0.00°–180.00°, with 3 dihedral conflicts remaining. The test requires positive dihedral angles and volume within 2 %.

## 16. References

- F. Labelle and J. R. Shewchuk, "Isosurface stuffing: fast tetrahedral meshes with good dihedral angles", ACM SIGGRAPH 2007. https://people.eecs.berkeley.edu/~jrs/papers/stuffing.pdf
- X. Gao, H. Shen, D. Panozzo, "Feature preserving octree-based hexahedral meshing", Computer Graphics Forum 38(5), 2019. The edge path method of section 8.2 comes from this paper.
- M. S. Shephard and M. K. Georges, "Automatic three-dimensional mesh generation by the finite octree technique", IJNME 32, 1991.
- Gmsh manual, `Mesh.MeshSizeFromCurvature`. https://gmsh.info/doc/texinfo/gmsh.html
