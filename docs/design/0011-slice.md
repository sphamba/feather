# Slice of the results

Status: Done

The Results step can cut the part with a plane, to show the stress and the deformation inside the part (`docs/design/0001-plan.md` section 9.1). The user moves the plane with the "Plane offset" slider and can swap the side that stays visible.

## 1. Display

| Item          | Decision                                                                                                                                                                                                                                  |
| ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Switch        | A "Slice" toggle in the Results step. Off by default. When it is on, the controls below show                                                                                                                                              |
| Plane normal  | A segmented control X, Y, Z (the usage frame). Default: X. Ceiling: no free normal. Upgrade: a rotate handle on the plane                                                                                                                 |
| Plane offset  | Default: the center of the bounding box. A range input from the minimum to the maximum of the box along the normal, for the keyboard and for accessibility. This slider is the only control that moves the plane                          |
| Swap side     | A "Swap side" button flips the normal. The part on the other side shows                                                                                                                                                                   |
| Plane symbol  | A transparent quad (15 % opacity) with a border, a little larger than the section of the bounding box, at the plane. It is drawn after the part, with the depth test, so it shows where the cut is                                        |
| Camera        | A pointer drag in the 3D view always turns or pans the camera. This also applies when the pointer goes down on the plane symbol or on the cap                                                                                             |
| Surface       | The fragment shader of the part discards the fragments on the hidden side. The test uses the undeformed position (a new vertex attribute or the position before the displacement), so the cut follows the material when the scale changes |
| Cap           | The section of the volume mesh is drawn as a cap with the same color map, bands and field as the surface. The cap shows the inside values (walls, infill and solid regions)                                                               |
| Other symbols | The markers, the open face lines and the labels stay visible. The marker of a weak point on the hidden side shows with the x-ray display of `docs/design/0010-supports-loads.md` section 1                                                |

## 2. Cap

| Item        | Decision                                                                                                                                                                                                                                                                                                          |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Function    | `sliceCap(positions, tets, values, displacement, origin, normal, scale)` in a new file `src/viewer/slice.ts`. Pure function, no WebGL                                                                                                                                                                             |
| Cut         | For each tet, the 4 corner nodes. The signed distance of each corner gives 0, 1 (a triangle) or 2 (a quad, 2 triangles) cut polygons. The cut points and their values are linear interpolations along the cut tet edges. Ceiling: the midside nodes are not used. Upgrade: subdivide the TET10 into 8 linear tets |
| Values      | Von Mises from `stressComponents` at all the nodes (the same equation as `nodeFailure`), or the magnitude of `volumeDisplacement` for the "Deformation" field                                                                                                                                                     |
| Deformation | The cut is in the undeformed shape. Each cap vertex moves by the interpolated `volumeDisplacement` × the deformation scale, so the cap fits the deformed surface                                                                                                                                                  |
| Update      | The cap is computed again when the plane, the field, the scale or the result changes, once for each animation frame                                                                                                                                                                                               |
| Winding     | The triangles wind counterclockwise around the given normal. The caller gives the same normal to the cap vertices, so the two-sided shading and the ambient occlusion get a normal that points to the camera                                                                                                      |
| Frame       | The plane is in the usage frame. `usageToPart` (the rotation of the orientation task) gives the normal and the origin in the part frame                                                                                                                                                                           |

## 3. Tasks

- [x] `src/viewer/slice.ts`: `sliceCap`.
- [x] `src/viewer/viewer.ts` and `src/viewer/shaders/mesh.*.glsl`: the clip uniforms (`uClip`, a plane in the part frame, and a flag), the cap buffers and the plane symbol.
- [x] `src/components/steps/ResultsStep.vue` and `src/components/ViewPort.vue`: the controls.
- [x] `src/stores/project.ts`: `slice: { on, axis, offset, flip }`. It resets when a new result has a different bounding box.

## 4. Tests

- [x] `slice.spec.ts`: one tet cut through 1 corner and 3 edges gives 1 triangle with the correct area and values. A cut through 4 edges gives a quad (2 triangles). A plane that misses the tet gives no triangle. The flip gives the same cut, and the triangles wind counterclockwise around the given normal. The cap vertices move by the interpolated displacement × the scale.
- [x] `viewer.spec.ts`: a drag that starts on the slice plane turns the camera and does not change the plane offset.
- [x] Viewer spec: with the slice on, the clip uniform has the plane, and "Swap side" flips its sign.

## 5. Waves

| Wave | Content         | Files                                                                                                                                                                                             | Needs                                                                                                                                    |
| ---- | --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| C1   | Sections 1 to 4 | `src/viewer/slice.ts`, `src/viewer/slice.spec.ts`, `src/viewer/viewer.ts`, `src/viewer/shaders/*`, `src/stores/project.ts`, `src/components/ViewPort.vue`, `src/components/steps/ResultsStep.vue` | The orientation task (the rotation and the model matrix) and L1 of `docs/design/0010-supports-loads.md` (the x-ray display, `viewer.ts`) |

## 6. Fix for the warped shape and the initial cap

This section replaces the undeformed cut decisions in sections 1 and 2. The plane stays fixed in the usage frame. The part moves by its displayed displacement. The surface clip and the cap use the current positions of that moved part.

### 6.1 Root causes

**The surface and the cap use two different shapes.**

- `src/viewer/shaders/mesh.vert.glsl:20` sends the rest position as `vPosition`. Line 23 uses `position + uDeformation * displacement` only for `gl_Position`. Thus `src/viewer/shaders/mesh.frag.glsl:79` clips the rest shape, not the shown shape.
- `src/viewer/slice.ts:21-26` measures the signed distances from the rest corner positions. Lines 39-48 find a cut point on the rest edge and then move that point. This is not the intersection of the plane with the warped edge when the two endpoints have different displacements.
- `src/viewer/viewer.ts:1289-1294` already selects the loaded volume displacement or the permanent volume displacement for the shown field. Line 1302 also uses the display deformation scale. Keep this selection.

**A plane through a tetrahedron node removes a valid cap polygon.**

- `src/viewer/slice.ts:35` skips an edge when `da * db >= 0`. Every edge with an endpoint exactly on the plane is skipped. The on-plane node is not added by another path.
- One on-plane node, one node on the positive side and two nodes on the negative side give only two edge intersections. Lines 54-55 discard this two-point result. The correct section is a triangle that includes the on-plane node.
- The first plane offset is the bounding box center (`src/stores/project.ts:1469-1477`). A symmetric mesh often has nodes at this offset. A slider move usually takes the plane away from these nodes.
- This is not a stale cap buffer. `src/viewer/viewer.ts:788-798` marks the plane and the cap as stale when the slice changes. Lines 1418-1419 update both before the draw.

An assertion check with one tetrahedron confirmed the cause. The exact center plane returned 0 cap vertices. An offset of `1e-6` returned 3 cap vertices. A second check used a plane that intersected only the warped tetrahedron. The current function returned 0 cap vertices. Playwright and Chromium were not available for a browser check.

### 6.2 Shader fix

Keep `vPosition` in the rest frame for the layer lines and load regions. Add one varying for the clip test. Compute the warped position once in `src/viewer/shaders/mesh.vert.glsl`:

```glsl
out vec3 vNormal;
out vec3 vPosition;
out vec3 vClipPosition;
out float vScalar;
flat out uint vEntityId;
flat out uint vTriangleId;

void main() {
  vNormal = mat3(uView) * normal;
  vPosition = position;
  vClipPosition = position + uDeformation * displacement;
  vScalar = scalar;
  vEntityId = faceId;
  vTriangleId = triangleId;
  gl_Position = uProj * uView * vec4(vClipPosition, 1.0);
}
```

Add the matching input in `src/viewer/shaders/mesh.frag.glsl` and use it only for the clip test:

```glsl
in vec3 vNormal;
in vec3 vPosition;
in vec3 vClipPosition;
in float vScalar;
flat in uint vEntityId;
flat in uint vTriangleId;
```

```glsl
void main() {
  if (uClipOn && dot(vClipPosition, uClip.xyz) + uClip.w > 0.0) discard;
```

The displacement attribute and `uDeformation` already come from the same field and scale as the shown surface. The cap pass keeps `uDeformation = 0` because its positions are already warped.

### 6.3 Cap fix

Replace `sliceCap` in `src/viewer/slice.ts` with this version. It intersects the warped corner edges directly. It also adds an on-plane corner before the strict edge intersections. The existing quad order stays valid because a nondegenerate tetrahedron with an on-plane corner gives at most three section vertices.

```ts
export function sliceCap(
  positions: ArrayLike<number>,
  tets: ArrayLike<number>,
  values: ArrayLike<number>,
  displacement: ArrayLike<number>,
  origin: ArrayLike<number>,
  normal: ArrayLike<number>,
  scale: number,
): { positions: Float32Array; values: Float32Array } {
  const length = Math.hypot(normal[0]!, normal[1]!, normal[2]!)
  let sign = 1
  for (let axis = 0; axis < 3; axis++) {
    if (normal[axis] !== 0) {
      sign = normal[axis]! < 0 ? -1 : 1
      break
    }
  }
  const n = [0, 1, 2].map((axis) => (sign * normal[axis]!) / (length || 1))
  const result = { positions: [] as number[], values: [] as number[] }

  for (let tet = 0; tet + 9 < tets.length; tet += 10) {
    const corners = [0, 1, 2, 3].map((corner) => tets[tet + corner]!)
    const points = corners.map((node) =>
      [0, 1, 2].map((axis) => positions[node * 3 + axis]! + scale * displacement[node * 3 + axis]!),
    )
    const distances = points.map((point) =>
      n.reduce((sum, component, axis) => sum + component * (point[axis]! - origin[axis]!), 0),
    )
    const polygon: number[] = []
    const polygonValues: number[] = []
    for (let corner = 0; corner < 4; corner++) {
      if (distances[corner] !== 0) continue
      polygon.push(...points[corner]!)
      polygonValues.push(values[corners[corner]!]!)
    }
    for (let a = 0; a < 4; a++) {
      for (let b = a + 1; b < 4; b++) {
        const da = distances[a]!
        const db = distances[b]!
        if (da * db >= 0) continue
        const from = points[a]!
        const to = points[b]!
        const t = da / (da - db)
        for (let axis = 0; axis < 3; axis++)
          polygon.push(from[axis]! + t * (to[axis]! - from[axis]!))
        polygonValues.push(values[corners[a]!]! + t * (values[corners[b]!]! - values[corners[a]!]!))
      }
    }
    const cuts = polygonValues.length
    if (cuts !== 3 && cuts !== 4) continue
    const order = cuts === 3 ? [0, 1, 2] : [0, 1, 3, 2]
    const ux = polygon[3]! - polygon[0]!
    const uy = polygon[4]! - polygon[1]!
    const uz = polygon[5]! - polygon[2]!
    const last = (order.length - 1) * 3
    const vx = polygon[last]! - polygon[0]!
    const vy = polygon[last + 1]! - polygon[1]!
    const vz = polygon[last + 2]! - polygon[2]!
    const facing =
      (uy * vz - uz * vy) * n[0]! + (uz * vx - ux * vz) * n[1]! + (ux * vy - uy * vx) * n[2]!
    if (facing < 0) order.reverse()
    for (let i = 1; i + 1 < order.length; i++) {
      for (const vertex of [order[0]!, order[i]!, order[i + 1]!]) {
        for (let axis = 0; axis < 3; axis++) result.positions.push(polygon[vertex * 3 + axis]!)
        result.values.push(polygonValues[vertex]!)
      }
    }
  }

  return {
    positions: new Float32Array(result.positions),
    values: new Float32Array(result.values),
  }
}
```

### 6.4 Tests

Add these cases to `src/viewer/slice.spec.ts`:

1. Replace the test that moves an undeformed cut point. Use a plane at `x = 1.5` and add 1 to the x displacement of the four corners of the existing unit tetrahedron. The rest tetrahedron ends at `x = 1`, so only the warped tetrahedron intersects the plane. Check these cut positions and values:

   ```ts
   const displacement = new Float32Array(30)
   for (let node = 0; node < 4; node++) displacement[node * 3] = 1
   const cap = sliceCap(positions, tets, values, displacement, [1.5, 0, 0], [1, 0, 0], 1)
   expect(Array.from(cap.positions)).toEqual([1.5, 0, 0, 1.5, 0.5, 0, 1.5, 0, 0.5])
   expect(Array.from(cap.values)).toEqual([1, 3, 4])
   ```

2. Reproduce the initial hole with one corner on the plane. Check that the cap includes that corner and the two strict edge intersections:

   ```ts
   const onPlane = new Float32Array([0, 0, 0, 1, 0, 0, -1, 1, 0, -1, 0, 1])
   const cap = sliceCap(onPlane, tets, values, new Float32Array(12), [0, 0, 0], [1, 0, 0], 0)
   expect(Array.from(cap.positions)).toEqual([0, 0, 0, 0, 0.5, 0, 0, 0, 0.5])
   expect(Array.from(cap.values)).toEqual([0, 3, 4])
   ```

3. In `src/viewer/viewer.spec.ts`, check that the vertex shader sends `position + uDeformation * displacement` as `vClipPosition`, and that the fragment clip test uses `vClipPosition`. Read the existing GLSL files with `readFileSync` for this source-level check.
4. Keep the permanent-displacement cap check nonempty after the cut changes. Give `volumeDisplacement` and `volumePermanentDisplacement` different x and y translations, but zero z displacement. The existing plane at `z = 0.25` then cuts both fields. The expected cap positions still show which volume field `updateCap` selected.
5. Run the existing area, quad, miss and flip tests. Their zero-displacement results must not change.

Run these checks after the change:

```sh
pnpm -s vitest run --dir src
node_modules/.bin/vue-tsc --build
node_modules/.bin/oxlint src/viewer/slice.ts src/viewer/slice.spec.ts src/viewer/viewer.spec.ts
node_modules/.bin/oxfmt src/viewer/slice.ts src/viewer/slice.spec.ts src/viewer/viewer.spec.ts
```

The change is limited to `src/viewer/slice.ts`, the two mesh shaders and their TypeScript tests. `ResultsStep.vue` and the Rust code do not need changes.

## 7. Plane fill and cap depth

The cap is on the slice plane. The transparent plane fill has the same depth as the cap. A fill fragment passes the `LEQUAL` depth test on the cap. Small depth differences between the coplanar triangles make the fill cover the cap in an irregular pattern. This pattern hides or tints the cap.

Draw only the fill with `LESS` and a positive polygon offset. The offset moves the fill away from the camera by at least one depth-buffer unit. The fill thus fails the depth test on the cap, which keeps its color. The fill still covers the other visible part fragments as before. Disable the offset before the outline and use `LEQUAL` for the outline. Do not offset the cap or the part. Their exact depths are necessary for the edge and vertex impostors. A stencil attachment is not necessary.

```ts
gl.depthFunc(GL.LESS)
gl.lineWidth(2 * devicePixelRatio)
u = use(p.line, {})
gl.uniformMatrix4fv(u.uView!, false, view)
gl.uniformMatrix4fv(u.uProj!, false, proj)
gl.bindVertexArray(this.sliceGpu.planeVao)
gl.uniform4f(u.uColor!, 0.2, 0.65, 0.95, 0.15)
gl.enable(GL.POLYGON_OFFSET_FILL)
gl.polygonOffset(1, 1)
gl.drawArrays(GL.TRIANGLES, 0, 6)
gl.disable(GL.POLYGON_OFFSET_FILL)
gl.depthFunc(GL.LEQUAL)
gl.uniform4f(u.uColor!, 0.2, 0.65, 0.95, 0.9)
gl.drawArrays(GL.LINES, 6, 8)
```
