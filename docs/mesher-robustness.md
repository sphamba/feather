# Robust layered meshing

## 1. Targets

These targets apply to the six app examples in `assets/` at `Params::default()` and wall thickness `t = 1.2 mm`.

| Target | Rule                                                                                                                                                                                                                                                    |
| ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Wall   | The wall volume (prisms, pyramids and all tets that the solve treats as wall) is within 5 % of the reference wall volume. The reference is the volume of the points in the part that are nearer than `t` to the surface. Any element type is permitted. |
| Time   | `layered_mesh` takes at most 2 times the time of `mesh` (tets only, no wall) for the same part.                                                                                                                                                         |
| Result | No error, no loop. The mesh passes the current validity checks.                                                                                                                                                                                         |

Each fix wave (F1 to F11) can fail the targets alone. The combined wave C1 must satisfy all the targets.

## 2. Baseline (before the fixes)

| Example    | Size (mm)      | Mesh time | Layered time | Wall error | Prisms | Pyramids |
| ---------- | -------------- | --------- | ------------ | ---------- | ------ | -------- |
| teardrop   | 50 × 65 × 25   | 0.072 s   | 115 s        | 83.09 %    | 0      | 0        |
| bracket    | 150 × 20 × 150 | 1.528 s   | 5.4 s        | 6.83 %     | 2177   | 971      |
| cube       | 20 × 20 × 20   | 0.012 s   | 0.04 s       | 0.14 %     | 126    | 0        |
| cylinder   | 20 × 20 × 10   | 0.077 s   | 0.10 s       | 0.34 %     | 190    | 0        |
| thin_plate | 20 × 20 × 1    | 0.138 s   | 0.49 s       | 0.10 %     | 0      | 0        |
| wedge      | 1.75 × 20 × 20 | 0.022 s   | 0.03 s       | 3.39 %     | 0      | 8        |

The thin plate and the wedge are thinner than `2t`. Thus all their volume is wall.

## 3. Wave M0: measurement

| Content                                                                                                                                                                                                                                                                                      | Acceptance                                                                                                                                                                                               |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A release test `app_assets_targets` in `crates/core/tests/layer.rs`. For each example, it measures the `mesh` time, the `layered_mesh` time, the wall volume and the reference wall volume (sampling with the BVH distance, error less than 1 %). It prints one table line for each example. | The test prints the table. It asserts only "no error". A switch (environment variable `FEATHER_TARGETS=1`) makes it assert the two targets. The doc section 2 gets the `mesh` times and the wall errors. |

## 4. Fix waves

Each wave starts from dev after M0, in its own worktree. Each wave reports the M0 table before and after its change. Each wave keeps the current tests green (layer, walls, solver accuracy: plate error, cylinder stress ratio, bracket iterations).

| Wave | Step    | Content                                                                                                                                                                                 | Acceptance                                                                                  |
| ---- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| F1   | Size    | Limit the surface size and the size near the surface to a multiple of `t` (find the smallest multiple that keeps the walls). Measure first why vertices collapse with the default size. | Fewer collapsed vertices on the teardrop. Report the multiple and the cause.                |
| F2   | Remesh  | Measure the shape of the inner wall triangles. Smooth the inner vertices on their tangent plane (offset distance stays `t`) when it makes the shape better.                             | The minimum inner triangle quality increases. Fewer core retries.                           |
| F3   | Offset  | Smooth the offset directions near feature edges and corners before the miter check.                                                                                                     | Fewer miter collapses on the bracket and the teardrop.                                      |
| F4   | Offset  | More than one offset direction at feature vertices: a fan of prisms or tets at sharp corners, so the corner keeps its wall.                                                             | Walls stay at the cube corners and the bracket corners. Wall volume error less than before. |
| F5   | Core    | Before the core, test all inner edges for the empty diametral ball. Fix all the failing positions in one batch with the current repairs.                                                | Fewer full core runs (report the count) on the teardrop and the bracket.                    |
| F6   | Core    | Permit points on the inner boundary during recovery. The prism column at that point changes into layer tets that match the new point. The wall thickness stays `t`.                     | No outer split and no collapse caused by a recovery failure. Teardrop with prisms.          |
| F7   | Core    | During the retries, run only the boundary recovery. Run the quality refinement once, at the end.                                                                                        | Teardrop time less than half of the baseline.                                               |
| F8   | Repairs | Remove phase 2 of `build_layer_retry`.                                                                                                                                                  | Same results with less time on the examples where phase 2 runs.                             |
| F9   | Repairs | Phase 3 collapses a ring around the fault that grows at each try (1, 2, 4 rings), not one vertex.                                                                                       | Teardrop time less than 20 s.                                                               |
| F10  | Repairs | A global limit on the retries, from the `mesh` time of the same part. At the limit, use the full-collapse path.                                                                         | No example takes more than its limit.                                                       |
| F11  | Repairs | Flip and split only the outer edges that touch the missing entities.                                                                                                                    | Fewer changed positions for each repair. Same or better wall volume.                        |
| F12  | Finish  | Check pyramids with the PYRA13 Jacobian determinant at the quadrature points, not as 2 tets.                                                                                            | Fewer pyramids rejected. Solver accuracy tests stay green.                                  |

## 5. Wave C1: combination

| Content                                                                                                                                                         | Acceptance                                                                                        |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Combine the fix waves that improve the targets. Drop a wave that gives no improvement when combined. Turn on the assertions of `app_assets_targets` by default. | `app_assets_targets` passes with the assertions. All Rust tests, clippy, vitest and vue-tsc pass. |
