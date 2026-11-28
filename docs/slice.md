# Slice of the results

The Results step can cut the part with a plane, to show the stress and the deformation inside the part (`PLAN.md` section 9.1). The user moves the plane in the 3D view and can swap the side that stays visible.

## 1. Display

| Item          | Decision                                                                                                                                                                                                                                                                    |
| ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Switch        | A "Slice" toggle in the Results step. Off by default. When it is on, the controls below show                                                                                                                                                                                |
| Plane normal  | A segmented control X, Y, Z (the usage frame). Default: X. Ceiling: no free normal. Upgrade: a rotate handle on the plane                                                                                                                                                   |
| Plane offset  | Default: the center of the bounding box. A range input from the minimum to the maximum of the box along the normal, for the keyboard and for accessibility                                                                                                                  |
| Swap side     | A "Swap side" button flips the normal. The part on the other side shows                                                                                                                                                                                                     |
| Plane symbol  | A transparent quad (15 % opacity) with a border, a little larger than the section of the bounding box, at the plane. It is drawn after the part, with the depth test, so it shows where the cut is                                                                          |
| Drag          | A pointer down on the plane border or on the cap starts a drag. The pointer ray is projected on the normal line through the plane center, and the offset follows the pointer. The camera does not turn while the drag is active. The cursor changes on hover over the plane |
| Surface       | The fragment shader of the part discards the fragments on the hidden side. The test uses the undeformed position (a new vertex attribute or the position before the displacement), so the cut follows the material when the scale changes                                   |
| Cap           | The section of the volume mesh is drawn as a cap with the same color map, bands and field as the surface. The cap shows the inside values (walls, infill and solid regions)                                                                                                 |
| Other symbols | The markers, the open face lines and the labels stay visible. The marker of a weak point on the hidden side shows with the x-ray display of `docs/supports-loads.md` section 1                                                                                              |

## 2. Cap

| Item        | Decision                                                                                                                                                                                                                                                                                                          |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Function    | `sliceCap(positions, tets, values, displacement, origin, normal, scale)` in a new file `src/viewer/slice.ts`. Pure function, no WebGL                                                                                                                                                                             |
| Cut         | For each tet, the 4 corner nodes. The signed distance of each corner gives 0, 1 (a triangle) or 2 (a quad, 2 triangles) cut polygons. The cut points and their values are linear interpolations along the cut tet edges. Ceiling: the midside nodes are not used. Upgrade: subdivide the TET10 into 8 linear tets |
| Values      | Von Mises from `stressComponents` at all the nodes (the same equation as `nodeFailure`), or the magnitude of `volumeDisplacement` for the "Deformation" field                                                                                                                                                     |
| Deformation | The cut is in the undeformed shape. Each cap vertex moves by the interpolated `volumeDisplacement` × the deformation scale, so the cap fits the deformed surface                                                                                                                                                  |
| Update      | The cap is computed again when the plane, the field, the scale or the result changes. During a drag, once for each animation frame. If one update takes more than 30 ms, the cap updates only at the end of the drag                                                                                              |
| Frame       | The plane is in the usage frame. `usageToPart` (the rotation of the orientation task) gives the normal and the origin in the part frame                                                                                                                                                                           |

## 3. Tasks

- [ ] `src/viewer/slice.ts`: `sliceCap` and `dragOffset` (the pointer ray to the plane offset).
- [ ] `src/viewer/viewer.ts` and `src/viewer/shaders/mesh.*.glsl`: the clip uniforms (`uClip`, a plane in the part frame, and a flag), the cap buffers, the plane symbol, the drag and the hover state.
- [ ] `src/stores/project.ts`: `slice: { on, axis, offset, flip }`. It resets when a new result has a different bounding box.
- [ ] `src/components/steps/ResultsStep.vue` and `src/components/ViewPort.vue`: the controls and the link to the viewer.

## 4. Tests

- [ ] `slice.spec.ts`: one tet cut through 1 corner and 3 edges gives 1 triangle with the correct area and values. A cut through 4 edges gives a quad (2 triangles). A plane that misses the tet gives no triangle. The flip does not change the cap. The cap vertices move by the interpolated displacement × the scale.
- [ ] `slice.spec.ts`: `dragOffset` gives the offset of the point on the normal line nearest to the pointer ray, clamped to the box.
- [ ] Viewer spec: with the slice on, the clip uniform has the plane, and "Swap side" flips its sign.

## 5. Waves

| Wave | Content         | Files                                                                                                                                                                                             | Needs                                                                                                                        |
| ---- | --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| C1   | Sections 1 to 4 | `src/viewer/slice.ts`, `src/viewer/slice.spec.ts`, `src/viewer/viewer.ts`, `src/viewer/shaders/*`, `src/stores/project.ts`, `src/components/ViewPort.vue`, `src/components/steps/ResultsStep.vue` | The orientation task (the rotation and the model matrix) and L1 of `docs/supports-loads.md` (the x-ray display, `viewer.ts`) |
