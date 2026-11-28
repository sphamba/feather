# Safety factor and weak point

The Results step shows the minimum safety factor and the location of the highest stress (`PLAN.md` sections 9.1 and 9.2). The solve is linear and isotropic, so this task uses a simple strength check. The anisotropic material model of section 11 replaces it later.

## 1. Strength data

| Item                      | Decision                                                                                                                                                                                 |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| New fields in `FILAMENTS` | `strengthXY` (tensile yield strength in the layer plane, MPa), `strengthZ` (tensile strength across the layers, MPa), `source` (the data sheet)                                          |
| Values                    | From the manufacturer data sheets (Prusament, Bambu Lab, Polymaker). If a data sheet gives no Z value, use a value from a published test and give it as the source. Do not guess a value |
| Custom material           | The user can change `strengthXY` and `strengthZ`                                                                                                                                         |

| Preset | `strengthXY` (MPa) | `strengthZ` (MPa) | Source                                                                                                                                                                                           |
| ------ | -----------------: | ----------------: | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| PLA    |                 51 |                17 | [Prusament PLA TDS v1.1](https://prusament.com/wp-content/uploads/2022/10/PLA_Prusament_TDS_2021_10_EN.pdf), horizontal tensile yield and interlayer adhesion                                    |
| PETG   |                 47 |                18 | [Prusament PETG TDS v1.1](https://prusament.com/wp-content/uploads/2022/10/PETG_Prusament_TDS_2021_10_EN.pdf), horizontal tensile yield and interlayer adhesion                                  |
| ABS    |                 33 |                28 | [Bambu Lab ABS TDS v3.0](https://wiki.bambulab.com/filament-acc/abs-asa-pc/bambu_abs_technical_data_sheet_v3.pdf), X-Y and Z tensile strength                                                    |
| Nylon  |                 78 |              45.8 | [Polymaker PolyMide CoPA TDS v5.4](https://wiki.polymaker.com/polymaker-products/more-about-our-products/documents/technical-data-sheets/nylon/polymide-tm-copa), dry X-Y and Z tensile strength |
| PC     |              53.44 |             41.43 | [Polymaker PolyMax PC TDS v5.5](https://wiki.polymaker.com/polymaker-products/more-about-our-products/documents/technical-data-sheets/polycarbonate/polymax-tm-pc), X-Y and Z tensile strength   |
| TPU    |               29.6 |              23.2 | [Bambu Lab TPU 95A TDS v2.0](https://3dstore.ch/shop/ProdukteDetails/Bambu_TPU_95A_Technical_Data_Sheet.pdf), dry X-Y and Z tensile strength                                                     |

The Prusament vertical XZ specimens are in-plane specimens. Their interlayer adhesion values give the Z strength. ABS, Nylon, PC and TPU sheets report tensile strength, not a separate yield value.

## 2. Failure index

At each node, with the print direction `d` (the "Material & print" step) and the stress tensor `σ`:

| Index         | Equation                                                                                                         | Meaning             |
| ------------- | ---------------------------------------------------------------------------------------------------------------- | ------------------- |
| Material      | `FI_m = σ_vM / strengthXY`                                                                                       | The material yields |
| Layers        | `FI_z = √((max(σ_n, 0) / strengthZ)² + (τ / strengthZ)²)`, with `σ_n = d·σ·d` and `τ = ‖σd - σ_n d‖` (section 6) | The layers separate |
| Node          | `FI = max(FI_m, FI_z)`, and the cause (material or layers)                                                       |                     |
| Safety factor | `SF = 1 / max FI`                                                                                                |                     |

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

## 6. Layer rule and principal stress

| Item                      | Decision                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Layer rule                | The quadratic traction rule of section 2 replaces the linear sum `(max(σ_n, 0) + τ) / strengthZ`. The layers separate when the traction on the layer plane gets to the interface strength: the normal pull `σ_n` (only in tension) and the shear `τ` together. This is the usual rule for the start of delamination ([Camanho and Dávila, NASA/TM-2002-211737](https://ntrs.nasa.gov/citations/20020053651), section on the onset of delamination). Compression across the layers does not separate them |
| Interlayer shear strength | `strengthZ` also for the shear. Ceiling: the data sheets give no interlayer shear strength. Upgrade: a `shearZ` field when a data sheet or a published test gives a value                                                                                                                                                                                                                                                                                                                                |
| Why not σ1 alone          | `σ1` is the largest `σ_n` over all directions, so `max(σ1, 0) / strengthZ` is an upper limit of the pull term. It does not depend on the print direction, so it cannot show which print direction is better. `σ1` is a display field (next row), not the layer rule                                                                                                                                                                                                                                      |
| 1st principal stress      | `σ1` at each node: the largest eigenvalue of the stress tensor (closed form for a symmetric 3 × 3 matrix, in the store from `stressComponents`). The result gets `maxPrincipal` and `maxPrincipalAt`                                                                                                                                                                                                                                                                                                     |
| "Show" control            | 3 options: "Von Mises", "1st principal", "Deformation". The legend title: "Von Mises stress (MPa)", "1st principal stress (MPa)". The color scale of `σ1` goes from 0 to `maxPrincipal`. Compression (`σ1 < 0`) gets the lowest color. Ceiling: no separate color for compression. Upgrade: a diverging color map                                                                                                                                                                                        |
| Marker                    | "Von Mises" and "1st principal": the point of the minimum safety factor with its label (section 3, B). "Deformation": the point of the maximum deformation                                                                                                                                                                                                                                                                                                                                               |
| Stats                     | A row "Maximum 1st principal" in MPa, below "Maximum von Mises"                                                                                                                                                                                                                                                                                                                                                                                                                                          |

- [ ] `src/stores/project.ts`: the quadratic layer rule in `nodeFailure`. `principalStress(components, node)`. The field `principal` in `ResultFields` (one value for each surface node, as `stress`). `maxPrincipal`, `maxPrincipalAt`.
- [ ] `src/viewer/result.ts`: `ResultField` gets `'principal'`. The color map of `'principal'` is the same as `'stress'`.
- [ ] `src/components/steps/ResultsStep.vue`, `src/components/ViewPort.vue`: the 3 options, the legend title, the maximum, the marker, the stats row.
- [ ] Tests (`src/stores/project.spec.ts`, `src/viewer/result.spec.ts`): `principalStress` of a diagonal tensor, of pure shear `τ` (gives `τ`) and of a rotated uniaxial tension `σ` (gives `σ`). A bar in tension along `d` gives `FI_z = σ / strengthZ`. Pure shear `τ` on the layer plane gives `FI_z = τ / strengthZ`. Pull and shear equal to `strengthZ / √2` each give `FI_z = 1`. Compression across the layers gives `FI_z = τ / strengthZ`. The "1st principal" option sends `fields.principal` to the viewer with `maxPrincipal`.

## 7. Waves

| Wave | Content                                        | Files                                                                                                                                                                                                                  | Needs                                                               |
| ---- | ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| SF1  | Sections 1, 2, proposals A, B and C, section 4 | `crates/core/src/fem/post.rs`, `crates/core/src/api.rs`, `src/core.worker.ts`, `src/core.ts`, `src/stores/project.ts`, `src/components/steps/ResultsStep.vue`, `src/components/steps/MaterialStep.vue`, `src/viewer/*` | R2 (it changes `ResultsStep.vue`, the store and `api.rs`)           |
| SF2  | Section 6                                      | `src/stores/project.ts`, `src/stores/project.spec.ts`, `src/viewer/result.ts`, `src/viewer/result.spec.ts`, `src/components/steps/ResultsStep.vue`, `src/components/ViewPort.vue`                                      | P1 (it changes the store and the safety watch). K2 starts after SF2 |
