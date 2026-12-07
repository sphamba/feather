# Safety factor and weak point

Status: Done

The Results step shows the minimum safety factor and the location of the highest stress (`docs/design/0001-plan.md` sections 9.1 and 9.2). The solve is linear and isotropic, so this task uses a simple strength check. The anisotropic material model of section 11 replaces it later.

## 1. Strength data

| Item                      | Decision                                                                                                                                                                                       |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| New fields in `FILAMENTS` | `strengthXY` (tensile strength in the layer plane, MPa), `strengthZ` (tensile strength across the layers, MPa), `shearZ` (shear strength of the layer bond, MPa), `source` (the material file) |
| Values                    | `tensile_xy`, `tensile_z` and the shear strength row of the preset table in [docs/reference/materials](../reference/materials/README.md) (100 % infill)                                        |
| Custom material           | The user can change `strengthXY`, `strengthZ` and `shearZ`                                                                                                                                     |

| Preset | `strengthXY` (MPa) | `strengthZ` (MPa) | `shearZ` (MPa) | Source                                                |
| ------ | -----------------: | ----------------: | -------------: | ----------------------------------------------------- |
| PLA    |                 45 |                26 |             14 | [pla.md](../reference/materials/pla.md) section 6     |
| PETG   |                 38 |                25 |             14 | [petg.md](../reference/materials/petg.md) section 6   |
| ABS    |                 31 |                21 |             18 | [abs.md](../reference/materials/abs.md) section 6     |
| Nylon  |                 42 |                22 |             13 | [nylon.md](../reference/materials/nylon.md) section 6 |
| PC     |                 52 |                30 |             16 | [pc.md](../reference/materials/pc.md) section 6       |
| TPU    |                 25 |                 9 |              5 | [tpu.md](../reference/materials/tpu.md) section 6     |

## 2. Failure index

At each node, with the print direction `d` (the "Material & print" step) and the stress tensor `σ`:

| Index         | Equation                                                                                                                 | Meaning             |
| ------------- | ------------------------------------------------------------------------------------------------------------------------ | ------------------- |
| Material      | `FI_m = σ_vM / strengthXY`                                                                                               | The material yields |
| Layers        | `FI_z = √((max(σ_n, 0) / strengthZ)² + (τ / shearZ)²)`, with `σ_n = d·σ·d`, `τ = ‖σd - σ_n d‖` and `shearZ` of section 1 | The layers separate |
| Node          | `FI = max(FI_m, FI_z)`, the cause (material or layers) and the detail of the cause                                       |                     |
| Safety factor | `SF = 1 / max FI`                                                                                                        |                     |

| Cause    | Detail                                                                                                                                                                            | Text                                                       |
| -------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| Layers   | Shear if `τ / shearZ > max(σ_n, 0) / strengthZ`, else pull                                                                                                                        | "layers shear apart", "layers pull apart"                  |
| Material | With the principal stresses `σ1 ≥ σ2 ≥ σ3`: shear if `σ1 > 0 > σ3` and the smaller of `σ1` and `-σ3` is at least half of the larger. Else tension if `σ1 ≥ -σ3`, else compression | "material yields in tension", "in compression", "in shear" |
| Infill   | A node in the core, or a node at the wall to infill interface where the infill index is the larger                                                                                | "infill fails in the core", "infill fails at the walls"    |

The infill strengths, `shearZ` included, are the solid strengths times the infill factor. The result text and the weak point label show the detail.

- [x] `post.rs` keeps the 6 stress components at each node (it has them before the von Mises step). It returns `stressComponents` for all nodes and `surfaceNodes` for the display fields.
- [x] The store computes `FI`, the cause, `minSafetyFactor` and its position from the components. The solve input and the core result have no strength or direction fields.
- [x] A change of the print direction or of the strength computes `FI` again from the kept stress, with no new solve.

## 3. Display proposals

| #   | Proposal                                                                                                                                                                                                                                                                             | Where                                               | Cost   |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------- | ------ |
| A   | Summary card: the safety factor in large text, a colored verdict ("Strong enough" if SF ≥ 2, "Near the limit" if 1 ≤ SF < 2, "Will break" if SF < 1), and the cause ("Material yields" or "Layers separate")                                                                         | Top of `ResultsStep.vue`                            | Small  |
| B   | Marker label: with the "Stress" field, the marker (`setResultMarker`) goes to the point of the minimum safety factor (it can be different from the maximum von Mises point) and gets a label in the viewport with "SF 1.6, 31 MPa". The label stays on the point when the view turns | `viewer.ts`, HTML overlay on `ViewPort.vue`         | Small  |
| C   | "Show" button next to the safety factor: the camera turns and zooms to the weak point, with no change of the zoom if the point is already visible                                                                                                                                    | `camera.ts`                                         | Small  |
| D   | New field "Safety factor" in the "Show" control: green (SF ≥ 2), yellow (1 to 2), red (< 1), with 3 bands. Regions below the limit are clear at once                                                                                                                                 | `result.ts` color map                               | Medium |
| E   | List of the 3 weakest regions: the local minima of SF that are more than 10 % of the bounding box diagonal apart. Each line shows SF, the cause, and a "Show" button                                                                                                                 | Store and `ResultsStep.vue`                         | Medium |
| F   | Hint at a stress peak at a sharp inner edge or at the edge of a fixed face. The value at such a point increases with each refinement. The text: "The highest stress is at a sharp corner. The real value is probably lower. Add a fillet or look at the next weak point."            | Store, from the feature edges and the support faces | Medium |

- [x] This task: A, B and C. D, E and F are later items.

## 4. Tests

- [x] Store test: a bar in tension along `d` gives `FI_z = σ / strengthZ`. The same bar with `d` across the bar gives `FI_z = 0` and `FI = FI_m`.
- [x] Store test: the safety factor and the verdict for SF = 0.5, 1.5 and 3. A change of the print direction changes `FI` without a solve.
- [x] Viewer spec: the "Show" button moves the camera target to the weak point. The marker label shows the safety factor and the stress.

## 6. Layer rule

| Item                      | Decision                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Layer rule                | `FI_z = √((max(σ_n, 0) / strengthZ)² + (τ / shearZ)²)` replaces the linear sum `(max(σ_n, 0) + τ) / strengthZ`. The layers separate when the traction on the layer plane gets to the interface strength. Compression across the layers does not separate them. FDM PLA tests at 0 to 90° agree with this rule ([Yao et al. 2020](https://doi.org/10.1016/j.compositesb.2020.107894)). It is also the usual rule for the start of delamination in composites ([Camanho and Dávila, NASA/TM-2002-211737](https://ntrs.nasa.gov/citations/20020053651)) |
| Interlayer shear strength | `shearZ` of each preset (section 1). A study file with no `shearZ` gets the value of its preset, else `0.64 · strengthZ`: the lowest published ratio (ABS, [Cantrell et al. 2017](https://doi.org/10.1108/RPJ-03-2016-0042))                                                                                                                                                                                                                                                                                                                         |
| 1st principal stress      | Not used. `σ1` does not depend on the print direction, so it cannot predict the measured change of the interlayer strength with the angle. No display field for `σ1`                                                                                                                                                                                                                                                                                                                                                                                 |

- [x] `src/stores/project.ts`: the layer rule in `nodeFailure`, with `shearZ` of the material.
- [x] Tests (`src/stores/project.spec.ts`): a bar in tension along `d` gives `FI_z = σ / strengthZ`. Pure shear `τ` on the layer plane gives `FI_z = τ / shearZ`. A pull of `strengthZ / √2` and a shear of `shearZ / √2` give `FI_z = 1`. Compression across the layers gives `FI_z = τ / shearZ`.

## 7. Waves

| Wave | Content                                        | Files                                                                                                                                                                                                                  | Needs                                                     |
| ---- | ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| SF1  | Sections 1, 2, proposals A, B and C, section 4 | `crates/core/src/fem/post.rs`, `crates/core/src/api.rs`, `src/core.worker.ts`, `src/core.ts`, `src/stores/project.ts`, `src/components/steps/ResultsStep.vue`, `src/components/steps/MaterialStep.vue`, `src/viewer/*` | R2 (it changes `ResultsStep.vue`, the store and `api.rs`) |
| SF2  | Section 6                                      | `src/stores/project.ts`, `src/stores/project.spec.ts`                                                                                                                                                                  | K2 (it changes `nodeFailure`)                             |
| SF3  | Section 8 (proposal D)                         | `src/stores/project.ts`, `src/viewer/result.ts`, `src/viewer/viewer.ts`, `src/viewer/slice.ts`, `src/components/ViewPort.vue`, `src/components/steps/ResultsStep.vue` and their specs                                  | none                                                      |

## 8. Safety factor field

The "Show" control gets the field "Safety factor", next to "Stress" and "Deformation".

| Item      | Decision                                                                                                                                                                                                                                                                                                 |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Value     | The node failure index `FI` of section 2, with the wall and infill rule that `minSafetyFactor` uses now. At a wall node, `FI = max(FI_wall, FI_infill)`. At a core node, `FI = FI_infill`. Each `FI` is the larger of the yield index and the layer index. The displayed safety factor is `SF = 1 / FI`. |
| Nodes     | Keep `FI` for all nodes, not only for the surface nodes, so the slice cap shows the same field. At a slice cut, use the material of the cut cell, as the stress field does.                                                                                                                              |
| Color map | Matplotlib `RdYlGn_r` on `FI`: green at a low `FI` (safe), red at a high `FI`. The stops are the 11 ColorBrewer `RdYlGn` colors in reverse order: `#006837 #1a9850 #66bd63 #a6d96a #d9ef8b #ffffbf #fee08b #fdae61 #f46d43 #d73027 #a50026`.                                                             |
| Range     | Fixed, `FI` from 0 to 1.5. Higher values are red. With 3 bands, the band limits are `SF = 2` and `SF = 1`, the same limits as the verdict of proposal A.                                                                                                                                                 |
| Bands     | When the user selects "Bands" with this field, the default is 3 bands. The other fields keep 10.                                                                                                                                                                                                         |
| Legend    | Labels in safety factor, not in `FI`: `∞` at the left, then `2`, `1` and `0.67` at the right.                                                                                                                                                                                                            |
| Marker    | The weak-point marker and its label, as with the "Stress" field.                                                                                                                                                                                                                                         |
| Solve     | No solve change. A change of the print direction or of the strength updates the field with no new solve.                                                                                                                                                                                                 |

- [ ] Field, color map, bands default and legend.
- [ ] Slice cap with the field, with no value mixing at a wall and infill interface.
- [ ] Tests: the color map end points and middle (`#006837`, `#ffffbf`, `#a50026`), the 3-band limits at `SF = 2` and `SF = 1`, the default of 3 bands, a node value equal to `1 / minSafetyFactor` at the weak point, and a print direction change that changes the field with no solve.

## 9. Weak points

The "Weak points" slider (0 to 5, default 1) in the Results step sets the number `N` of weak points on the stress and safety factor fields. Each point has a marker and a label with the safety factor and the cause.

- The first point is the node with the highest `FI`. Each next point is the node with the highest `FI` that is more than 10 % of the bounding box diagonal from all the points before it. The convergence study uses the same distance for `moved`.
- `N = 0` hides all the markers.
- Each label floats out of the part with a line and a dot to its point, as the load and support labels in the Loads step. The labels do not overlap each other, the legend or the pick panel. A label is dim when its point is behind the part.
- A change of the print direction or of a strength moves the points, with no new solve.
