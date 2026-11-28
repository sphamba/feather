import { afterEach, expect, it, vi } from 'vitest'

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
