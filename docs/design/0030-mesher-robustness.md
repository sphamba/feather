# Robust layered meshing

Status: Done

## 1. Targets

These targets apply to the six app examples in `assets/` at `Params::default()` and wall thickness `t = 1.2 mm`.

| Target | Rule                                                                                                                                                                                                                                                                                                                                                                                                                          |
| ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Wall   | The wall volume (prisms, pyramids and all tets that the solve treats as wall) is within 5 % of the reference wall volume. The reference is the volume of the points in the part that are nearer than `t` to the surface. Any element type is permitted.                                                                                                                                                                       |
| Time   | `layered_mesh` takes at most 2.5 times the time of `mesh` (tets only, no wall) for the same part. With `follow_curvature` off, the tet-only mesh is coarser than the wall size `sqrt(R t)`, so the time with the option on is also a valid limit. Where a thin infill section (thinner than `0.4 t`) sets the size of the layered mesh, the tet-only mesh does not resolve it. There, the limit applies to the time per cell. |
| Result | No error, no loop. The mesh passes the current validity checks.                                                                                                                                                                                                                                                                                                                                                               |

Each fix wave (F1 to F11) can fail the targets alone. The combined wave C1 must satisfy all the targets.

## 2. Baseline (before the fixes)

| Example    | Size (mm)      | Mesh time | Layered time | Wall error | Prisms | Pyramids |
| ---------- | -------------- | --------- | ------------ | ---------- | ------ | -------- |
| teardrop   | 50 × 65 × 25   | 0.072 s   | 115 s        | 83.09 %    | 0      | 0        |
| bracket    | 150 × 20 × 150 | 1.528 s   | 5.4 s        | 6.83 %     | 2 177  | 971      |
| cube       | 20 × 20 × 20   | 0.012 s   | 0.04 s       | 0.14 %     | 126    | 0        |
| cylinder   | 20 × 20 × 10   | 0.077 s   | 0.10 s       | 0.34 %     | 190    | 0        |
| thin_plate | 20 × 20 × 1    | 0.138 s   | 0.49 s       | 0.10 %     | 0      | 0        |
| wedge      | 1.75 × 20 × 20 | 0.022 s   | 0.03 s       | 3.39 %     | 0      | 8        |

The thin plate and the wedge are thinner than `2t`. Thus all their volume is wall.

## 3. Wave M0: measurement

| Content                                                                                                                                                                                                                                                                                                                                                                                                                                 | Acceptance                                                                                                          |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| A release test `app_assets_targets` in `crates/core/tests/layer.rs`. For each example, it measures the `mesh` time, the `layered_mesh` time, the wall volume and the reference wall volume (sampling with the BVH distance, error less than 1 %). It runs `mesh` and `layered_mesh` one after the other, at least 3 times and for at least 2 s in total, and keeps the minimum time of each. It prints one table line for each example. | The test prints the table and asserts the two targets. The doc section 2 gets the `mesh` times and the wall errors. |

## 4. Fix waves

Each wave starts from dev after M0, in its own worktree. Each wave reports the M0 table before and after its change. Each wave keeps the current tests green (layer, walls, solver accuracy: plate error, cylinder stress ratio, bracket iterations).

| Wave | Step    | Content                                                                                                                                                                                                    | Acceptance                                                                                  |
| ---- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| F1   | Size    | Limit the surface size and the size near the surface to a multiple of `t` (find the smallest multiple that keeps the walls). Measure first why vertices collapse with the default size.                    | Fewer collapsed vertices on the teardrop. Report the multiple and the cause.                |
| F2   | Remesh  | Measure the shape of the inner wall triangles. Smooth the inner vertices on their tangent plane (offset distance stays `t`) when it makes the shape better.                                                | The minimum inner triangle quality increases. Fewer core retries.                           |
| F3   | Offset  | Smooth the offset directions near feature edges and corners before the miter check.                                                                                                                        | Fewer miter collapses on the bracket and the teardrop.                                      |
| F4   | Offset  | More than one offset direction at feature vertices: a fan of prisms or tets at sharp corners, so the corner keeps its wall.                                                                                | Walls stay at the cube corners and the bracket corners. Wall volume error less than before. |
| F5   | Core    | Before the core, test all inner edges for the empty diametral ball. Fix all the failing positions in one batch with the current repairs.                                                                   | Fewer full core runs (report the count) on the teardrop and the bracket.                    |
| F6   | Core    | Permit points on the inner boundary during recovery. The prism column at that point changes into layer tets that match the new point. The wall thickness stays `t`.                                        | No outer split and no collapse caused by a recovery failure. Teardrop with prisms.          |
| F7   | Core    | During the retries, run only the boundary recovery. Run the quality refinement once, at the end.                                                                                                           | Teardrop time less than half of the baseline.                                               |
| F8   | Repairs | Remove phase 2 of `build_layer_retry`.                                                                                                                                                                     | Same results with less time on the examples where phase 2 runs.                             |
| F9   | Repairs | Phase 3 collapses a ring around the fault that grows at each try (1, 2, 4 rings), not one vertex.                                                                                                          | Teardrop time less than 20 s.                                                               |
| F10  | Repairs | A global limit on the retries, from the `mesh` time of the same part. At the limit, use the full-collapse path.                                                                                            | No example takes more than its limit.                                                       |
| F11  | Repairs | Flip and split only the outer edges that touch the missing entities.                                                                                                                                       | Fewer changed positions for each repair. Same or better wall volume.                        |
| F12  | Finish  | Check pyramids with the PYRA13 Jacobian determinant at the quadrature points, not as 2 tets.                                                                                                               | Fewer pyramids rejected. Solver accuracy tests stay green.                                  |
| T1   | Time    | Reuse the result of a repeated attempt. Skip the size queries that cannot change the size. Make the BVH closest query faster. Use the full collapse directly when a bounding-box extent is less than `2t`. | Same results with less time.                                                                |

## 5. Wave C1: combination

| Content                                                                                                                                                         | Acceptance                                                                                        |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Combine the fix waves that improve the targets. Drop a wave that gives no improvement when combined. Turn on the assertions of `app_assets_targets` by default. | `app_assets_targets` passes with the assertions. All Rust tests, clippy, vitest and vue-tsc pass. |

## 6. Results

Release build, minimum time of the interleaved runs, three runs of `app_assets_targets`.

| Example    | Mesh time | Layered time | Ratio (3 runs)      | Wall error | Prisms | Pyramids |
| ---------- | --------- | ------------ | ------------------- | ---------- | ------ | -------- |
| teardrop   | 0.059 s   | 0.101 s      | 1.719, 1.718, 1.713 | 0.22 %     | 346    | 0        |
| bracket    | 1.16 s    | 2.16-2.18 s  | 1.871, 1.877, 1.867 | 4.62 %     | 2 649  | 1 007    |
| cube       | 0.011 s   | 0.021 s      | 1.899, 1.892, 1.890 | 0.14 %     | 126    | 0        |
| cylinder   | 0.068 s   | 0.089 s      | 1.324, 1.324, 1.320 | 0.33 %     | 240    | 0        |
| thin_plate | 0.122 s   | 0.133 s      | 1.093, 1.094, 1.102 | 0.10 %     | 0      | 0        |
| wedge      | 0.021 s   | 0.018 s      | 0.854, 0.858, 0.854 | 3.39 %     | 0      | 8        |

All examples satisfy the targets of section 1.

| Wave | Result  | Reason                                                                                                                                                                                                                                                                                   |
| ---- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1   | Merged  | The surface size is limited to the square root of the curvature radius times `t`. The teardrop keeps its wall.                                                                                                                                                                           |
| F2   | Dropped | The teardrop core runs decrease from 17 to 1, but the bracket core runs increase from 15 to 35 and the bracket time increases from 5.6 s to 19 s.                                                                                                                                        |
| F3   | Dropped | The miter collapses do not decrease. The variant at all features fails the narrow-slot test.                                                                                                                                                                                             |
| F4   | Dropped | Only 27 % of the bracket wall deficit is at feature edges and corners (73 % is on smooth faces). The gain is too small for the change.                                                                                                                                                   |
| F5   | Dropped | The splits do not converge and other tests fail.                                                                                                                                                                                                                                         |
| F6   | Dropped | On the bracket, the Steiner path almost never applies. The wall error is not better than with F1 and F11, and the time increases.                                                                                                                                                        |
| F7   | Dropped | A failed core run stops before the refinement. Thus there is no gain.                                                                                                                                                                                                                    |
| F8   | Dropped | The narrow-slot test needs phase 2 (246 retries). No example uses phase 2 with success.                                                                                                                                                                                                  |
| F9   | Merged  | Phase 3 collapses a ring around the fault that grows at each try.                                                                                                                                                                                                                        |
| F10  | Dropped | No example gets to the limit (9 to 17 core runs). The narrow slot needs 639 core runs. The phase limits stop the loops.                                                                                                                                                                  |
| F11  | Merged  | The repairs change only the outer entities near each recovery fault. The second pass uses the global repair.                                                                                                                                                                             |
| F12  | Dropped | The current check rejects 0 pyramids. The quadrature check rejects 14 pyramids on the bracket and fails the narrow-slot test.                                                                                                                                                            |
| T1   | Merged  | Less time with the same results.                                                                                                                                                                                                                                                         |
| C1   | Merged  | The size function of the layer surface remesh keeps its values for repeated points. The prism Jacobian uses shape derivatives that are calculated one time. The boundary faces are found with a sort, not with a map. Same results with less time. The targets test asserts the targets. |

## 7. Outer surface feature separation

`layered_mesh` separates the features on the outer surface before it builds the wall layer. It uses the rules and the insertion order of the tet-only feature separation. If a surface edge connects two features that do not share a face, the mesher splits the edge at a point on the correct face or feature edge. It continues until no conflict remains or until `max_refine_points` insertions. Then local edge flips make the triangles around the new face nodes Delaunay again. The wall-layer repairs do not flip an outer edge if the new edge connects two such features. After a node collapse, these repairs flip only the diagonal of a flat quadrilateral with its four nodes on one circle. The core mesh can select either diagonal of such a quadrilateral. The mesher does not separate the wall-core interface or the core. If the wall layer cannot be built on the separated surface, the mesher builds it on the initial surface and shows a warning.
