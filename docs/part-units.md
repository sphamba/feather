# Part units in the viewer and the mesher

## 1. Problem

When the user changes the units of the part in the Part step, the print bed in the Material step does not agree with the part. The print layers on the shaded volume are correct, because `setLayers` divides the line width by `UNITS[unit]`.

## 2. Rule

The viewer and the mesher use the file units of the part. Each length that the user gives in mm (plate size, line width, wall thickness, load radius) is divided by `UNITS[unit]` at the point where it goes into the file frame. Each length that the app shows in mm is multiplied by `UNITS[unit]`.

## 3. Known causes

| Place                                              | Value          | Status                                                                                                                                                  |
| -------------------------------------------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `MaterialStep.vue`: `viewer.setPlate`              | Plate size     | Wrong: the size is in mm (`plateCm * 10`) but the part is in file units. The plate does not update when the unit changes.                               |
| `MaterialStep.vue`: `setLayers`                    | Line width     | Correct                                                                                                                                                 |
| `project.ts`: `meshPart(..., wallThickness)`       | Wall thickness | To check: the value is in mm. The mesher works on the part in file units.                                                                               |
| `project.ts`: `makeSolveInput(..., wallThickness)` | Wall thickness | To check: the solve input gives the wall thickness in mm, and the material rule of `docs/wall-prisms.md` section 2.2 uses a distance in the mesh frame. |

## 4. Wave U1

| Content                                                                                                                                                                                                                                                  | Acceptance                                                                                                                                                                                                                                          |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Find each length in mm that goes into the file frame (viewer, worker, WASM, solve input) and each length in the file frame that the app shows in mm. Fix each wrong one at the place where the value enters the file frame. The plate label stays in cm. | A part in cm and the same part in mm show the same plate relative to the part, the same layers, and the same wall prism height in the mesh (`t` in mm divided by `UNITS[unit]`). One test for each fixed place. The vitest and vue-tsc checks pass. |

## 5. Results

No results yet.
