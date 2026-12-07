# Full print orientation plan

Status: Done

## 1. Scope and cause

The Material step must keep the full orientation of the part on the plate. The three turn buttons must turn the part around the plate axes. A face click must use the shortest change from the current orientation. The usage orientation, the source STL, and the solve behavior must stay unchanged.

This plan replaces the direction-only placement in `docs/design/0009-print-bed.md` section 2 and the print-turn action in `docs/design/0019-ui-layout.md` section 13.4.

The current store keeps only `printDirection`. `placeOnPlate` builds a new smallest rotation from this vector after each change. A vector has no plate spin. Thus a turn around plate Z cannot change the displayed part.

| Item                     | Current behavior                                      | Required behavior                                                            |
| ------------------------ | ----------------------------------------------------- | ---------------------------------------------------------------------------- |
| Stored print pose        | Unit direction in the part frame                      | Full `Rotation` from the part frame to the plate frame                       |
| Turn around plate Z      | The scene does not change                             | The part spins on the plate                                                  |
| Turn around plate X or Y | The direction vector turns                            | The displayed part turns with the same positive convention as the Part step  |
| Face click               | A new smallest rotation comes from the direction only | The shortest incremental rotation starts at the current full orientation     |
| Placement                | The direction controls the rotation                   | The full rotation controls the rotation, then the same centring and drop run |
| Layers and safety        | Read `printDirection`                                 | Read the direction derived from the full rotation                            |
| Results                  | Direction changes update safety                       | Keep this behavior and add no result clearing                                |

## 2. Frames and store state

Use the existing `Rotation` type from `src/orientation.ts`. It is a row-major 3 x 3 rotation matrix. The existing `rotation` maps part coordinates to usage coordinates. The new `printRotation` maps part coordinates to plate coordinates. Plate +Z points up from the plate.

```ts
const rotation = ref<Rotation>(identityRotation())
const printRotation = ref<Rotation>(identityRotation())
const printDirection = computed(() => usageToPart([0, 0, 1], printRotation.value))
```

`usageToPart` multiplies by the matrix transpose. Thus this relation holds, before floating-point rounding:

```text
partToUsage(printDirection, printRotation) = [0, 0, 1]
```

`printDirection` becomes a read-only derived value. `printFace` stays unchanged. Return `printRotation` from the store next to `printDirection`. Do not add a second writable direction state.

When an import succeeds, set the usage and print rotations separately. This preserves the current default, where usage +Z is the print up direction.

```ts
rotation.value = identityRotation()
printRotation.value = identityRotation()
printFace.value = null
```

A later usage turn does not change `printRotation` or `printDirection`.

## 3. Turn buttons and derived direction

Keep `TurnControls.vue` unchanged. Its angle clamp and emitted axis and angle already match the Part step. Keep this binding in `MaterialStep.vue`.

```vue
<TurnControls @turn="p.turnPrint" />
```

Change only the store action. Pre-multiplication turns the placed part around a plate axis, not around a part axis.

```ts
function turnPrint(axis: 0 | 1 | 2, degrees: number) {
  printRotation.value = turnRotation(printRotation.value, axis, degrees)
}
```

| Button        | Matrix operation | Visible result      | Direction result            |
| ------------- | ---------------- | ------------------- | --------------------------- |
| Turn around X | `R <- Rx(a) R`   | Tips around plate X | Usually changes             |
| Turn around Y | `R <- Ry(a) R`   | Tips around plate Y | Usually changes             |
| Turn around Z | `R <- Rz(a) R`   | Spins on the plate  | Stays numerically unchanged |

The third row of every Z rotation is exactly `[0, 0, 1]`. Therefore pre-multiplication by a Z rotation copies the third row of `printRotation`. The derived `printDirection` stays numerically unchanged.

The positive sign must follow the Part control. For example, an X turn of +45 degrees from identity gives `printDirection = [0, sin(45), cos(45)]`. The displayed geometry turns by `Rx(+45)`. The direction is the inverse transform of plate up, so its Y component is positive.

Do not add `printRotation` to the general result-clearing watch. Do not call `clearResultAndStudy`, `clearVolumeMesh`, or `clearBuckling` in either print action. Keep the existing `printDirection` watch that recalculates safety when the derived direction changes.

## 4. Shortest rotation for a face click

Add `rotationBetween(from, to)` to `src/orientation.ts`. Its inputs are unit vectors. Its output is the shortest right-handed rotation that maps `from` to `to`.

```ts
export function rotationBetween(from: Vector3, to: Vector3): Rotation
```

Use the Rodrigues formula with these values:

```text
c = from dot to
s = length(from cross to)
R = c I + (1 - c) k k^T + s [k]x
k = (from cross to) / s
```

Handle the two aligned cases explicitly:

| Case                  | Result                                                                  |
| --------------------- | ----------------------------------------------------------------------- |
| Vectors already agree | `identityRotation()`                                                    |
| Vectors are opposite  | A 180 degree rotation around a stable unit axis perpendicular to `from` |
| General case          | The Rodrigues rotation above                                            |

For the opposite case, choose the reference axis as in the current animation helper. Use reference X when `abs(from[0]) < 0.9`, otherwise use reference Y. Cross `from` with that reference and normalize it. A small sine threshold near machine precision is sufficient. Do not add a dependency or a general vector package.

In `setPrintFace`, first keep the current flat-face check. Then rotate the current plate-frame normal onto plate -Z. Pre-multiply the current full orientation with this shortest incremental rotation.

```ts
function setPrintFace(face: number) {
  if (!part.value) return
  const { normal, flat } = meanNormal(part.value.mesh, face)
  if (!flat) return
  const currentNormal = partToUsage(normal, printRotation.value)
  const correction = rotationBetween(currentNormal, [0, 0, -1])
  printRotation.value = multiply(correction, printRotation.value)
  printFace.value = face
}
```

If the selected face is already down, `correction` is identity and the full plate spin stays unchanged. Otherwise this correction has the smallest possible rotation angle among all changes that put the selected normal on -Z. It keeps the spin as much as possible. The derived up direction is `-normal` after the click, within floating-point tolerance.

## 5. Rotation interpolation

The plate scene currently animates a direction for 300 ms. Replace that vector interpolation with shortest-path rotation interpolation. Add this helper to `src/orientation.ts` and test it beside `rotationBetween`.

```ts
export function interpolateRotation(from: Rotation, to: Rotation, t: number): Rotation
```

Convert the matrices to unit quaternions. Negate the destination quaternion when the quaternion dot product is negative. Use spherical interpolation and convert the result back to a `Rotation`. Return the exact destination at `t = 1`. Clamp the quaternion dot product to its valid range before `acos`. Use linear interpolation followed by normalization when the two quaternions are too close for stable spherical interpolation.

The helper must animate matrix entries only for display. The store must contain only the final `printRotation`. No intermediate solver or layer state is necessary.

## 6. Plate placement

Change `placeOnPlate` to accept the full rotation. Remove its direction normalization, its automatically selected rotation axis, and its sine and cosine placement branch. The Viewer needs no automatic print orientation and needs no code change for this work.

Use this implementation shape in `src/mesh.ts`.

```ts
export function placeOnPlate(mesh: PartMesh, rotation: Rotation): PartMesh {
  const rotate = (data: Float32Array) => {
    const result = new Float32Array(data.length)
    for (let i = 0; i < data.length; i += 3) {
      for (let row = 0; row < 3; row++) {
        result[i + row] =
          rotation[row * 3]! * data[i]! +
          rotation[row * 3 + 1]! * data[i + 1]! +
          rotation[row * 3 + 2]! * data[i + 2]!
      }
    }
    return result
  }
  const rotated = rotate(mesh.positions)
  const [lo, hi] = bounds(rotated)
  const offset = [-(lo[0]! + hi[0]!) / 2, -(lo[1]! + hi[1]!) / 2, -lo[2]!]
  const move = (data: Float32Array) => {
    for (let i = 0; i < data.length; i += 3)
      for (let component = 0; component < 3; component++)
        data[i + component] = data[i + component]! + offset[component]!
    return data
  }
  return {
    ...mesh,
    positions: move(rotated),
    normals: rotate(mesh.normals),
    edgePositions: move(rotate(mesh.edgePositions)),
    vertexPositions: move(rotate(mesh.vertexPositions)),
  }
}
```

The placement rule is the same for a turn, a face click, a new part, and every animation frame:

```text
q = R p
t = (-(loX(q) + hiX(q)) / 2, -(loY(q) + hiY(q)) / 2, -loZ(q))
placed position = q + t
placed normal = R n
```

Thus the bounding-box center has X = 0 and Y = 0, and the lowest point has Z = 0. Continue to rotate normals without translating them. Rotate and move edge and vertex picking positions with the surface positions. Keep indices, face IDs, edge IDs, and triangle face IDs unchanged. Continue to work on copies and do not change the source STL or store mesh.

## 7. Material scene

Replace direction state with rotation state in `MaterialStep.vue`. Keep the second Viewer, its plate option, face picking, hover text, camera behavior, layer settings, and reduced-motion rule.

```ts
let current = [...p.printRotation] as Rotation

function show(rotation: Rotation, preserveCamera = true) {
  if (p.part) viewer?.setMesh(placeOnPlate(p.part.mesh, rotation), preserveCamera)
}
```

On a new part mesh, reset `current` from `p.printRotation`, cancel the old frame, and show the new placement without preserving the camera. Watch the full rotation rather than the derived direction.

```ts
watch(
  () => p.printRotation,
  (value) => {
    cancelAnimationFrame(frame)
    const start = [...current] as Rotation
    const end = [...value] as Rotation
    if (reduced.matches) {
      current = end
      show(current)
      return
    }
    const began = performance.now()
    const animate = (now: number) => {
      const t = Math.min(1, (now - began) / 300)
      current = interpolateRotation(start, end, t)
      show(current)
      if (t < 1) frame = requestAnimationFrame(animate)
    }
    frame = requestAnimationFrame(animate)
  },
)
```

Remove the local `turnDirection` helper. Keep `updateLayers` and the main `ViewPort.vue` unchanged. They continue to consume `p.printDirection`, which now comes from `printRotation`. The plate Viewer already draws its layers in plate +Z.

## 8. Solve and result invariants

The full print orientation is display and layer state. It does not replace the usage `rotation`. Loads, supports, gravity, and source geometry keep their current coordinate conversions.

`makeSolveInput` keeps its present signature and arguments. `updateSafety` keeps receiving `printDirection`. Therefore the solve request is bit for bit identical when the direction and all other existing inputs are identical. A pure plate Z turn keeps the direction numerically unchanged and does not change the solve. A face click or an X or Y turn changes the direction only through the derived value.

Do not change Rust, worker messages, layer shaders, or result clearing in this work.

## 9. File changes

| File                                        | Change                                                                       |
| ------------------------------------------- | ---------------------------------------------------------------------------- |
| `src/orientation.ts`                        | Add shortest vector rotation and full rotation interpolation                 |
| `src/orientation.spec.ts`                   | Test general, aligned, opposite, and interpolated rotations                  |
| `src/stores/project.ts`                     | Store `printRotation`, derive `printDirection`, update turns and face clicks |
| `src/stores/project.spec.ts`                | Test axes, spin retention, direction derivation, and invariant solve input   |
| `src/mesh.ts`                               | Apply the supplied full rotation and retain centring and drop                |
| `src/mesh.spec.ts`                          | Test full-rotation placement and unchanged identifiers                       |
| `src/components/steps/MaterialStep.vue`     | Watch and interpolate `printRotation`, pass it to `placeOnPlate`             |
| `src/components/steps/MaterialStep.spec.ts` | Test that a Z turn sends a changed placed mesh to the Viewer                 |
| `src/components/TurnControls.vue`           | No change                                                                    |
| `src/components/ViewPort.vue`               | No change                                                                    |
| `src/viewer/viewer.ts`                      | No change                                                                    |
| `crates/`                                   | No change                                                                    |

## 10. Tests

### 10.1 Orientation helpers

Add exact directional assertions with `toBeCloseTo`. Include aligned and opposite inputs to cover both stable branches.

```ts
it('makes the shortest rotation between directions', () => {
  const rotation = rotationBetween([0, 1, 0], [0, 0, -1])
  const placed = partToUsage([0, 1, 0], rotation)
  expect(placed[0]).toBeCloseTo(0)
  expect(placed[1]).toBeCloseTo(0)
  expect(placed[2]).toBeCloseTo(-1)
  expect(rotationBetween([0, 1, 0], [0, 1, 0])).toEqual(identityRotation())

  const opposite = rotationBetween([0, 0, 1], [0, 0, -1])
  expect(partToUsage([0, 0, 1], opposite)[2]).toBeCloseTo(-1)
})

it('interpolates the full rotation including plate spin', () => {
  const end = turnRotation(identityRotation(), 2, 90)
  const halfway = interpolateRotation(identityRotation(), end, 0.5)
  expect(partToUsage([1, 0, 0], halfway)[0]).toBeCloseTo(Math.SQRT1_2)
  expect(partToUsage([1, 0, 0], halfway)[1]).toBeCloseTo(Math.SQRT1_2)
  expect(interpolateRotation(identityRotation(), end, 1)).toEqual(end)
})
```

Also test a turn with more than 90 degrees to cover the negative quaternion dot branch.

### 10.2 Store

Update the existing face test to assert both state values. Do not assign to the read-only derived direction in tests. Use `turnPrint` to create a direction for the existing safety recalculation test.

```ts
it('spins on the plate without changing direction or usage orientation', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const usage = [...p.rotation]
  const direction = [...p.printDirection]

  p.turnPrint(2, 90)

  expect(p.printRotation).toEqual(turnRotation(identityRotation(), 2, 90))
  expect(p.printDirection).toEqual(direction)
  expect(p.rotation).toEqual(usage)
  expect(partToUsage([1, 0, 0], p.printRotation)[1]).toBeCloseTo(1)
})

it('keeps the current spin when the selected face is already down', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.turnPrint(2, 90)
  const current = [...p.printRotation]

  p.setPrintFace(0)

  expect(p.printRotation).toEqual(current)
  expect(p.printDirection).toEqual([0, 0, 1])
})
```

For a side face, assert `partToUsage(normal, p.printRotation)` is close to `[0, 0, -1]`. Also assert the exact expected correction `Rx(-90) Rz(90)` after the +90 degree Z spin and a click on the part +X face. This separates shortest-correction behavior from a direction-only reset.

For the solve invariant, run the same prepared store before and after a Z turn and compare the complete request objects.

```ts
const p = await readyForSolve()
core.solvePart.mockResolvedValue(solution())
await p.runSolve()
const input = core.solvePart.mock.calls[0]![0]
const direction = [...p.printDirection]

p.turnPrint(2, 90)
await p.runSolve()

expect(p.printDirection).toEqual(direction)
expect(core.solvePart.mock.calls[1]![0]).toEqual(input)
```

Keep an explicit test that neither print action clears the current result. This test must agree with the separate result-retention behavior and must not introduce clearing code.

### 10.3 Mesh placement

Update existing callers to pass `rotationBetween(direction, [0, 0, 1])` where they test the old initial placement. Add a non-symmetric full rotation, not only an axis direction.

```ts
it('applies the full rotation, centres the part, and drops it on the plate', () => {
  const rotation = turnRotation(turnRotation(identityRotation(), 0, 30), 2, 90)
  const placed = placeOnPlate(cube, rotation)
  const [rotatedLo, rotatedHi] = usageBounds(cube.positions, rotation)
  const offset = [
    -(rotatedLo[0] + rotatedHi[0]) / 2,
    -(rotatedLo[1] + rotatedHi[1]) / 2,
    -rotatedLo[2],
  ]
  const [lo, hi] = bounds(placed.positions)

  for (let i = 0; i < placed.positions.length; i += 3) {
    const point: Vector3 = [cube.positions[i]!, cube.positions[i + 1]!, cube.positions[i + 2]!]
    const expected = partToUsage(point, rotation)
    for (let axis = 0; axis < 3; axis++)
      expect(placed.positions[i + axis]).toBeCloseTo(expected[axis] + offset[axis]!)
  }
  expect(lo[0]! + hi[0]!).toBeCloseTo(0)
  expect(lo[1]! + hi[1]!).toBeCloseTo(0)
  expect(lo[2]).toBeCloseTo(0)
  expect(placed.indices).toBe(cube.indices)
  expect(placed.faceIds).toBe(cube.faceIds)
})
```

Keep the existing test that puts every cube face down and the bracket test that preserves face IDs.

### 10.4 Material scene

Add typed Viewer spies. Every new `vi.fn` needs a function type parameter. In reduced-motion mode, mount a part, record the placed mesh, and click Turn around Z. After `nextTick`, assert:

- `p.printRotation` equals `turnRotation(identityRotation(), 2, 90)`.
- `p.printDirection` is still `[0, 0, 1]`.
- The last `setMesh` argument equals `placeOnPlate(p.part!.mesh, p.printRotation)`.
- The last placed positions differ from the initial placed positions.
- The last `setLayers` call has the same direction as the initial call.

Update the existing +45 degree X-button assertion to the new geometric convention. Its expected direction is `[0, +Math.SQRT1_2, +Math.SQRT1_2]`.

## 11. Checks

Run only the requested TypeScript checks after implementation. Stop temporary servers and browsers after screenshots.

```sh
pnpm -s vitest run --dir src
node_modules/.bin/vue-tsc --build
node_modules/.bin/oxlint
node_modules/.bin/oxfmt <changed TS and Vue files>
```

If headless Chromium is available, capture `/tmp/feather-pt-*.png`. Stub WebGL Viewers if necessary. Capture at least the initial Material plate and the plate after Turn around Z. Do not commit or change git state.
