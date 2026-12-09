# Viewer

The viewer draws the part, the supports, the loads and the results with WebGL 2. The code is in `src/viewer/`. `ViewPort.vue` owns one `Viewer` and calls its `set*` methods when the store changes. The Material step has a second `Viewer` with the `plate` option for the print bed.

## Rendering

| Part              | Code                                                      | Reason                                                                                                                                                                                   |
| ----------------- | --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Shaded surface    | `mesh.vert.glsl`, `mesh.frag.glsl`                        | One pass for the part, the result colours and the print layers.                                                                                                                          |
| Ambient occlusion | `gtao.frag.glsl`, `blur.frag.glsl`, `composite.frag.glsl` | Gives depth to the shape without shadows.                                                                                                                                                |
| Edges, vertices   | `edge.*.glsl`, `vertex.*.glsl`, `impostor-common.glsl`    | Impostors: a ray-capsule or ray-sphere hit on an instanced quad. They have exact depth and a fixed pixel size with no extra geometry. Refer to [0022](../design/0022-edge-impostors.md). |
| Arrows, lines     | `arrow.*.glsl`, `line.*.glsl`                             | The support and load symbols and the mesh lines.                                                                                                                                         |
| Picking           | `pick.frag.glsl`, `pick-impostor.frag.glsl`               | A pass that writes the face, edge or vertex id. The impostors use the same hit test as the visible pass.                                                                                 |

Shaders that read depth or float data (`uDepth`, `uLoadSegments`) declare a `highp` sampler. The default sampler precision in a fragment shader is `lowp`, and mobile GPUs then read the depth with half precision. The ambient occlusion then shows bands along the depth planes.

## Shaded mesh

`meshAt` in `ViewPort.vue` gives the mesh that each step shows:

- Part, Material and Loads: the imported part. The viewer gets no volume mesh.
- Solve: the boundary of the volume mesh, with the mesh lines if the user selects them.
- Results: the result mesh.

A step change sends the new mesh to the GPU and deletes the old buffers. If the mesh has more than `MESH_UPLOAD_SPINNER_TRIANGLES` boundary triangles, the timeline shows a spinner on the current step (`uploadingMesh` in the store). The upload starts after two animation frames, so the spinner is on the screen before the upload. The spinner turns with a CSS transform, so it can continue to turn while the upload stops the main thread. If the step changes during the wait, the viewer sends only the newest mesh.

## Symbols

The support symbols keep a constant size on the screen, so the viewer builds them again when the camera distance changes by more than 15 %. `regionSamples` in `load-region.ts` cuts the region into leaves and then picks at most `cap` samples. The leaves are not smaller than 1/8 of the gap between `cap` samples on the region, so the build time does not increase when the camera comes nearer.

Each support glyph is a set of line segments. The glyph length `L` is 0.16 × the view radius. `x` is along the face, `z` is away from the face, and the face is at `z = 0`. No glyph point goes into the part. `KindIcon.vue` draws the same shapes in the lists, the view labels and the pick dialog.

| Support            | Glyph (units of `L`)                                                                                                                                                                      |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Fixed              | A triangle with its tip at `(0, 0)` and its base from `(-0.2, 0.4)` to `(0.2, 0.4)`. 3 diagonals from `(x, 0.4)` to `(x - 0.1, 0.55)`, `x` = -0.1, 0.05, 0.2                              |
| Resting            | The same triangle on 2 circles with radius 0.1 and centres at `(±0.1, 0.5)`                                                                                                               |
| Resting (can lift) | A half circle with radius 0.25 and centre `(0, 0.25)`. Its apex touches the face. A base line at `z = 0.25` and 3 diagonals from `(x, 0.25)` to `(x - 0.1, 0.4)`, `x` = -0.15, 0.05, 0.25 |
| Contact            | No glyph                                                                                                                                                                                  |

A displacement item has purple arrows with the shape and the rules of the force arrows: one head, a start a small distance off the surface, and a stop before the arrow goes into the part. The arrow length is proportional to the set displacement, compared with the largest displacement item. The forces have a different scale. With **Fixed** other directions, a square of `0.2` × the arrow length is at the tail. The square is parallel to the surface, thus it does not go nearer to the surface than the tail.

The ghost shows the target of each displacement item, moved by the set displacement at true scale. It has no magnification. A face has a light transparent purple fill and a purple line on its boundary. An edge has a purple line. A vertex or a picked point has a small purple dot. The fill has a polygon offset to the camera and the lines have the depth offset of the arrows, so a small displacement does not cause z-fighting. The parts of the ghost that the part hides show faintly. The ghost shows only when the supports and the loads show, in the Supports and loads step and in the Solve step.

A Web Worker (`symbols.worker.ts`) builds the symbols with the functions in `symbols.ts`, so no frame waits for a build. The viewer sends the part mesh to the worker only when the part changes.

- A change of the supports, the loads, the part, the unit or the rotation starts a build at once.
- A zoom (wheel or pinch) starts a build only when the zoom stops for `SYMBOL_ZOOM_DELAY` (200 ms). Each zoom event starts the delay again.
- A zoom cancels a zoom build that is not complete. A zoom does not cancel the other builds.
- Each build has a generation number. The viewer uses only the result of the newest build. While a build runs, the viewer keeps only the newest request and sends it when the worker is free.
- The current symbols stay on the screen until the newest build is complete. Then the viewer replaces all of them at the same time.

## Print layers

All steps after Part show the print layers on the shaded surface as a lighting effect only (normal mapping). The geometry, the picking and the result values do not change. The layer pitch is the line width. `layerOrigin` puts the first layer on the plate. Refer to [0016](../design/0016-print-layers.md).

## Print bed

The plate preview shows the part on a print plate. `plateSize` and `placeOnPlate` in `src/mesh.ts` give the plate size and the part placement. The store keeps the full print rotation, so a turn around the plate axis is kept. `src/orientation.ts` has the rotation helpers. Refer to [0009](../design/0009-print-bed.md) and [0021](../design/0021-print-orientation.md).

## Labels and overlay

`src/viewer/labels.ts` (`layoutLabels`) puts the support and load labels on the screen with no overlap. `overlay.ts` gives the axis gizmo and the bounding box dimensions. `load-region.ts` gives the surface region of a localized load. The labels are HTML buttons above the canvas, so the keyboard and the screen readers can use them in the Supports and loads step.

## Camera

`src/viewer/camera.ts` has the orbit camera and `tweenView` for the animated moves.

## Units

The viewer uses the units of the part file. The app divides the lengths in mm by `UNITS[unit]` (refer to [geometry](geometry.md)).
