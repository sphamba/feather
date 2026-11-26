# Volume mesh generation: bottom-up Delaunay

This document gives the plan for a second volume mesher in `crates/core/src/mesh/`. The mesher works bottom-up: it divides the sharp edges (1D), then remeshes the faces (2D), then fills the volume with a Delaunay tetrahedralization (3D). The output is the same `TetMesh` as the octree mesher of `docs/mesh_octree.md`. Thus the API and the viewer do not change.

## 1. Overview

| #   | Stage             | Input                            | Output                                                     | Module                       |
| --- | ----------------- | -------------------------------- | ---------------------------------------------------------- | ---------------------------- |
| 1   | Size field        | Geometry, results                | Target size `h(x)`                                         | `mesh/size.rs` (present)     |
| 2   | Edge nodes        | Edges, `h(x)`                    | Feature nodes and feature segments                         | `mesh/features.rs` (present) |
| 3   | Surface remeshing | STL, feature nodes, `h(x)`       | Closed triangle mesh, with a lock and a face id per entity | `mesh/surface.rs`            |
| 4   | Delaunay          | Surface nodes                    | Delaunay tetrahedralization of the nodes                   | `mesh/delaunay.rs`           |
| 5   | Boundary recovery | Delaunay mesh, surface triangles | Tet mesh that contains all surface triangles               | `mesh/recover.rs`            |
| 6   | Interior          | Recovered mesh                   | Tets inside the part only                                  | `mesh/recover.rs`            |
| 7   | Refinement        | Interior mesh, `h(x)`            | Tets with a good radius-edge ratio and the target size     | `mesh/refine.rs`             |
| 8   | Quality           | Refined mesh                     | Mesh without slivers                                       | `mesh/quality.rs` (present)  |
| 9   | Tags and checks   | Mesh, geometry                   | Node tags, boundary face ids, volume check                 | `mesh/delaunay_mesher.rs`    |

There is no pass loop. Each stage runs one time. The surface mesh from stage 3 is the boundary of the final mesh, except for the Steiner points that stages 5 and 7 add on it.

## 2. Switch

- [x] `pub const MESHER: Mesher` in `mesh/mod.rs`, with `enum Mesher { Octree, Delaunay }`. `Params::default()` copies it into `Params::mesher`, so that the tests can run both meshers in one process.
- [x] `mesh()` calls the octree mesher or the Delaunay mesher. Both return `TetMesh`.
- [x] The default was `Octree` until stage 9 passed on the cube, the cylinder and the bracket. It is now `Delaunay`.

## 3. Predicates

- [x] Use the `robust` crate (pure Rust, MIT or Apache-2.0, no dependencies, builds for wasm32) for `orient3d` and `insphere`. These are the Shewchuk adaptive exact predicates. This is the only new dependency.
- [x] Use the exact predicates for all topological decisions (point location, cavity, flips, crossing tests). Use `f64` for the quality measures and the positions.

## 4. Stage 3: surface remeshing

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
| Bracket  | 1,844 |     3,704 |         20.5° |                   0 |       0.07 % | 0.45 s |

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

Target: 100,000 random points in less than 1 s in a release build. Measured: 0.67 s.

Limit: the enclosing tetrahedron is finite. Its nodes can enter the circumsphere of a very flat hull tet, and that tet is then missing from the output. Symbolic infinite nodes are the upgrade path. Boundary recovery (stage 5) repairs the missing surface faces.

## 6. Stages 5 and 6: boundary recovery and interior

The Steiner points are free to change the surface mesh slightly, because the surface mesh is ours. Thus a conforming recovery (Steiner points that split the surface entities) is sufficient. A constrained recovery with flips only (Si, Diazzi et al. 2023) is the upgrade path if conforming recovery adds too many points.

1. [x] Edge recovery: for each surface edge that is not a tet edge, insert its midpoint (projected to its STL face, or to its polyline for a feature edge). Split the surface edge and its two surface triangles. Repeat until all surface edges are tet edges.
2. [x] Face recovery: for each surface triangle that is not a tet face, insert a point on it (the circumcenter if it is inside the triangle, else the midpoint of the longest edge). Project the point to the STL face. Split the surface triangle. Repeat until all surface triangles are tet faces.
3. [x] Stop after `max_steiner` points (default: 4 times the number of surface nodes) and show a warning.
4. [x] The new points get the lock of the entity that they split.
5. [x] Interior: flood fill from the tets of the large tetrahedron. Do not cross a surface triangle. The tets that the flood fill does not reach are inside. Remove all other tets and the 4 nodes of the large tetrahedron.

Checks: each surface triangle is the face of exactly one inside tet. The mesh volume equals the volume inside the surface mesh (to the rounding error).

Measured (release build, default parameters):

| Part     | Edge Steiner points | Face Steiner points | Tetrahedra | Recovery time |
| -------- | ------------------: | ------------------: | ---------: | ------------: |
| Cube     |                   0 |                   0 |        121 |     0.00066 s |
| Cylinder |                   0 |                   0 |        150 |     0.00075 s |
| Bracket  |                 133 |                   2 |      6,000 |      0.0527 s |

The bracket surface took 37.9 s. This time is not in the recovery time.

## 7. Stage 7: refinement

Delaunay refinement (Shewchuk, 1998) with the size field.

- [x] Bad tet: radius-edge ratio more than `B` (default 2), or circumradius more than `h(circumcenter)`.
- [x] Use a priority queue on the bad tets, the largest first.
- [x] For each bad tet, compute its circumcenter. If the circumcenter is in the diametral sphere of a surface triangle (it encroaches the triangle), do not insert it. Split the surface triangle as in stage 5 step 2 instead. Else insert the circumcenter.
- [x] Keep the surface triangles as constraints: the cavity of a new point must not go across a surface triangle.
- [x] Stop at `max_refine_points` (default 1,000,000 / 5 nodes) and show a warning.
- [x] The first mesh must be coarse: use the same size field rules as the octree mesher (`docs/mesh_octree.md` section 4).

Measured (release build, default parameters):

| Part     | Interior points | Surface points | Tetrahedra | Within 1.5 h | Minimum dihedral | Maximum dihedral |      Time |
| -------- | --------------: | -------------: | ---------: | -----------: | ---------------: | ---------------: | --------: |
| Cube     |               1 |              0 |        125 |      100.00% |           4.883° |         172.078° | 0.00046 s |
| Cylinder |               1 |              0 |        161 |      100.00% |           0.130° |         179.746° | 0.00047 s |
| Bracket  |             732 |              1 |     10,581 |       99.98% |           0.312° |         179.370° |   0.274 s |

Each boundary triangle is an outward face of exactly one tet. The volume error is at most 2.5e-15. Every tet with four `Free` nodes has a radius-edge ratio of at most `B`.

Limit: a surface split must use a projected circumcenter strictly inside its parent triangle. The split is rolled back if the three child triangles do not conform. Other bad boundary tets stay for stage 8. Persistent constrained recovery is the upgrade path.

Delaunay refinement does not remove the slivers. Stage 8 removes them.

## 8. Stage 8: quality

- [x] Use `quality::improve` (flips and constrained smoothing). It removed the slivers without extra circumcenter insertion. Smoothing guards the total volume error with a tuned ceiling of 0.95 %.
- [x] Target: minimum dihedral angle more than `θ_reject` (2°) on the cube, the cylinder and the bracket. The measured final minimum angles are 19.15°, 5.28° and 11.51°. Report any bad tets that remain as warnings.

## 9. Stage 9: tags and checks

- [x] The node locks come from stages 3, 5 and 7. The inside nodes are `Free`.
- [x] `boundary_face_ids` from the face ids of the surface triangles.
- [x] Compare the mesh volume with the STL volume. Show a warning if the difference is more than 1 %.
- [x] Progress messages after each stage.

## 10. Parameters

| Name                 | Default              | Function                                                          |
| -------------------- | -------------------- | ----------------------------------------------------------------- |
| `MESHER`             | `Delaunay`           | Global constant used by `Params::default()`                       |
| `delaunay_theta_max` | 24°                  | Maximum turning angle for Delaunay feature sampling               |
| `remesh_rounds`      | 5                    | Rounds of split, collapse, flip and smoothing                     |
| `b`                  | 2                    | Maximum radius-edge ratio in stage 7                              |
| `max_steiner_factor` | 4                    | Surface-node multiplier for the recovery Steiner-point limit      |
| `max_refine_points`  | 200,000              | Maximum points from refinement                                    |
| Other parameters     | As the octree mesher | `θ_max`, `k_curv`, `g`, `θ_quality`, `quality_rounds`, `θ_reject` |

## 11. Tests

Each debug test must run in a few seconds. The bracket runs only in release builds.

- [x] **Delaunay** (random points, points on a grid, the 8 corners of a cube): positive volumes, empty circumspheres (brute force on small sets), convex hull volume.
- [x] **Surface** (cube, cylinder, bracket): closed and manifold, feature chains, face ids, minimum angle.
- [x] **Recovery** (cube, cylinder, bracket in release): each surface triangle is the face of exactly one inside tet, interior faces have two incidents, volumes are positive, and tet volume equals the surface volume.
- [x] **Refinement** (cube, cylinder, bracket in release): radius-edge ratio at most `B` away from the boundary, sizes at most `1.5 h` for most tets.
- [x] **Mesher** (cube, cylinder, bracket in release): positive volumes, minimum dihedral angle more than `θ_reject`, volume within 1 %, feature chains, determinism.

Release build, default parameters:

| Part     | Mesher   |  Nodes |   Tets | Minimum dihedral | Maximum dihedral | Volume error | Warnings                   |       Time |
| -------- | -------- | -----: | -----: | ---------------: | ---------------: | -----------: | -------------------------- | ---------: |
| Cube     | Octree   |    145 |    432 |           45.00° |          101.31° |      0.0000% | None                       |   30.10 ms |
| Cube     | Delaunay |     57 |    125 |           19.15° |          152.16° |      0.0000% | None                       |   23.65 ms |
| Cylinder | Octree   |    525 |  1,951 |           15.06° |          161.67° |      0.6357% | None                       |  147.27 ms |
| Cylinder | Delaunay |     95 |    200 |            5.28° |          169.95° |      0.9500% | None                       |  125.94 ms |
| Bracket  | Octree   | 14,196 | 59,330 |            5.13° |          164.88° |      0.0674% | 473 conflicts              | 2347.79 ms |
| Bracket  | Delaunay |  2,614 |  9,612 |           11.51° |          168.36° |      0.0694% | One winding-number warning |  932.92 ms |

Delaunay bracket stage times: size field 33.333 ms; feature nodes 0.208 ms; surface remeshing 569.904 ms; boundary recovery 31.655 ms; refinement 95.928 ms; quality 190.375 ms; tags and checks 9.281 ms.

Delaunay is the default because it meets the angle, volume and topology targets with fewer nodes, fewer tets and less time on all three parts. The common 45° feature rule gave a cylinder volume error of 1.3603%. The explicit `delaunay_theta_max = 24°` setting gives 0.9500%, which meets the 1 % limit.

## 12. Waves

Each wave is small enough for one agent. Run the waves in this order. The waves in one row can run in parallel, in separate worktrees.

| Wave | Content                                                                                                  | Depends on |
| ---- | -------------------------------------------------------------------------------------------------------- | ---------- |
| D1a  | Section 3 and section 5 (`robust`, `mesh/delaunay.rs`), Delaunay tests                                   | -          |
| D1b  | Section 4 (`mesh/surface.rs`), surface tests                                                             | -          |
| D2   | Section 6 (`mesh/recover.rs`), recovery tests                                                            | D1a, D1b   |
| D3   | Section 7 (`mesh/refine.rs`), refinement tests                                                           | D2         |
| D4   | Sections 2, 8 and 9: switch, quality, tags, mesher tests, comparison with the octree mesher, screenshots | D3         |

## 13. References

- M. Botsch, L. Kobbelt. A remeshing approach to multiresolution modeling. SGP 2004.
- J. R. Shewchuk. Tetrahedral mesh generation by Delaunay refinement. SoCG 1998.
- J. R. Shewchuk. Adaptive precision floating-point arithmetic and fast robust geometric predicates. 1997.
- H. Si. TetGen, a Delaunay-based quality tetrahedral mesh generator. ACM TOMS 2015.
- L. Diazzi, D. Panozzo, A. Vaxman, M. Attene. Constrained Delaunay tetrahedrization: a robust and practical approach. ACM TOG 2023.
- C. Marot, J. Pellerin, J.-F. Remacle. One machine, one minute, three billion tetrahedra. IJNME 2019.
