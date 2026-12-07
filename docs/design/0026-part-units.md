# Part units in the viewer and the mesher

Status: Done

## 1. Problem

When the user changes the units of the part in the Part step, the print bed in the Material step does not agree with the part. The print layers on the shaded volume are correct, because `setLayers` divides the line width by `UNITS[unit]`.

## 2. Rule

The viewer and the mesher use the file units of the part. Each length that the user gives in mm (plate size, line width, wall thickness, load radius) is divided by `UNITS[unit]` at the point where it goes into the file frame. Each length that the app shows in mm is multiplied by `UNITS[unit]`.

## 3. Known causes

| Place                                              | Value          | Status                                                                                                                                                              |
| -------------------------------------------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `MaterialStep.vue`: `viewer.setPlate`              | Plate size     | Wrong: the size is in mm (`plateCm * 10`) but the part is in file units. The plate does not update when the unit changes.                                           |
| `MaterialStep.vue`: `setLayers`                    | Line width     | Correct                                                                                                                                                             |
| `project.ts`: `meshPart(..., wallThickness)`       | Wall thickness | To check: the value is in mm. The mesher works on the part in file units.                                                                                           |
| `project.ts`: `makeSolveInput(..., wallThickness)` | Wall thickness | To check: the solve input gives the wall thickness in mm, and the material rule of `docs/design/0024-wall-prisms.md` section 2.2 uses a distance in the mesh frame. |

## 4. Wave U1

| Content                                                                                                                                                                                                                                                  | Acceptance                                                                                                                                                                                                                                          |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Find each length in mm that goes into the file frame (viewer, worker, WASM, solve input) and each length in the file frame that the app shows in mm. Fix each wrong one at the place where the value enters the file frame. The plate label stays in cm. | A part in cm and the same part in mm show the same plate relative to the part, the same layers, and the same wall prism height in the mesh (`t` in mm divided by `UNITS[unit]`). One test for each fixed place. The vitest and vue-tsc checks pass. |

## 5. Results

| Length                          | Unit path                                                                                                                    | Status                                                 |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| Plate size                      | `MaterialStep.vue` divides the mm size by `UNITS[unit]`. The viewer uses file units. The label uses the mm size in cm.       | Fixed. The plate updates when the unit changes.        |
| Print layer pitch               | The components divide the mm line width by `UNITS[unit]`. The viewer gets file units.                                        | Correct.                                               |
| Wall thickness, mesh and refine | One computed value in `project.ts` divides the mm thickness by `UNITS[unit]` before the worker and WASM calls.               | Fixed. A unit change clears the layered mesh.          |
| Wall thickness, solve           | `makeSolveInput` keeps mm. Rust divides by `scale` before it makes a mesh. The mesher and its material rule use file units.  | Correct. The solver uses mm for its mesh and geometry. |
| Load radius                     | The store and viewer use file units. `makeSolveInput` multiplies the radius by `UNITS[unit]` for the solver in mm.           | Correct.                                               |
| Simplification size             | The store sends file units to WASM. `PartStep.vue` shows the size in mm.                                                     | Correct.                                               |
| Part dimensions                 | `sizeMm` multiplies the file-frame bounds by `UNITS[unit]`.                                                                  | Correct.                                               |
| Slice plane offset              | The store and viewer use file units. `ResultsStep.vue` multiplies the offset by `UNITS[unit]` for the mm output.             | Correct.                                               |
| Displacement and result points  | Rust returns mm. The store divides vectors and points by `scale` for the viewer. Maximum deformation stays in mm for the UI. | Correct.                                               |
| Support and load graphics       | Glyph, arrow, camera, and highlighted-region lengths use file units.                                                         | Correct.                                               |
