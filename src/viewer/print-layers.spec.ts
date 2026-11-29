import { afterEach, beforeEach, expect, it, vi } from 'vitest'

type Vector = [number, number, number]

const noop = () => undefined
const dot = (a: Vector, b: Vector) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]

function normalAt(n: Vector, d: Vector, f: number): Vector {
  const tangent = d.map((value, axis) => value - dot(n, d) * n[axis]!) as Vector
  const length = Math.hypot(...tangent)
  if (length < 1e-12) return n
  const angle = 2 * f * ((20 * Math.PI) / 180)
  return n.map(
    (value, axis) => Math.cos(angle) * value + (Math.sin(angle) * tangent[axis]!) / length,
  ) as Vector
}

beforeEach(() => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn())
})

afterEach(() => vi.unstubAllGlobals())

it('sets layer uniforms from the step, direction and pitch, and disables step 1', async () => {
  const { Viewer } = await import('./viewer')
  const gl = {
    uniform1i: vi.fn<(...args: unknown[]) => void>(),
    uniform3f: vi.fn<(...args: unknown[]) => void>(),
    uniform1f: vi.fn<(...args: unknown[]) => void>(),
  }
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    gl,
    options: {},
    partMesh: { positions: new Float32Array([2, 3, 4, 5, 7, 10]) },
    request: noop,
  }) as InstanceType<typeof Viewer>
  const uniforms = Object.fromEntries(
    ['uLayers', 'uLayerDirection', 'uLayerPitch', 'uLayerOrigin'].map((name) => [name, {}]),
  ) as unknown as Record<string, WebGLUniformLocation>

  viewer.setLayers(1, [0, 0, -1], 0.5)
  viewer['layerUniforms'](uniforms, true)
  expect(gl.uniform1i).toHaveBeenLastCalledWith(uniforms.uLayers, 1)
  expect(gl.uniform3f).toHaveBeenLastCalledWith(uniforms.uLayerDirection, 0, 0, -1)
  expect(gl.uniform1f).toHaveBeenCalledWith(uniforms.uLayerPitch, 0.5)
  expect(gl.uniform1f).toHaveBeenCalledWith(uniforms.uLayerOrigin, -10)

  viewer.setLayers(0, [1, 0, 0], 0.25)
  viewer['layerUniforms'](uniforms, true)
  expect(gl.uniform1i).toHaveBeenLastCalledWith(uniforms.uLayers, 0)
  expect(gl.uniform3f).toHaveBeenLastCalledWith(uniforms.uLayerDirection, 1, 0, 0)
  expect(gl.uniform1f).toHaveBeenCalledWith(uniforms.uLayerPitch, 0.25)
  expect(gl.uniform1f).toHaveBeenCalledWith(uniforms.uLayerOrigin, 2)
})

it('finds the lowest part-box corner along an arbitrary layer direction', async () => {
  const { layerOrigin } = await import('./viewer')
  const box: [Vector, Vector] = [
    [2, 3, 4],
    [5, 7, 10],
  ]
  const direction: Vector = [0.6, -0.8, 0]
  expect(layerOrigin(box, direction)).toBeCloseTo(2 * 0.6 - 7 * 0.8)
})

it('uses the supplied pitch, plate up and the lowest plate part-box point', async () => {
  const { Viewer } = await import('./viewer')
  const gl = {
    uniform1i: vi.fn<(...args: unknown[]) => void>(),
    uniform3f: vi.fn<(...args: unknown[]) => void>(),
    uniform1f: vi.fn<(...args: unknown[]) => void>(),
  }
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    gl,
    options: { plate: true },
    partMesh: { positions: new Float32Array([-2, -3, 4, 5, 7, 10]) },
    request: noop,
  }) as InstanceType<typeof Viewer>
  const uniforms = Object.fromEntries(
    ['uLayers', 'uLayerDirection', 'uLayerPitch', 'uLayerOrigin'].map((name) => [name, {}]),
  ) as unknown as Record<string, WebGLUniformLocation>

  viewer.setLayers(1, [-1, 0, 0], 0.065)
  viewer['layerUniforms'](uniforms, true)
  expect(gl.uniform1i).toHaveBeenLastCalledWith(uniforms.uLayers, 1)
  expect(gl.uniform3f).toHaveBeenLastCalledWith(uniforms.uLayerDirection, 0, 0, 1)
  expect(gl.uniform1f).toHaveBeenCalledWith(uniforms.uLayerPitch, 0.065)
  expect(gl.uniform1f).toHaveBeenCalledWith(uniforms.uLayerOrigin, 4)
})

it('keeps the profile normal unit and checks its center, edges and parallel case', () => {
  const n: Vector = [1, 0, 0]
  const d: Vector = [0, 0, 1]
  const angle = (20 * Math.PI) / 180
  expect(normalAt(n, d, 0)).toEqual(n)
  const top = normalAt(n, d, 0.5)
  const bottom = normalAt(n, d, -0.5)
  expect(top[0]).toBeCloseTo(Math.cos(angle))
  expect(top[2]).toBeCloseTo(Math.sin(angle))
  expect(bottom[0]).toBeCloseTo(Math.cos(angle))
  expect(bottom[2]).toBeCloseTo(-Math.sin(angle))

  const tilted = normalAt([0.6, 0.8, 0], [0, 0, 1], 0.23)
  expect(Math.hypot(...tilted)).toBeCloseTo(1)
  expect(normalAt(d, d, 0.5)).toEqual(d)
})
