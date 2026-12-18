import { afterEach, expect, it, vi } from 'vitest'
import type { PartMesh } from '@/model/mesh'
import { axisRotation, identityRotation } from '@/model/orientation'
import { Camera, tweenView } from './camera'

afterEach(() => vi.unstubAllGlobals())

it('fits the view without changing rotation when requested', () => {
  const camera = new Camera()
  camera.aspect = 1.5
  camera.yaw = 0.8
  camera.pitch = -0.4
  camera.target = [20, 30, 40]
  camera.dist = 100

  camera.fit([-1, -2, -3], [5, 4, 3], true)

  expect(camera.yaw).toBe(0.8)
  expect(camera.pitch).toBe(-0.4)
  expect(camera.target).toEqual([2, 1, 0])
  expect(camera.center).toEqual(camera.target)
  const tangent = Math.tan((35 * Math.PI) / 360)
  expect(camera.dist).toBeCloseTo(camera.radius * Math.sqrt(1 + 1 / tangent ** 2))
})

it('keeps the clip box in range after zoom, pan and orbit', () => {
  const camera = new Camera()
  const clip: [number[], number[]] = [
    [-50, -50, -1],
    [50, 50, 0],
  ]
  camera.clip = clip
  camera.fit([-10, -10, 0], [10, 10, 40])

  const expectClipInDepth = () => {
    const [projection] = camera.projection()
    const near = projection[14]! / (projection[10]! - 1)
    const far = projection[14]! / (projection[10]! + 1)
    const view = camera.view()
    for (let corner = 0; corner < 8; corner++) {
      const point = [0, 1, 2].map((axis) => clip[(corner >> axis) & 1]![axis]!)
      const depth = -point.reduce(
        (sum, value, axis) => sum + value * view[axis * 4 + 2]!,
        view[14]!,
      )
      expect(depth).toBeGreaterThan(near * (1 - 1e-6))
      expect(depth).toBeLessThan(far * (1 + 1e-6))
    }
  }

  expectClipInDepth()
  camera.zoom(0.7, 0, 0)
  expectClipInDepth()
  camera.pan(0.1, -0.05)
  expectClipInDepth()
  camera.orbit(20, -10)
  expectClipInDepth()
})

it('keeps the projection unchanged without a clip box', () => {
  const camera = new Camera()
  camera.aspect = 1.5
  camera.fit([-1, -2, -3], [5, 4, 3])

  const back = [
    Math.cos(camera.pitch) * Math.cos(camera.yaw),
    Math.cos(camera.pitch) * Math.sin(camera.yaw),
    Math.sin(camera.pitch),
  ]
  const depth = camera.center.reduce(
    (sum, value, axis) => sum + (camera.target[axis]! - value) * back[axis]!,
    camera.dist,
  )
  const near = Math.max(depth - camera.radius * 1.05, camera.radius * 0.02)
  const far = Math.max(depth + camera.radius * 1.05, near * 2)
  const expected = new Float32Array([(far + near) / (near - far), (2 * far * near) / (near - far)])
  const [projection] = camera.projection()
  expect(projection[10]).toBe(expected[0])
  expect(projection[14]).toBe(expected[1])
})

it('focuses the weak point and keeps zoom when it is visible', () => {
  const camera = new Camera()
  camera.fit([-10, -10, -10], [10, 10, 10])
  const dist = camera.dist
  camera.focus([0, 0, 0])
  expect(camera.target).toEqual([0, 0, 0])
  expect(camera.dist).toBe(dist)

  camera.focus([1000, 0, 0])
  expect(camera.target).toEqual([1000, 0, 0])
})

it('moves the viewer camera to the weak point', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const camera = new Camera()
  const request = vi.fn<() => void>()
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    camera,
    request,
    rotation: identityRotation(),
  }) as InstanceType<typeof Viewer>
  viewer.showWeakPoint([1, 2, 3])
  expect(camera.target).toEqual([1, 2, 3])
  expect(request).toHaveBeenCalledOnce()
})

it('preserves the camera for simplified surfaces and fits new parts', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const gl = new Proxy({}, { get: (_, key) => (key === 'getParameter' ? () => 4096 : () => ({})) })
  const fit = vi.fn<() => void>()
  const updateArrows = vi.fn<() => void>()
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    gl,
    options: {},
    rotation: identityRotation(),
    layerDirection: [0, 0, 1],
    points: [],
    freeVolumeMesh: vi.fn<() => void>(),
    freeMesh: vi.fn<() => void>(),
    updateEntityState: vi.fn<() => void>(),
    updateLoadRegion: vi.fn<() => void>(),
    updateArrows,
    setClip: vi.fn<() => void>(),
    fit,
  }) as InstanceType<typeof Viewer>
  const mesh: PartMesh = {
    positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]),
    normals: new Float32Array(9),
    indices: new Uint32Array([0, 1, 2]),
    faceIds: new Uint32Array(3),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array([0]),
    vertexPositions: new Float32Array(),
    faceCount: 1,
    edgeCount: 0,
  }

  viewer.setMesh(mesh, true)
  expect(fit).not.toHaveBeenCalled()
  expect(updateArrows).toHaveBeenLastCalledWith(false, false)

  viewer.setMesh(mesh)
  expect(fit).toHaveBeenCalledOnce()
  expect(updateArrows).toHaveBeenLastCalledWith(false, true)
})

it('composes a column-major model view from the row-major usage rotation', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { modelView } = await import('./viewer')
  const view = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 10, 20, 30, 1])
  const transformed = modelView(view, axisRotation(2, 90))
  const expected = [0, 1, 0, 0, -1, 0, 0, 0, 0, 0, 1, 0, 10, 20, 30, 1]
  for (let i = 0; i < 16; i++) expect(transformed[i]).toBeCloseTo(expected[i]!)
})

it('recomputes exact usage bounds and refits with the camera rotation preserved', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const fit = vi.fn<(preserveRotation?: boolean) => void>()
  const updateArrows = vi.fn<() => void>()
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    options: {},
    rotation: identityRotation(),
    partMesh: { positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 2, 0]) } as PartMesh,
    fit,
    updateArrows,
    setClip: vi.fn<() => void>(),
  }) as InstanceType<typeof Viewer>

  viewer.setRotation(axisRotation(2, 90))

  expect(fit).toHaveBeenCalledWith(true)
  expect(updateArrows).toHaveBeenCalledWith(false, true)
  viewer.setRotation(axisRotation(2, 90))
  expect(fit).toHaveBeenCalledOnce()
  expect(updateArrows).toHaveBeenLastCalledWith(false, false)
  const box = (viewer as unknown as { partBox: number[][] }).partBox
  const expected = [
    [-2, 0, 0],
    [0, 1, 0],
  ]
  for (let i = 0; i < 2; i++)
    for (let j = 0; j < 3; j++) expect(box[i]![j]).toBeCloseTo(expected[i]![j]!)
})

it('focuses a weak point after transforming it to the usage frame', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const camera = new Camera()
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    camera,
    rotation: axisRotation(2, 90),
    request: vi.fn<() => void>(),
  }) as InstanceType<typeof Viewer>

  viewer.showWeakPoint([1, 0, 0])

  expect(camera.target[0]).toBeCloseTo(0)
  expect(camera.target[1]).toBeCloseTo(1)
  expect(camera.target[2]).toBeCloseTo(0)
})

async function centeringViewer(plate: boolean) {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const camera = new Camera()
  camera.fit([-10, -10, -1], [10, 10, 1])
  const fit = vi.fn<(preserveRotation?: boolean) => void>()
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    camera,
    fit,
    options: { plate },
    reducedMotion: { matches: false },
    rotation: axisRotation(2, 90),
    canvas: { getBoundingClientRect: () => ({ left: 0, top: 0, width: 100, height: 100 }) },
    partMesh: {
      positions: new Float32Array([-10, -10, 0, 10, -10, 0, 10, 10, 0, -10, 10, 0]),
      indices: new Uint32Array([0, 1, 2, 0, 2, 3]),
    },
    setHover: vi.fn<() => void>(),
    updateArrows: vi.fn<() => void>(),
    request: vi.fn<() => void>(),
  }) as unknown as { centerAt(x: number, y: number): void }
  return { viewer, camera, fit }
}

it('centers the view on the clicked surface point and keeps the zoom and direction', async () => {
  const { viewer, camera, fit } = await centeringViewer(false)
  const { dist, yaw, pitch } = camera
  const before = Object.assign(new Camera(), camera)

  viewer.centerAt(60, 45)

  expect(fit).not.toHaveBeenCalled()
  expect(camera.target[2]).toBeCloseTo(0)
  expect([camera.dist, camera.yaw, camera.pitch]).toEqual([dist, yaw, pitch])
  const target = camera.project(camera.target, 100, 100)
  expect(target.x).toBeCloseTo(50)
  expect(target.y).toBeCloseTo(50)
  const clicked = before.project(camera.target, 100, 100)
  expect(clicked.x).toBeCloseTo(60)
  expect(clicked.y).toBeCloseTo(45)
})

it('fits the view on a double click on the background or the print bed', async () => {
  for (const plate of [false, true]) {
    const { viewer, camera, fit } = await centeringViewer(plate)
    const target = [...camera.target]

    viewer.centerAt(0, 0)

    expect(fit).toHaveBeenCalledExactlyOnceWith(!plate)
    expect(camera.target).toEqual(target)
  }
})

it('tweens the view on the shortest yaw path and ends on the target view', () => {
  const from = { yaw: 3, pitch: 0.2, dist: 10, target: [0, 0, 0], center: [0, 0, 0] }
  const to = { yaw: -3, pitch: 0.6, dist: 20, target: [4, 2, 0], center: [4, 2, 0] }

  const half = tweenView(from, to, 0.5)

  expect(half.yaw).toBeCloseTo(Math.PI)
  expect([half.pitch, half.dist]).toEqual([0.4, 15])
  expect(half.target).toEqual([2, 1, 0])
  expect(half.center).toEqual([2, 1, 0])
  expect(tweenView(from, to, 1)).toEqual(to)
})

it('moves the camera to the fit view of a double click in a short tween', async () => {
  const { viewer, camera, fit } = await centeringViewer(true)
  const now = vi.spyOn(performance, 'now').mockReturnValue(0)
  const start = { yaw: camera.yaw, dist: camera.dist, target: [...camera.target] }
  fit.mockImplementation(() => Object.assign(camera, { yaw: 1, dist: 50, target: [1, 2, 3] }))
  const turned = viewer as unknown as { stepTurn(): void; turn?: object }

  viewer.centerAt(0, 0)
  turned.stepTurn()
  expect([camera.yaw, camera.dist, camera.target]).toEqual([start.yaw, start.dist, start.target])

  now.mockReturnValue(250)
  turned.stepTurn()
  expect([camera.yaw, camera.dist, camera.target]).toEqual([1, 50, [1, 2, 3]])
  expect(turned.turn).toBeUndefined()
  now.mockRestore()
})

it('turns the part to a new rotation in a short tween with the final state at once', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const now = vi.spyOn(performance, 'now').mockReturnValue(0)
  const target = axisRotation(2, 90)
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    camera: new Camera(),
    options: {},
    rotation: identityRotation(),
    reducedMotion: { matches: false },
    partMesh: { positions: new Float32Array([0, 0, 0, 2, 1, 0]) },
    setBox: vi.fn<() => void>(),
    updateArrows: vi.fn<() => void>(),
    request: vi.fn<() => void>(),
  }) as unknown as {
    setRotation(rotation: number[], animate: boolean): void
    stepTurn(): [number[], number[]]
    partBox: number[][]
    rotation: number[]
    turn?: object
  }

  viewer.setRotation(target, true)

  expect(viewer.rotation).toEqual(target)
  expect(viewer.partBox[0]![0]).toBeCloseTo(-1)
  expect(viewer.stepTurn()[0]).toEqual(identityRotation())
  now.mockReturnValue(125)
  const [half, offset] = viewer.stepTurn()
  expect(half[0]).toBeCloseTo(Math.SQRT1_2)
  expect(half[3]).toBeCloseTo(Math.SQRT1_2)
  const pivot = [1, 0.5, 0]
  const shown = [0, 1, 2].map(
    (row) =>
      pivot.reduce((sum, value, axis) => sum + half[row * 3 + axis]! * value, 0) + offset[row]!,
  )
  shown.forEach((value, axis) => expect(value).toBeCloseTo([0.25, 0.75, 0][axis]!))
  now.mockReturnValue(250)
  expect(viewer.stepTurn()).toEqual([target, [0, 0, 0]])
  expect(viewer.turn).toBeUndefined()
  now.mockRestore()
})
