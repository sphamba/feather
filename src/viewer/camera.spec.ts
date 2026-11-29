import { afterEach, expect, it, vi } from 'vitest'
import type { PartMesh } from '@/mesh'
import { axisRotation, identityRotation } from '@/orientation'
import { Camera } from './camera'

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
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    gl,
    options: {},
    rotation: identityRotation(),
    layerDirection: [0, 0, 1],
    freeVolumeMesh: vi.fn<() => void>(),
    freeMesh: vi.fn<() => void>(),
    updateEntityState: vi.fn<() => void>(),
    updateArrows: vi.fn<() => void>(),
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

  viewer.setMesh(mesh)
  expect(fit).toHaveBeenCalledOnce()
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
  }) as InstanceType<typeof Viewer>

  viewer.setRotation(axisRotation(2, 90))

  expect(fit).toHaveBeenCalledWith(true)
  expect(updateArrows).toHaveBeenCalledOnce()
  viewer.setRotation(axisRotation(2, 90))
  expect(fit).toHaveBeenCalledOnce()
  expect(updateArrows).toHaveBeenCalledTimes(2)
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
