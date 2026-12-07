# Print direction on a print plate

Status: Done

In the "Material & print" step, a small 3D scene replaces the list of the 6 axes. It shows the part on a print plate. The user clicks a face of the part, and the part turns so that this face is on the plate. The print direction is then the direction from the plate to the nozzle (`docs/design/0001-plan.md` section 6.2).

## 1. Print direction

| Item                            | Decision                                                                                                                                                                                    |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Value in the store              | `printDirection: [number, number, number]`, a unit vector in the part frame (`docs/design/0001-plan.md` section 3). It replaces `direction` (`'+Z'`, ...) and `DIRECTIONS`                  |
| Click on a face                 | `printDirection = -n`, with `n` the outward unit normal of the face. For a curved face, `n` is the area-weighted mean of the triangle normals (from `faceSamples`)                          |
| Curved face with no mean normal | If `‖Σ A n‖ < 0.5 Σ A` (for example a full cylinder), the face cannot go on the plate. The hover shows the text "This face is not flat enough to go on the plate." and a click does nothing |
| Default                         | When a part is loaded: the usage -Z (the bottom in use) goes on the plate, so `printDirection = usageToPart([0, 0, 1], axes)`                                                               |
| Change of the usage axes        | `printDirection` does not change (it is in the part frame)                                                                                                                                  |
| Users of the value              | The safety factor (`docs/design/0008-safety.md`) uses `printDirection` with no conversion                                                                                                   |
| Summary of the step             | "Face down: face 3" or "Printed with usage +Z up" when the direction is one of the 6 usage axes                                                                                             |

## 2. Scene

| Item     | Decision                                                                                                                                                                                                                                                                                                                                                                       |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Place    | In the "Print direction" field of `MaterialStep.vue`, a canvas of the panel width and 220 px high                                                                                                                                                                                                                                                                              |
| Renderer | A second `Viewer` with the option `{ plate: true }`: faces only (no edges or vertices to pick), no supports, loads or results. Ambient occlusion stays on. Upgrade if two WebGL contexts are too slow: draw the plate scene in the main viewport while this step is open                                                                                                       |
| Part     | The shaded part, turned with the smallest rotation that takes `printDirection` to the plate normal (+Z of the scene). Then moved so that its lowest point touches the plate (z = 0), centered on the plate in X and Y. Do the rotation on a copy of the positions and normals in TS (no model matrix in the shaders). The face ids do not change, so the picking stays correct |
| Hover    | The face under the pointer gets the hover tint, as in the "Supports & loads" step                                                                                                                                                                                                                                                                                              |
| Click    | Sets `printDirection` (section 1). The part turns to the new position with an animation of 300 ms (no animation if the user asks for reduced motion)                                                                                                                                                                                                                           |
| Camera   | Fixed 3/4 view from above that shows the full plate. The user can turn the view and zoom, as in the main viewer. Double click or double tap on the part: the view moves that point to the center in a short animation, with no change of the zoom and the view direction. Double click or double tap on the bed or the background: back to the fixed view in a short animation |

## 3. Plate

| Item    | Decision                                                                                                                                                                                                                                             |
| ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Size    | A square with side `s` from the series 20, 50, 100, 200, 500, 1 000 cm (1, 2, 5 steps). `s` is the smallest value that is not less than the bounding box diagonal of the part in mm (with the unit of the part). Above 1 000 cm, continue the series |
| Shape   | A dark plate (`#1d2126`), thin (1 % of `s`), with rounded corners (radius 3 % of `s`) and a light bevel on the top edge                                                                                                                              |
| Lines   | White lines with 25 % opacity: a border inset by 4 % of `s`, a grid with 10 cells for each side, and a cross at the center with 60 % opacity                                                                                                         |
| Label   | The size, for example "20 × 20 cm", in white in the front-left corner of the plate (a texture made with a 2D canvas)                                                                                                                                 |
| Shading | The plate gets light and ambient occlusion like the part, so the part has a contact shadow on the plate                                                                                                                                              |

## 4. Implementation

- [x] `src/mesh.ts`: `plateSize(diagonalMm) -> cm`, `meanNormal(mesh, face) -> { normal, flat }`, `placeOnPlate(mesh, direction) -> PartMesh` (rotated, moved copy). Tests in `src/mesh.spec.ts`.
- [x] `src/viewer/viewer.ts`: option `{ plate: true }`, `setPlate(sizeMm)`, the plate mesh, the lines and the label. Shaders: reuse `mesh.*` and `line.*`.
- [x] `src/components/steps/MaterialStep.vue`: remove the `SegmentedControl` of the directions. Add the canvas, the hover text and the size label.
- [x] `src/stores/project.ts`: `printDirection`, the default on load, the summary. Remove `direction` and `DIRECTIONS`. Update the users (solve input, safety factor).
- [x] `docs/design/0001-plan.md` section 6.2: tick "click the face that touches the print bed" and "small preview of the part on a print bed". Remove the line of the 6 axes.

## 5. Tests

- [x] `plateSize`: 150 mm gives 20 cm, 200 mm gives 20 cm, 201 mm gives 50 cm, 4 m gives 500 cm. A part in inches uses the diagonal in mm.
- [x] `placeOnPlate`: on a cube, each face gives a mesh with this face at z = 0 and its normal along -Z. On the bracket, the lowest point is at z = 0 and the face ids are the same.
- [x] `meanNormal`: a flat face gives `flat = true`. The side face of a cylinder gives `flat = false`.
- [x] Store: a click on a face sets `printDirection = -n`. The default on load is the usage +Z. A change of the usage axes does not change `printDirection`.

## 6. Wave

| Wave | Content         | Files                                                                                                                                                                                                         | Needs                                                                 |
| ---- | --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| P1   | Sections 1 to 5 | `src/mesh.ts`, `src/mesh.spec.ts`, `src/viewer/viewer.ts`, `src/viewer/shaders/*`, `src/components/steps/MaterialStep.vue`, `src/stores/project.ts`, `src/stores/project.spec.ts`, `docs/design/0001-plan.md` | SF1 and R3 (they change the store, `MaterialStep.vue` and the viewer) |
