import { afterEach, expect, it, vi } from 'vitest'
import type { PartMesh } from '@/mesh'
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

it('preserves the camera for simplified surfaces and fits new parts', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const gl = new Proxy({}, { get: (_, key) => (key === 'getParameter' ? () => 4096 : () => ({})) })
  const fit = vi.fn<() => void>()
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    gl,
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
