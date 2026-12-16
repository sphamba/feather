# Volume mesh generation: bottom-up Delaunay

Status: Done

This document describes the volume mesher in `crates/core/src/mesh/`. The mesher works bottom-up: it divides the sharp edges (1D), then remeshes the faces (2D), then fills the volume with a Delaunay tetrahedralization (3D). It returns a `TetMesh`, so the API and the viewer do not depend on the mesh stages.

## 1. Overview

| #   | Stage              | Input                            | Output                                                         | Module                       |
| --- | ------------------ | -------------------------------- | -------------------------------------------------------------- | ---------------------------- |
| 1   | Size field         | Geometry, results                | Target size `h(x)`                                             | `mesh/size.rs` (present)     |
| 2   | Edge nodes         | Edges, `h(x)`                    | Feature nodes and segments; an interior node on each open edge | `mesh/features.rs` (present) |
| 3   | Surface remeshing  | STL, feature nodes, `h(x)`       | Closed triangle mesh, with a lock and a face id per entity     | `mesh/surface.rs`            |
| 4   | Delaunay           | Surface nodes                    | Delaunay tetrahedralization of the nodes                       | `mesh/delaunay.rs`           |
| 5   | Boundary recovery  | Delaunay mesh, surface triangles | Tet mesh that contains all surface triangles                   | `mesh/recover.rs`            |
| 6   | Interior           | Recovered mesh                   | Tets inside the part only                                      | `mesh/recover.rs`            |
| 7   | Refinement         | Interior mesh, `h(x)`            | Tets with a good radius-edge ratio and the target size         | `mesh/refine.rs`             |
| 8   | Quality            | Refined mesh                     | Mesh without slivers                                           | `mesh/quality.rs` (present)  |
| 9   | Feature separation | Improved mesh, geometry          | Conforming edge bisections at disjoint feature contacts        | `mesh/refine.rs`             |
| 10  | Tags and checks    | Mesh, geometry                   | Node tags, boundary face ids, dihedral and volume checks       | `mesh/delaunay_mesher.rs`    |

There is no outer pass loop. Each stage runs one time. The surface mesh from stage 3 is the boundary of the final mesh, except for the Steiner points that stages 5, 7 and 9 add on it.

## 2. Single pipeline

- [x] `mesh()` in `mesh/mod.rs` calls the Delaunay mesher directly.
- [x] There is one `Params` structure, with no mesher selection field.
- [x] If boundary recovery and its enclosure retry produce no tets, return `FeatureError::NoElements`. The error recommends a smaller simplification size.

## 3. Predicates

- [x] Use the `robust` crate (pure Rust, MIT or Apache-2.0, no dependencies, builds for wasm32) for `orient3d` and `insphere`. These are the Shewchuk adaptive exact predicates. This is the only new dependency.
- [x] Use the exact predicates for all topological decisions (point location, cavity, flips, crossing tests). Use `f64` for the quality measures and the positions. The signed tet volume uses `orient3d` when its `f64` value is below the error bound of the determinant.

## 4. Stages 2 and 3: feature sampling and surface remeshing

### Stage 2: feature sampling

- [x] For Delaunay feature sampling, divide every open `Geometry::edges` feature polyline into at least two segments, independently of `h`. Every open feature edge therefore gains a strict interior node; this does not require every STL segment to split.
- [x] Sample closed feature loops with the same angle and size rules.
- [x] In a tetrahedral mesh with a zone, an STL edge segment that is longer than the size and nearer to a zone boundary point than its length is cut in half until this is not true. Then m(s) follows the size gradient from the zone curve, not only the size at the segment middle.
- [x] Without `follow_curvature`, a chord sag rule replaces the angle rule. A turn τ between segments of mean length ℓ adds sqrt(τ·ℓ / (8·δ)) to m(s), with the sag limit δ of the size field, but not more than τ / `delaunay_theta_max`. Thus an arc of radius R and turn φ gets φ·sqrt(R / (8·δ)) segments, and an arc with a full sag less than δ gets no added node. A closed loop keeps at least 3 segments. A sharp turn is a geometry vertex, so it stays a node. In a wall layer mesh of thickness t, a turn with a radius ℓ/τ less than t keeps the full τ / `delaunay_theta_max`, so the wall around a round tighter than t turns in steps of at most `delaunay_theta_max`. Zone boundary curves in a wall layer mesh also keep the full τ / `delaunay_theta_max`, because a coarse zone curve near a part edge makes the wall invalid.

### Imprint of supports and loads

`Params.constraints` gives the picked points and the zones of the supports and loads. `mesh/imprint.rs` changes a copy of the STL before stage 2:

- [x] Each point is added to the STL triangles and becomes a geometry vertex, thus a locked node.
- [x] For each zone, the boundary curve is the set of surface points at the distance `radius` from the target polylines, on the STL triangles that come within `radius` of the target and connect to it. Points on the curve are added to the triangles near it until the distance between adjacent curve points is less than the size field and `radius / 6`. A new point that is near a crossing of the curve and an STL edge goes to that crossing. Then the triangles are cut along the curve. No new STL vertex is added away from the curve, except where an STL edge goes into the zone between two outside vertices. A zone with `clip` stays on the face that holds the target.
- [x] Each region of a face inside or outside of the zones gets a new face id, so the curves become feature edges. The size field stays on the original geometry. After meshing, the locks and the face ids go back to the original geometry, so the faces, edges and vertices keep their ids.
- [x] The size field gets the curve spacing `radius × θ_max` at each curve point, then it is graded again. Thus the mesh near the curve has the size of the curve segments.
- [x] The faces at each tangent edge that is not in `Constraints::edges` become one face, so the mesh can go across the edge (see `docs/design/0006-seams.md`). On these joined faces, the locks and the face ids go back to the original geometry by the nearest STL triangle or segment.
- [x] The layered mesh and refinement use the same imprint.

### Stage 3: surface remeshing

Isotropic remeshing (Botsch and Kobbelt, 2004) on the STL triangles, with the feature edges locked.

1. [x] Copy the STL triangles into a simple mesh structure (positions, triangles, and an edge map or half-edges). Each vertex has a `Lock`: `Corner(id)`, `Edge(id)` or `Face(id)`. Each triangle has its face id.
2. [x] Insert the feature nodes of stage 2. Split the STL edge polyline segments at the feature nodes.
3. [x] Remove the STL vertices on the edge polylines that are not feature nodes. Collapse each one along its edge into a neighbor on the same edge. Keep a vertex if the collapse folds a triangle.
4. [x] Repeat `remesh_rounds` times (default 5):
   - [x] Split each edge longer than `4/3 · h(midpoint)`. A split on a feature edge gives an `Edge(id)` node on the polyline.
   - [x] Collapse each edge shorter than `4/5 · h(midpoint)`. Do not move a `Corner` node. Collapse a feature edge only along that feature edge. Do not collapse a `Face` node onto a different face. Do not collapse if a new edge is longer than `4/3 · h`, or if a triangle folds or becomes flat.
   - [x] Flip each edge that is not a feature edge if the flip makes the vertex valences nearer to 6 (4 on an edge node). Do not flip if a triangle folds.
   - [x] Tangential smoothing of the `Face` nodes (area-weighted centroid, in the tangent plane). Project each one to the nearest point of its own STL face.
5. [x] At the end, flip the edges that are not feature edges to the Delaunay condition on each face (sum of the opposite angles at most 180°). This helps stage 5.

Checks: the mesh is closed and manifold. Each feature segment is a chain of mesh edges. Each triangle is on one STL face. The minimum triangle angle is more than 20° away from the acute features.

Measured (release build, default parameters):

| Part     | Nodes | Triangles | Minimum angle | Triangles below 20° | Volume error |   Time |
| -------- | ----: | --------: | ------------: | ------------------: | -----------: | -----: |
| Cube     |    56 |       108 |         35.7° |                   0 |          0 % | 0.02 s |
| Cylinder |    73 |       142 |         21.3° |                   0 |       1.45 % | 0.10 s |
| Bracket  | 1 844 |     3 704 |         20.5° |                   0 |       0.07 % | 0.45 s |

- [x] Bracket time: the projection searches all the triangles of the face. Use one BVH for each face. Target: less than 1 s.
- [x] Bracket angles: find the cause of the 62 triangles below 20°, and remove the ones that are not at acute features.

## 5. Stage 4: Delaunay

- [x] Bowyer-Watson insertion. The tets are stored as 4 node ids and 4 neighbor ids.
- [x] Start with a large tetrahedron that contains the bounding box. Its 4 nodes are not part of the output.
- [x] Point location: visibility walk with `orient3d`, from the last new tet.
- [x] Cavity: the tets whose circumsphere contains the point (`insphere > 0`). Use a breadth-first search from the located tet. Connect the point to the cavity boundary faces.
- [x] Insert the points in a spatial order (sort by Morton code or Hilbert code, with a random start inside each level, BRIO). This keeps the walks short.
- [x] Keep the insertion function public. Stages 5 and 7 insert points one by one into the same structure.
- [x] Delete the tets that are marked as removed only at the end (or reuse their slots).

Target: 100 000 random points in less than 1 s in a release build. Measured: 0.67 s.

Limit: the enclosing tetrahedron is finite. Its nodes can enter the circumsphere of a very flat hull tet, and that tet is then missing from the output. Symbolic infinite nodes are the upgrade path. Boundary recovery (stage 5) repairs the missing surface faces.

## 6. Stages 5 and 6: boundary recovery and interior

The Steiner points are free to change the surface mesh slightly, because the surface mesh is ours. Thus a conforming recovery (Steiner points that split the surface entities) is sufficient. A constrained recovery with flips only (Si, Diazzi et al. 2023) is the upgrade path if conforming recovery adds too many points.

1. [x] Edge recovery: for each surface edge that is not a tet edge, insert its midpoint (projected to its STL face, or to its polyline for a feature edge). Split the surface edge and its two surface triangles. Repeat until all surface edges are tet edges.
2. [x] Face recovery: for each surface triangle that is not a tet face, insert a point on it (the circumcenter if it is inside the triangle and not on an edge, else the midpoint of the longest edge). Project the point to the STL face. Split the surface triangle. Repeat until all surface triangles are tet faces.
3. [x] Stop after `max_steiner` points (default: 4 times the number of surface nodes) and show a warning.
4. [x] The new points get the lock of the entity that they split.
5. [x] Interior: flood fill from the tets of the large tetrahedron. Do not cross a surface triangle. The tets that the flood fill does not reach are inside. Remove all other tets and the 4 nodes of the large tetrahedron.

Checks: each surface triangle is the face of exactly one inside tet. The mesh volume equals the volume inside the surface mesh (to the rounding error).

Measured (release build, default parameters):

| Part     | Edge Steiner points | Face Steiner points | Tetrahedra | Recovery time |
| -------- | ------------------: | ------------------: | ---------: | ------------: |
| Cube     |                   0 |                   0 |        121 |    0.000 66 s |
| Cylinder |                   0 |                   0 |        150 |    0.000 75 s |
| Bracket  |                 133 |                   2 |      6 000 |     0.052 7 s |

The bracket surface took 37.9 s. This time is not in the recovery time.

## 7. Stage 7: refinement

Delaunay refinement (Shewchuk, 1998) with the size field.

- [x] Bad tet: radius-edge ratio more than `B` (default 2), or circumradius more than `h(circumcenter)`.
- [x] Use a priority queue on the bad tets, the largest first.
- [x] For each bad tet, compute its circumcenter. If the circumcenter is in the diametral sphere of a surface triangle (it encroaches the triangle), do not insert it. Split the surface triangle as in stage 5 step 2 instead. Else insert the circumcenter.
- [x] Keep the surface triangles as constraints: the cavity of a new point must not go across a surface triangle.
- [x] Stop at `max_refine_points` (default 1 000 000 / 5 nodes) and show a warning.
- [x] The first mesh must be coarse. `h_global` is the bounding-box diagonal divided by 4 when it is not positive. `SizeField` uses the minimum of the global size, twice the local thickness, a curvature limit, and the result-driven size when present. The local thickness at an STL vertex is the distance along the inward vertex normal to the opposite surface. If the normal of an adjacent face is almost perpendicular to the vertex normal (a concave corner), the local thickness is the smallest distance along the inward normals of the vertex and of its adjacent faces. These rays do not count a hit on a face at the vertex, or a hit on a face that is almost parallel to the ray (`RAY_GRAZE`). It limits the size gradient with ratio `g`. Each body has its own grid, so a body does not change the size of another body across a gap. The gap between two walls does not change the size of the tetrahedral mesh. The surface remesh puts a node opposite each face node across a gap narrower than the size, and then flips the edges to Delaunay. Thus both walls get matching triangles, and boundary recovery does not split them. Each body gets its own Delaunay mesh. If boundary recovery fails, the tetrahedral mesh limits the size to the gap and meshes the surface again one time. The wall layer mesh limits the size next to a gap `g`, because boundary recovery cannot split the frozen inner wall surface. The limit is `sqrt(d (d + g))`, where `d = max(w - t, w/2)` is the distance from the gap face to the inner wall surface across the solid of thickness `w`. A sphere through a face and its matched face across the gap then stays out of the inner wall surface. Thus the slot faces of a thick part keep the size of the other faces. A gap narrower than the smallest size is an error.
- [x] The `follow_curvature` option ("Fine mesh on curved surfaces" in the Volume mesh field, off by default) sets the curvature limit. "Refine simulation" uses the same option. When the option is on, the limit is the curvature radius times `k_curv`, and feature sampling uses `delaunay_theta_max`. When the option is off, one chord sag budget ε·V applies, with V the part volume and ε = 1 %. A segment of length h on a curve of radius R has a sag of about h² / (8·R). Triangles with a similar curvature radius (at most a factor of 2) make a region, and the full sag of a region is R·(1 - cos(φ/2)) over its turn φ. The size field finds the sag limit δ so that Σ A_i·min(full sag_i, δ) = ε·V, with A_i the triangle areas. A triangle with a full sag of at most δ gets no limit. Each other triangle gets the limit sqrt(8·R·δ), but not less than R·`k_curv`. Thus the mesh is never finer than with the option on. Thus flat faces use no budget, a small fillet uses only its small full sag and stays coarse, and a large curved face keeps its shape. The total volume error is at most about ε·V. The wall layer mesh uses the same option. With the option off, its sag on curved regions is at most t/8, with t the wall thickness, so the size there is at most the wall size sqrt(R·t). A round with a radius R less than t always has a limit. The limit is the wall size if the full sag of the round is at most t/8 (for a quarter round, R of at most about 0.43·t), else at most R. A triangle with no limit also has no curvature radius for the wall size rule of the layer. Thus a small fillet stays coarse, and the wall on a hole does not change size abruptly at the flat faces next to it.

Measured (release build, default parameters):

| Part     | Interior points | Surface points | Tetrahedra | Within 1.5 h | Minimum dihedral | Maximum dihedral |       Time |
| -------- | --------------: | -------------: | ---------: | -----------: | ---------------: | ---------------: | ---------: |
| Cube     |               1 |              0 |        125 |      100.00% |           4.883° |         172.078° | 0.000 46 s |
| Cylinder |               1 |              0 |        161 |      100.00% |           0.130° |         179.746° | 0.000 47 s |
| Bracket  |             732 |              1 |     10 581 |       99.98% |           0.312° |         179.370° |    0.274 s |

Each boundary triangle is an outward face of exactly one tet. The volume error is at most 2.5e-15. Every tet with four `Free` nodes has a radius-edge ratio of at most `B`.

Limit: a surface split must use a projected circumcenter strictly inside its parent triangle. The split is rolled back if the three child triangles do not conform. Other bad boundary tets stay for stage 8. Persistent constrained recovery is the upgrade path.

Delaunay refinement does not remove the slivers. Stage 8 removes them.

## 8. Stage 8: quality

- [x] Use `quality::improve` (flips and constrained smoothing). It removed the slivers without extra circumcenter insertion. Smoothing guards the total volume error with a tuned ceiling of 0.95 %.
- [x] Target: minimum dihedral angle more than `θ_reject` (2°) on the cube, the cylinder and the bracket. The measured final minimum angles are 19.15°, 5.28° and 11.51°. Report any bad tets that remain as warnings.

## 9. Stage 9: post-quality feature separation

Feature contacts come from node locks and boundary ownership. A `Corner` lock expands to all feature edges and STL faces incident to the corner. An `Edge(id)` lock contributes feature edge `id` and all faces incident to that edge, a `Face(id)` lock contributes face `id`, and `Free` contributes nothing. A tet has the union of its four nodes' contacts. A boundary triangle has the union of its three nodes' contacts plus its owner face id.

- [x] Feature edges are adjacent when their closures share an endpoint. Faces are adjacent when they share any STL vertex, including only a corner.
- [x] Separation checks the features of the original geometry. A zone curve is not a feature for this check. Its nodes are face nodes of the original face, and the regions of one face are one face.
- [x] Every tet and boundary triangle must not touch two disjoint feature edges or two disjoint faces. Every open feature edge must also retain a strict interior node. An open feature edge is in the mesh when it has an `Edge(id)` node or the corners at both of its ends.
- [x] Run quality before this final separation pass, so quality flips cannot reintroduce uncorrected violations. Run the existing dihedral-angle and volume checks after separation.
- [x] If bad dihedrals remain, retry one time from the refined mesh with `quality_rounds = 20` and `theta_quality = 20`. Run quality and feature separation again, followed by a post-separation quality pass. Keep the explicit best-effort warning if bad tets remain. The normal path does not run these extra stages.
- [x] In this retry, a bad tet with only `Inner` and `Corner` nodes cannot change by smoothing. If flips cannot remove it (for example a flat cap on two frozen faces), split its longest interior edge at the midpoint with a `Free` node, then run quality again. Smoothing moves the new node off the flat tet. The normal path also splits such tets. If quality then leaves bad tets, it runs quality one more time with the retry values on the split mesh. A flat cap on a curved frozen surface often needs this pass, because the flips and moves of the neighbour tets make the space for the new node. The full retry runs only if bad tets remain after this pass.
- [x] Deterministically bisect the longest offending connectors in `refine.rs`. Update all incident tets and boundary triangles, preserve feature chains and boundary owner face ids, and reject splits that cause degeneracy or inversion.
- [x] Use `Free` for an interior midpoint, project a feature-edge midpoint to its polyline and use `Edge(id)`, or project a midpoint with a common incident face onto that face and use `Face(id)`.
- [x] Track failed candidates and use `Params::max_refine_points` as the insertion budget. Stop on success, budget exhaustion, or no valid progress.
- [x] Return best-effort output if the pass cannot finish. Emit an explicit warning with the residual invalid-tet, invalid-boundary-triangle and missing-feature-interior counts.

Limit: budget exhaustion or lack of valid progress can leave violations. When a warning reports nonzero residual counts, feature separation and open-feature interiors are not guaranteed.

## 10. Stage 10: tags and checks

- [x] The node locks come from stages 3, 5, 7 and 9. The inside nodes are `Free`.
- [x] `boundary_face_ids` from the face ids of the surface triangles, preserved by feature separation.
- [x] Compare the mesh volume with the STL volume after feature separation. Show a warning if the difference is more than 1 %.
- [x] Progress messages after each stage.

## 11. Parameters

| Name                 | Default | Function                                                            |
| -------------------- | ------- | ------------------------------------------------------------------- |
| `k_curv`             | 0.5     | Curvature-radius factor in the size field                           |
| `follow_curvature`   | false   | Use `k_curv` and `delaunay_theta_max`, else the chord sag limit     |
| `g`                  | 1.5     | Size-gradient limit                                                 |
| `theta_quality`      | 15°     | Quality target for flips and constrained smoothing                  |
| `quality_rounds`     | 10      | Rounds of each quality phase                                        |
| `theta_reject`       | 2°      | Dihedral-angle warning threshold                                    |
| `h_global`           | 0       | Global size, with bounding-box diagonal / 4 when not positive       |
| `delaunay_theta_max` | 24°     | Maximum turning angle for Delaunay feature sampling                 |
| `remesh_rounds`      | 5       | Rounds of split, collapse, flip and smoothing                       |
| `b`                  | 2       | Maximum radius-edge ratio in stage 7                                |
| `max_steiner_factor` | 4       | Surface-node multiplier for the recovery Steiner-point limit        |
| `max_refine_points`  | 200 000 | Insertion budget for refinement and post-quality feature separation |

## 12. Tests

Each debug test must run in a few seconds. The bracket runs only in release builds.

- [x] **Delaunay** (random points, points on a grid, the 8 corners of a cube): positive volumes, empty circumspheres (brute force on small sets), convex hull volume.
- [x] **Feature sampling** (open and closed polylines): every open `Geometry::edges` polyline has at least two segments and a strict interior node independently of `h`. Closed loops follow the angle and size rules.
- [x] **Surface** (cube, cylinder, bracket): closed and manifold, feature chains, face ids, minimum angle.
- [x] **Recovery** (cube, cylinder, bracket in release): each surface triangle is the face of exactly one inside tet, interior faces have two incidents, volumes are positive, and tet volume equals the surface volume.
- [x] **Refinement** (cube, cylinder, bracket in release): radius-edge ratio at most `B` away from the boundary, sizes at most `1.5 h` for most tets.
- [x] **Feature separation**: corner-expanded contacts, closure-adjacent edges, corner-adjacent faces, disjoint contacts on tets and boundary triangles, feature-chain and face-id preservation, degeneracy and inversion rejection, determinism, and warnings with residual counts on incomplete passes.
- [x] **Imprint** (cube, in release): a picked point is a node, a zone boundary is a chain of nodes that no surface edge crosses, a clipped zone stays on its face, the layered mesh keeps both and applies feature separation when a zone curve is near a cube edge, and the minimum dihedral angle is at least 0.9 times the angle without the point and the zone.
- [x] **Mesher** (cube, cylinder, bracket in release): positive volumes, minimum dihedral angle more than `θ_reject`, volume within 1 %, feature chains, open-feature interiors, disjoint-feature-contact checks, determinism.

Release build, default parameters:

| Part     | Nodes |  Tets | Minimum dihedral | Maximum dihedral | Volume error | Warnings                   |      Time |
| -------- | ----: | ----: | ---------------: | ---------------: | -----------: | -------------------------- | --------: |
| Cube     |    57 |   125 |           19.15° |          152.16° |     0.000 0% | None                       |  23.65 ms |
| Cylinder |    95 |   200 |            5.28° |          169.95° |     0.950 0% | None                       | 125.94 ms |
| Bracket  | 2 614 | 9 612 |           11.51° |          168.36° |     0.069 4% | One winding-number warning | 932.92 ms |

Bracket stage times: size field 33.333 ms, feature nodes 0.208 ms, surface remeshing 569.904 ms, boundary recovery 31.655 ms, refinement 95.928 ms, quality 190.375 ms, tags and checks 9.281 ms.

The explicit `delaunay_theta_max = 24°` setting gives a cylinder volume error of 0.950 0%, which meets the 1 % limit.

## 13. Waves

Each wave is small enough for one agent. Run the waves in this order. The waves in one row can run in parallel, in separate worktrees.

| Wave | Content                                                                                                   | Depends on |
| ---- | --------------------------------------------------------------------------------------------------------- | ---------- |
| D1a  | Section 3 and section 5 (`robust`, `mesh/delaunay.rs`), Delaunay tests                                    | -          |
| D1b  | Section 4 (`mesh/surface.rs`), surface tests                                                              | -          |
| D2   | Section 6 (`mesh/recover.rs`), recovery tests                                                             | D1a, D1b   |
| D3   | Section 7 (`mesh/refine.rs`), refinement tests                                                            | D2         |
| D4   | Sections 2, 8, 9 and 10: single pipeline, quality, feature separation, tags, mesher tests and screenshots | D3         |

## 14. References

- M. Botsch, L. Kobbelt. A remeshing approach to multiresolution modeling. SGP 2004.
- J. R. Shewchuk. Tetrahedral mesh generation by Delaunay refinement. SoCG 1998.
- J. R. Shewchuk. Adaptive precision floating-point arithmetic and fast robust geometric predicates. 1997.
- H. Si. TetGen, a Delaunay-based quality tetrahedral mesh generator. ACM TOMS 2015.
- L. Diazzi, D. Panozzo, A. Vaxman, M. Attene. Constrained Delaunay tetrahedrization: a robust and practical approach. ACM TOG 2023.
- C. Marot, J. Pellerin, J.-F. Remacle. One machine, one minute, three billion tetrahedra. IJNME 2019.
