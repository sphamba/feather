# Viewer

The viewer draws the part, the supports, the loads and the results with WebGL 2. The code is in `src/viewer/`: `render/` (the draw passes and the shaders), `slice/`, `overlay/` (the symbols, the labels and the gizmo) and `input/` (the mouse and the picking). `ViewPort.vue` owns one `Viewer` and calls its `set*` methods when the store changes. The Material step has a second `Viewer` with the `plate` option for the print bed.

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

A force arrow puts its head on the surface only when the force points into the surface at the sample: the cosine between the force and the sample normal is less than -0.05 (approximately 3°). At all other samples (tangent forces, nearly tangent forces and pulling forces), the tail is on the surface. Thus a shear force arrow does not go into the part. The ray test that stops an arrow before it goes into the part stays as the last guard. Pressure arrows push or pull along the face normal.

A displacement item has purple arrows with one head, at true scale. Each arrow starts on the surface at its sample point, and its tip is at the sample point moved by the set displacement in the part frame and the part units, the same move as the ghost. Thus the tips touch the ghost. A displacement that pushes into the part has its arrows in the part. The head is 2.5 half line widths, but not more than 30 % of the arrow on the screen, so a short arrow keeps its true length and a very short arrow is nearly a dot. The force arrows keep the full head. With **Fixed** other directions, a square is at the tail. Its side is `0.2` × the arrow length, but not more than `0.08` × the view radius. The square is parallel to the surface, thus it does not go nearer to the surface than the tail.

The displacement arrows, the squares and the ghost lines draw two times. The first pass has the inverted depth test (`GREATER`) and a low alpha, so the parts inside or behind the part show faded. The second pass has the usual depth test and the full color.

`arrow.frag.glsl` draws all arrows and symbol lines (force arrows, displacement arrows, squares, ghost lines, support glyphs and box dimensions) from a signed distance to the shaft and the head in pixels. The coverage goes from 1 to 0 over about 1 device pixel, like the part edges. The color is premultiplied, and blending is on for all arrow draws. The quad is 1 px larger than the shape on each side, so it does not cut the soft border.

The displacement arrows and the force arrows do not change with the zoom. Only the support glyphs need the build after a zoom.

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

The plate preview shows the part on a print plate. `plateSize` and `placeOnPlate` in `src/model/mesh.ts` give the plate size and the part placement. The store keeps the full print rotation, so a turn around the plate axis is kept. `src/model/orientation.ts` has the rotation helpers. Refer to [0009](../design/0009-print-bed.md) and [0021](../design/0021-print-orientation.md).

## Labels and overlay

`src/viewer/overlay/labels.ts` (`layoutLabels`) puts the support and load labels on the screen with no overlap. `overlay.ts` gives the axis gizmo and the geometry of the bounding box dimensions. `load-region.ts` gives the surface region of a localized load. The labels are HTML buttons above the canvas, so the keyboard and the screen readers can use them in the Supports and loads step.

## Box dimensions

The Part step shows one dimension for each axis of the bounding box. The thumbnail and the other steps do not show them.

- `chooseDimension` uses one of the 4 box edges parallel to the axis. The edge must be on the outline of the projected box, so the dimension is not over the part. Of these edges, it uses the edge with its middle nearest to the eye. The previous edge stays while it is on the outline within 3° and its distance is not more than the nearest distance plus 1 % of the box diagonal.
- The offset goes outward from the edge along one of the two other axes. The choice is the axis with the largest screen distance from the box for each world unit (`gain`). On the same edge, the previous axis stays while its gain is at least 80 % of the best gain.
- `dimensionPoints` gives the edge ends, the arrow ends and the extension line ends. The gap is 28 px on screen (`DIMENSION_GAP / gain`). The extension lines go 30 % of the gap past the arrow.
- `render.ts` draws a double-headed arrow with the force arrow program (`uDouble` mirrors the arrow at its middle) and two thinner extension lines, in dark grey, with no depth test. The arrows have a constant size on screen.
- `dimensionFade` fades a dimension out when its axis is less than 20° from the view direction. At 10° the dimension is hidden.
- When the edge changes, the arrow, the extension lines and the label fade out at the old edge in 150 ms, then fade in at the new edge in 150 ms. When only the offset axis changes, the dimension slides to the new position in 250 ms. With `prefers-reduced-motion`, the dimension changes at once.
- `dimensionLabel` puts the length label 12 px from the arrow middle, on the side away from the box edge.

## Camera

`src/viewer/camera.ts` has the orbit camera and `tweenView` for the animated moves.

The camera `radius` is the radius of the part box. It sets the support glyph size, the force arrow length, the ambient occlusion radius and the zoom limits. The near and far planes include `camera.clip`: the part box, the plate box and the usage box of all symbols (arrows, ghosts, squares and support glyphs). When a symbol build is complete, the viewer sets the clip box at once and the camera does not move.

A fit (part load, rotation change, double click on empty space, resize) frames the part box and the symbol box. The fit sets `frameRadius` to the radius of the framed box. The support glyph size is `dist × radius / (FIT_DISTANCE_PER_RADIUS × frameRadius)`, so after a fit it is the part radius, not the framed radius. Thus the framing cannot make the glyphs grow. A part load or a rotation change starts a symbol build, and the viewer fits again when that build is complete. A change of a load or a support does not move the camera. The thumbnail (`snapshot`) crops to the part box.

## Units

The viewer uses the units of the part file. The app divides the lengths in mm by `UNITS[unit]` (refer to [geometry](geometry.md)).
