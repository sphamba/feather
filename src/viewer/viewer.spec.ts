import { afterEach, expect, it, vi } from 'vitest'
import type { Result } from './result'

afterEach(() => vi.unstubAllGlobals())

it('copies highlights and uploads fixed, resting and load state bits', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const gl = {
    bindTexture: vi.fn<(...args: unknown[]) => void>(),
    pixelStorei: vi.fn<(...args: unknown[]) => void>(),
    texSubImage2D: vi.fn<(...args: unknown[]) => void>(),
  }
  const request = vi.fn<() => void>()
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    gl,
    request,
    entityTexture: {},
    entityTextureSize: [3, 1],
    entityState: new Uint8Array(3),
    stateCount: { face: 3, edge: 0, vertex: 0 },
    stateOffset: { face: 0, edge: 3, vertex: 3 },
    supports: [
      { id: 1, kind: 'fixed', target: { type: 'face', ids: [0] } },
      { id: 2, kind: 'rests', target: { type: 'face', ids: [1] } },
    ],
    openFaces: new Set<number>(),
    picking: false,
    highlight: [],
  }) as InstanceType<typeof Viewer>
  const highlight = [
    { type: 'face' as const, id: 0 },
    { type: 'face' as const, id: 1 },
    { type: 'face' as const, id: 2, color: 'load' as const },
  ]

  viewer.setHighlight(highlight)
  highlight[0]!.id = 2

  expect(viewer).toHaveProperty('highlight', [
    { type: 'face', id: 0 },
    { type: 'face', id: 1 },
    { type: 'face', id: 2, color: 'load' },
  ])
  expect(viewer).toHaveProperty('entityState', new Uint8Array([3 | 8, 4 | 32, 16]))
  expect(gl.texSubImage2D).toHaveBeenCalledOnce()
  const upload = gl.texSubImage2D.mock.calls[0]!
  expect(upload[upload.length - 1]).toEqual(new Uint8Array([3 | 8, 4 | 32, 16]))
  expect(request).toHaveBeenCalledOnce()
})

it('sets the clip plane in the part frame and flips its sign with Swap side', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const gl = {
    uniform4fv: vi.fn<(...args: unknown[]) => void>(),
    uniform1i: vi.fn<(...args: unknown[]) => void>(),
  }
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    gl,
    clip: new Float32Array(4),
    request: vi.fn<() => void>(),
  }) as InstanceType<typeof Viewer>
  const result = {
    nodePositions: new Float32Array([0, 0, 0, 4, 6, 8]),
  } as Result
  const uniforms = { uClip: {}, uClipOn: {} } as unknown as Record<string, WebGLUniformLocation>

  viewer.setSlice(
    { on: true, axis: 'y', offset: 2, flip: false },
    result,
    [0, -1, 0, 1, 0, 0, 0, 0, 1],
  )
  viewer['clipUniforms'](uniforms, true)
  expect(gl.uniform4fv).toHaveBeenLastCalledWith(uniforms.uClip, new Float32Array([1, 0, 0, -2]))
  expect(gl.uniform1i).toHaveBeenLastCalledWith(uniforms.uClipOn, 1)

  viewer.setSlice(
    { on: true, axis: 'y', offset: 2, flip: true },
    result,
    [0, -1, 0, 1, 0, 0, 0, 0, 1],
  )
  viewer['clipUniforms'](uniforms, true)
  expect(gl.uniform4fv).toHaveBeenLastCalledWith(uniforms.uClip, new Float32Array([-1, 0, 0, 2]))
})

it('normalizes the selected buckling mode and uses its magnitude as the scalar', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { normalizedBucklingMode } = await import('./viewer')
  const mode = normalizedBucklingMode(
    {
      factors: new Float64Array([2, 4]),
      modes: new Float32Array([0, 1, 0, 0, 0, 0, 3, 4, 0, 0, 0, 0]),
    },
    1,
    20,
  )!

  expect(mode.displacement[0]).toBeCloseTo(1.2)
  expect(mode.displacement[1]).toBeCloseTo(1.6)
  expect(mode.displacement[2]).toBe(0)
  expect(Array.from(mode.scalar)).toEqual([2, 0])
  expect(mode.max).toBe(2)
})

it('computes highlight centers from face, edge and vertex render positions', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { highlightCenter } = await import('./viewer')
  const mesh = {
    positions: new Float32Array([0, 0, 0, 2, 0, 0, 10, 0, 0, 10, 2, 0]),
    normals: new Float32Array(),
    indices: new Uint32Array(),
    faceIds: new Uint32Array([0, 0, 1, 1]),
    edgePositions: new Float32Array([0, 0, 0, 0, 4, 0, 10, 0, 0, 10, 4, 0]),
    edgeIds: new Uint32Array([0, 0, 1, 1]),
    triangleFace: new Uint32Array(),
    vertexPositions: new Float32Array([1, 2, 3, 4, 5, 6]),
    faceCount: 2,
    edgeCount: 2,
  }

  expect(highlightCenter(mesh, [{ type: 'face', id: 0 }])).toEqual([1, 0, 0])
  expect(highlightCenter(mesh, [{ type: 'edge', id: 0 }])).toEqual([0, 2, 0])
  expect(highlightCenter(mesh, [{ type: 'vertex', id: 1 }])).toEqual([4, 5, 6])
  expect(highlightCenter(mesh, [{ type: 'face', id: 9 }])).toBeNull()
})
