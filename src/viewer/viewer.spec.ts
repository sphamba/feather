import { readFileSync } from 'node:fs'
import { initSync, load_stl } from '@wasm'
import { afterEach, expect, it, vi } from 'vitest'
import { bounds, toMesh } from '../mesh'
import { Camera } from './camera'
import type { Result } from './result'
import type { LabelAnchor } from './viewer'
import { sliceCap } from './slice'

const noop = () => undefined
const resizeEntry = (width: number, height: number) =>
  ({ contentRect: { width, height } }) as ResizeObserverEntry

afterEach(() => vi.unstubAllGlobals())

it('initializes attributes and refits with the current rotation after a real resize', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', () => ({ addEventListener: noop }))
  vi.stubGlobal('devicePixelRatio', 2)
  let resizeObserver: ResizeObserverCallback | undefined
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(callback: ResizeObserverCallback) {
        resizeObserver = callback
      }
      observe = noop
      disconnect = noop
    },
  )
  const { Viewer } = await import('./viewer')
  const gl = new Proxy(
    {
      vertexAttribI4ui: vi.fn<(...args: unknown[]) => void>(),
      createProgram: () => ({}),
      createShader: () => ({}),
      getShaderParameter: () => true,
      getProgramParameter: (_program: unknown, parameter: unknown) =>
        parameter === WebGL2RenderingContext.ACTIVE_UNIFORMS ? 0 : true,
      createVertexArray: () => ({}),
      createTexture: () => ({}),
    },
    { get: (target, key) => Reflect.get(target, key) ?? noop },
  )
  const canvas = {
    getContext: () => gl,
    addEventListener: noop,
    width: 400,
    height: 300,
  } as unknown as HTMLCanvasElement

  const viewer = new Viewer(canvas, noop)

  expect(gl.vertexAttribI4ui).toHaveBeenCalledOnce()
  expect(gl.vertexAttribI4ui).toHaveBeenCalledWith(5, 0, 0, 0, 0)
  const fit = vi.fn<(preserveRotation?: boolean) => void>()
  const resize = vi.fn<() => void>()
  viewer['fit'] = fit
  viewer['resize'] = resize
  resizeObserver!([resizeEntry(200, 150)], {} as ResizeObserver)
  expect(fit).not.toHaveBeenCalled()
  expect(resize).toHaveBeenCalledOnce()

  resizeObserver!([resizeEntry(200, 100)], {} as ResizeObserver)
  expect(canvas.width).toBe(400)
  expect(canvas.height).toBe(200)
  expect(viewer['camera'].aspect).toBe(2)
  expect(fit).toHaveBeenCalledOnce()
  expect(fit).toHaveBeenCalledWith(true)
  expect(resize).toHaveBeenCalledTimes(2)
  viewer.dispose()
})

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

async function zoneViewer() {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const gl = {
    getParameter: vi.fn<() => number>(() => 2),
    createTexture: vi.fn<() => object>(() => ({})),
    deleteTexture: noop,
    bindTexture: noop,
    texStorage2D: vi.fn<(...args: unknown[]) => void>(),
    texParameteri: noop,
    texSubImage2D: vi.fn<(...args: unknown[]) => void>(),
    pixelStorei: noop,
    uniform1i: vi.fn<(...args: unknown[]) => void>(),
  }
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    gl,
    partMesh: {
      positions: new Float32Array([
        0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0,
      ]),
      indices: new Uint32Array([0, 1, 2, 3, 4, 5, 6, 7, 8]),
      edgePositions: new Float32Array([0, 0, 0, 1, 0, 0, 1, 0, 0, 1, 1, 0]),
      edgeIds: new Uint32Array([0, 0, 0, 0]),
      triangleFace: new Uint32Array([0, 0, 0]),
      vertexPositions: new Float32Array([0, 0, 0]),
    },
    supports: [],
    loads: [],
    highlight: [],
    loadMaskSize: [1, 1],
    loadSegmentsSize: [1, 1],
    request: noop,
  }) as InstanceType<typeof Viewer>
  return { viewer, gl }
}

it('pads the selected zone upload and stores the radius per segment', async () => {
  const { viewer, gl } = await zoneViewer()

  viewer.setHighlight([{ type: 'edge', id: 0, color: 'load' }], '', 0.2)
  viewer.setHighlight([{ type: 'edge', id: 0, color: 'load' }], '', 0.4)

  expect(gl.createTexture).toHaveBeenCalledTimes(2)
  expect(gl.texStorage2D).toHaveBeenCalledTimes(2)
  expect(gl.texSubImage2D).toHaveBeenCalledTimes(4)
  expect(gl.texStorage2D.mock.calls[0]!.slice(-2)).toEqual([2, 2])
  const maskUpload = gl.texSubImage2D.mock.calls[2]!
  expect(maskUpload[maskUpload.length - 1]).toEqual(new Uint8Array([1, 1, 1, 0]))
  const segmentUpload = gl.texSubImage2D.mock.calls[3]!
  expect(segmentUpload[segmentUpload.length - 1]).toEqual(
    new Float32Array([0, 0, 0, 0.4, 1, 0, 0, 1, 1, 0, 0, 0.4, 1, 1, 0, 1]),
  )
  const uniforms = {
    uLoadRegionOn: {},
    uLoadSegmentCount: {},
  } as unknown as Record<string, WebGLUniformLocation>
  viewer['loadRegionUniforms'](uniforms, true)
  expect(gl.uniform1i).toHaveBeenCalledWith(uniforms.uLoadSegmentCount, 2)
})

it('keeps every applied zone with its radius and kind when nothing is selected', async () => {
  const { viewer, gl } = await zoneViewer()
  Object.assign(viewer, {
    supports: [
      { id: 1, kind: 'fixed', target: { type: 'edge', ids: [0] }, radius: 0.2 },
      { id: 2, kind: 'rests', target: { type: 'vertex', ids: [0] }, radius: 0.3 },
      { id: 3, kind: 'fixed', target: { type: 'face', ids: [0] } },
    ],
    loads: [{ id: 4, kind: 'force', target: { type: 'edge', ids: [0] }, radius: 0.5, unit: 'N' }],
  })

  viewer['updateLoadRegion']()

  const [mask, segments] = gl.texSubImage2D.mock.calls.map((call) => call[call.length - 1])
  expect(mask).toEqual(new Uint8Array([14, 14, 14, 0]))
  expect(Array.from(segments as Float32Array).slice(0, 40)).toEqual(
    [
      [0, 0, 0, 0.2, 1, 0, 0, 2],
      [1, 0, 0, 0.2, 1, 1, 0, 2],
      [0, 0, 0, 0.3, 0, 0, 0, 4],
      [0, 0, 0, 0.5, 1, 0, 0, 8],
      [1, 0, 0, 0.5, 1, 1, 0, 8],
    ]
      .flat()
      .map(Math.fround),
  )
  expect(viewer['loadSegmentCount']).toBe(5)
})

it('fits the plate preview to the part with a margin and follows new part bounds', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const camera = new Camera()
  camera.aspect = 1.5
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    camera,
    options: { plate: true },
    partBox: [
      [-2, -1, 0],
      [4, 3, 6],
    ],
    plateBox: [
      [-50, -50, -5],
      [50, 50, 0],
    ],
    request: noop,
  }) as InstanceType<typeof Viewer>
  const withoutMargin = new Camera()
  withoutMargin.aspect = camera.aspect

  viewer['setBox']()
  withoutMargin.fit([-2, -1, 0], [4, 3, 6])

  expect(camera.target).toEqual([1, 1, 3])
  expect(camera.radius).toBeCloseTo(Math.hypot(6, 4, 6) / 2)
  expect(camera.dist).toBeCloseTo(withoutMargin.dist * 1.1)
  camera.yaw = 0.4
  camera.pitch = -0.3
  viewer['partBox'] = [
    [8, 10, 0],
    [14, 22, 4],
  ]
  viewer['setBox'](true)
  expect(camera.target).toEqual([11, 16, 2])
  expect(camera.yaw).toBe(0.4)
  expect(camera.pitch).toBe(-0.3)
})

it('turns the camera the least toward the target normal and pans the anchor into the free area', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const camera = new Camera()
  camera.aspect = 800 / 600
  camera.fit([0, 0, 0], [2, 2, 2])
  const { yaw, dist } = camera
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    camera,
    canvas: { clientWidth: 800, clientHeight: 600 },
    options: {},
    rotation: [1, 0, 0, 0, 1, 0, 0, 0, 1],
    reducedMotion: { matches: true },
    partBox: [
      [0, 0, 0],
      [2, 2, 2],
    ],
    partMesh: {
      positions: new Float32Array([0, 0, 0, 0, 1, 0, 1, 0, 0]),
      indices: new Uint32Array([0, 1, 2]),
      faceIds: new Uint32Array([0, 0, 0]),
      triangleFace: new Uint32Array([0]),
      faceCount: 1,
      edgePositions: new Float32Array(),
      edgeIds: new Uint32Array(),
      vertexPositions: new Float32Array([2, 2, 1]),
    },
    request: noop,
    updateArrows: vi.fn<() => void>(),
  }) as InstanceType<typeof Viewer>
  const angle = (normal: number[]) => {
    const { yaw: y, pitch: p } = camera
    const back = [Math.cos(p) * Math.cos(y), Math.cos(p) * Math.sin(y), Math.sin(p)]
    return (
      (Math.acos(back.reduce((sum, value, axis) => sum + value * normal[axis]!, 0)) * 180) / Math.PI
    )
  }
  const anchor = (point: number[]) => {
    const { x, y } = camera.project(point, 800, 600)
    return [x, y]
  }

  viewer.turnTo({ type: 'face', ids: [0] }, { x: 0, y: 0, w: 400, h: 600 })
  viewer['stepTurn']()
  expect(camera.yaw).toBe(yaw)
  expect(angle([0, 0, -1])).toBeCloseTo(45)
  anchor([1 / 3, 1 / 3, 0]).forEach((value, axis) => expect(value).toBeCloseTo([200, 300][axis]!))
  expect(camera.dist).toBe(dist)
  expect(viewer['turn']).toBeUndefined()
  expect(viewer['updateArrows']).toHaveBeenCalledTimes(1)

  camera.yaw = -Math.PI / 4
  camera.pitch = Math.PI / 6
  viewer.turnTo({ type: 'vertex', ids: [0] })
  viewer['stepTurn']()
  expect(angle([Math.SQRT1_2, Math.SQRT1_2, 0])).toBeCloseTo(45)
  anchor([2, 2, 1]).forEach((value, axis) => expect(value).toBeCloseTo([400, 300][axis]!))
  expect(camera.dist).toBe(dist)

  camera.yaw = Math.PI / 4
  camera.pitch = Math.PI / 9
  camera.target = [1, 1, 1]
  viewer.turnTo({ type: 'vertex', ids: [0] })
  expect(viewer['turn']).toBeUndefined()
  expect([camera.yaw, camera.pitch, camera.target]).toEqual([Math.PI / 4, Math.PI / 9, [1, 1, 1]])
})

it('clips with the same warped position used for the surface draw', () => {
  const vertex = readFileSync('src/viewer/shaders/mesh.vert.glsl', 'utf8')
  const fragment = readFileSync('src/viewer/shaders/mesh.frag.glsl', 'utf8')
  expect(vertex).toContain('vClipPosition = position + uDeformation * displacement;')
  expect(vertex).toContain('vec4(vClipPosition, 1.0)')
  expect(fragment).toContain('dot(vClipPosition, uClip.xyz)')
})

it('reads depth and float data through highp samplers', () => {
  for (const [file, name] of [
    ['gtao.frag.glsl', 'uDepth'],
    ['blur.frag.glsl', 'uDepth'],
    ['mesh.frag.glsl', 'uLoadSegments'],
  ])
    expect(readFileSync(`src/viewer/shaders/${file}`, 'utf8')).toContain(
      `uniform highp sampler2D ${name};`,
    )
})

it('uses analytic capsule and sphere coverage with exact depth and preserves arrows', () => {
  const common = readFileSync('src/viewer/shaders/impostor-common.glsl', 'utf8')
  const edgeVertex = readFileSync('src/viewer/shaders/edge.vert.glsl', 'utf8')
  const edgeFragment = readFileSync('src/viewer/shaders/edge.frag.glsl', 'utf8')
  const vertexShader = readFileSync('src/viewer/shaders/vertex.vert.glsl', 'utf8')
  const vertexFragment = readFileSync('src/viewer/shaders/vertex.frag.glsl', 'utf8')
  const pickFragment = readFileSync('src/viewer/shaders/pick-impostor.frag.glsl', 'utf8')
  const arrowVertex = readFileSync('src/viewer/shaders/arrow.vert.glsl', 'utf8')
  const viewer = readFileSync('src/viewer/viewer.ts', 'utf8')

  expect(common).toContain('fwidth(signedDistance)')
  expect(common).toContain('gl_FragDepth = 0.5 * clip.z / clip.w + 0.5')
  expect(edgeFragment).toContain('capsuleHit(origin, direction, vA, vB, vRadius)')
  expect(vertexFragment).toContain('sphereHit(origin, direction, vA, vRadius)')
  expect(edgeFragment).toContain('float opacity = (uXray ? 0.35 : 1.0) * alpha;')
  expect(vertexFragment).toContain('float opacity = (uXray && !uMarker ? 0.35 : 1.0) * alpha;')
  expect(edgeFragment).toContain('color = vec4(rgb * opacity, opacity);')
  expect(vertexFragment).toContain('color = vec4(rgb * opacity, opacity);')
  expect(pickFragment).toContain('writeHitDepth(surface)')
  expect(edgeVertex).not.toContain('gl_Position.z -=')
  expect(vertexShader).not.toContain('uPickOffset')
  expect(arrowVertex).toContain('vLength = 2.0 * len / uWidth')
  expect(readFileSync('src/viewer/shaders/arrow.frag.glsl', 'utf8')).toContain(
    'float head = vLength - min(uHeadSize, uHeadFraction * vLength);',
  )
  expect(readFileSync('src/viewer/render.ts', 'utf8')).toContain(
    'const DISPLACEMENT_HEAD_FRACTION = 0.3',
  )
  expect(viewer).toContain('this.program(arrowVert, arrowFrag)')
  expect(viewer.match(/impostor\(pickImpostorFrag\)/g)).toHaveLength(2)
})

it('draws hidden box size lines at 30% alpha and visible lines opaque', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  vi.stubGlobal('devicePixelRatio', 2)
  const { Viewer } = await import('./viewer')
  const GL = WebGL2RenderingContext
  const vao = {}
  const buffer = {}
  const draws: unknown[][] = []
  let color: number[] = []
  let blend: unknown[] = []
  let blended = false
  let depth: unknown
  let depthWrite: unknown = true
  let width: unknown
  let viewport: unknown[] = []
  const gl = new Proxy(
    {
      createVertexArray: () => vao,
      createBuffer: () => buffer,
      bufferData: vi.fn<(...args: unknown[]) => void>(),
      uniformMatrix4fv: vi.fn<(...args: unknown[]) => void>(),
      enable: (value: unknown) => {
        if (value === GL.BLEND) blended = true
      },
      disable: (value: unknown) => {
        if (value === GL.BLEND) blended = false
      },
      blendFunc: (...values: unknown[]) => (blend = values),
      depthMask: (value: unknown) => (depthWrite = value),
      depthFunc: (value: unknown) => (depth = value),
      uniform1f: (location: unknown, value: unknown) => {
        if (location === u.uWidth) width = value
      },
      uniform2f: (_location: unknown, ...values: unknown[]) => (viewport = values),
      uniform4f: (_location: unknown, ...values: number[]) => (color = values),
      drawArraysInstanced: (mode: unknown, first: unknown, count: unknown, instances: unknown) =>
        draws.push([
          mode,
          first,
          count,
          instances,
          [...color],
          depth,
          [...blend],
          width,
          depthWrite,
        ]),
    },
    { get: (target, key) => Reflect.get(target, key) ?? noop },
  )
  const u = {
    uView: {},
    uProj: {},
    uInvProj: {},
    uViewport: {},
    uWidth: {},
    uEntityState: {},
    uStateOffset: {},
    uXray: {},
    uFlatColor: {},
  }
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    gl,
    canvas: { width: 200, height: 100 },
    entityTexture: {},
    options: {},
    layerStep: 0,
    partBox: [
      [0, 0, 0],
      [2, 2, 2],
    ],
    programs: { edge: { program: {}, u } },
  }) as InstanceType<typeof Viewer>
  const view = new Float32Array(16)
  const proj = new Float32Array(16)
  const invProj = new Float32Array(16)

  viewer['drawBoxLines'](view, proj, invProj)

  expect(gl.bufferData).toHaveBeenCalledWith(
    GL.ARRAY_BUFFER,
    new Float32Array([
      0, -0.1, -0.1, 2, -0.1, -0.1, -0.1, 0, -0.1, -0.1, 2, -0.1, -0.1, -0.1, 0, -0.1, -0.1, 2,
    ]),
    GL.DYNAMIC_DRAW,
  )
  expect(gl.uniformMatrix4fv.mock.calls).toEqual([
    [u.uView, false, view],
    [u.uProj, false, proj],
    [u.uInvProj, false, invProj],
  ])
  expect(viewport).toEqual([200, 100])
  expect(draws).toEqual([
    [
      GL.TRIANGLES,
      0,
      6,
      3,
      [24 / 255, 33 / 255, 43 / 255, 0.3],
      GL.GREATER,
      [GL.ONE, GL.ONE_MINUS_SRC_ALPHA],
      6,
      false,
    ],
    [
      GL.TRIANGLES,
      0,
      6,
      3,
      [24 / 255, 33 / 255, 43 / 255, 1],
      GL.LEQUAL,
      [GL.ONE, GL.ONE_MINUS_SRC_ALPHA],
      6,
      false,
    ],
  ])
  expect(color).toEqual([0, 0, 0, 0])
  expect(depth).toBe(GL.LESS)
  expect(depthWrite).toBe(false)
  expect(blended).toBe(false)

  viewer['layerStep'] = 1
  viewer['drawBoxLines'](view, proj, invProj)
  expect(draws).toHaveLength(2)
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

it('orbits the camera without moving the slice when a drag starts on the plane', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const canvas = document.createElement('canvas')
  canvas.width = 800
  canvas.height = 600
  canvas.setPointerCapture = vi.fn<(pointerId: number) => void>()
  const camera = new Camera()
  camera.aspect = canvas.width / canvas.height
  camera.fit([0, 0, 0], [1, 1, 1])
  const settings = { on: true, axis: 'z' as const, offset: 0.25, flip: false }
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    canvas,
    camera,
    options: {},
    reducedMotion: { addEventListener: noop },
    events: new AbortController(),
    pointers: new Map(),
    picking: false,
    hover: null,
    request: vi.fn<() => void>(),
    slice: { settings },
  }) as InstanceType<typeof Viewer>
  viewer['listen']()
  const point = camera.project([0.5, 0.5, settings.offset], canvas.width, canvas.height)
  const yaw = camera.yaw
  const pitch = camera.pitch

  canvas.dispatchEvent(
    new MouseEvent('pointerdown', { clientX: point.x, clientY: point.y, button: 0 }),
  )
  canvas.dispatchEvent(
    new MouseEvent('pointermove', {
      clientX: point.x + 20,
      clientY: point.y + 10,
      buttons: 1,
    }),
  )

  expect(settings.offset).toBe(0.25)
  expect(camera.yaw).not.toBe(yaw)
  expect(camera.pitch).not.toBe(pitch)
})

it('keeps both cap passes unbiased and offsets only the blended slice plane fill', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', () => ({ matches: false }))
  vi.stubGlobal('devicePixelRatio', 1)
  vi.resetModules()
  const { Viewer } = await import('./viewer')
  const GL = WebGL2RenderingContext
  const capVao = {}
  const planeVao = {}
  const offsets: number[][] = []
  const states: [string, unknown][] = []
  const inverseMatrices: unknown[] = []
  const draws: unknown[][] = []
  const instancedStates: unknown[][] = []
  let vao: unknown
  let color: number[] = []
  let depth: unknown
  let blend: unknown[] = []
  let blended = false
  let width: unknown
  let offset = false
  const gl = new Proxy(
    {
      polygonOffset: (...args: number[]) => offsets.push(args),
      depthMask: (value: unknown) => states.push(['mask', value]),
      uniformMatrix4fv: (location: unknown, _transpose: unknown, value: unknown) => {
        if (location === inverseUniform) inverseMatrices.push(value)
      },
      bindVertexArray: (value: unknown) => (vao = value),
      uniform4f: (_location: unknown, ...values: number[]) => (color = values),
      depthFunc: (value: unknown) => (depth = value),
      blendFunc: (...values: unknown[]) => (blend = values),
      enable: (value: unknown) => {
        if (value === GL.BLEND) blended = true
        if (value === GL.POLYGON_OFFSET_FILL) offset = true
        if (value === GL.SAMPLE_ALPHA_TO_COVERAGE) states.push(['coverage', true])
      },
      disable: (value: unknown) => {
        if (value === GL.BLEND) blended = false
        if (value === GL.POLYGON_OFFSET_FILL) offset = false
        if (value === GL.SAMPLE_ALPHA_TO_COVERAGE) states.push(['coverage', false])
      },
      lineWidth: (value: unknown) => (width = value),
      drawArraysInstanced: () =>
        instancedStates.push([[...blend], blended, states.map((state) => [...state])]),
      drawArrays: (mode: unknown, first: unknown, count: unknown) =>
        draws.push([
          vao,
          mode,
          first,
          count,
          [...color],
          depth,
          [...blend],
          blended,
          width,
          offset,
        ]),
    },
    { get: (target, key) => Reflect.get(target, key) ?? noop },
  )
  const inverseUniform = {}
  const program = { program: {}, u: { uInvProj: inverseUniform } }
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    canvas: { width: 1, height: 1 },
    gl,
    camera: new Camera(),
    options: {},
    anchors: [],
    targets: { textures: [], framebuffers: [] },
    mesh: { vaos: [{}, {}, {}], indexCount: 0, edgeCount: 0, vertexCount: 0 },
    volumeMesh: { vaos: [{}], resultBuffers: [{}, {}], indexCount: 0, lineCount: 0 },
    programs: new Proxy({}, { get: () => program }),
    entityTexture: {},
    colorMap: {},
    rotation: [1, 0, 0, 0, 1, 0, 0, 0, 1],
    deformation: 0,
    layerDirection: [0, 0, 1],
    layerStep: 0,
    layerPitch: 0.4,
    layerOrigin: 0,
    modeShape: null,
    stateOffset: { edge: 0 },
    showEdges: true,
    picking: false,
    supports: [],
    highlight: [],
    slice: {},
    sliceGpu: { capVao, planeVao, capCount: 3 },
    resultMarkers: [],
    onMarkerMove: noop,
  }) as InstanceType<typeof Viewer>

  viewer['draw']()

  expect(offsets).toEqual([[1, 1]])
  expect(instancedStates[0]).toEqual([
    [GL.ONE, GL.ONE_MINUS_SRC_ALPHA],
    true,
    [
      ['mask', false],
      ['mask', true],
    ],
  ])
  expect(states).toEqual([
    ['mask', false],
    ['mask', true],
    ['coverage', false],
    ['mask', false],
    ['mask', true],
  ])
  expect(inverseMatrices[0]).toEqual(viewer['camera'].projection()[1])
  const caps = draws.filter((call) => call[0] === capVao)
  expect(caps.map((call) => call.slice(1, 4))).toEqual([
    [GL.TRIANGLES, 0, 3],
    [GL.TRIANGLES, 0, 3],
  ])
  expect(caps.every((call) => call[9] === false)).toBe(true)
  const plane = draws.filter((call) => call[0] === planeVao)
  expect(plane.map((call) => call.slice(1))).toEqual([
    [
      GL.TRIANGLES,
      0,
      6,
      [0.2, 0.65, 0.95, 0.15],
      GL.LESS,
      [GL.SRC_ALPHA, GL.ONE_MINUS_SRC_ALPHA],
      true,
      2,
      true,
    ],
    [
      GL.LINES,
      6,
      8,
      [0.2, 0.65, 0.95, 0.9],
      GL.LEQUAL,
      [GL.SRC_ALPHA, GL.ONE_MINUS_SRC_ALPHA],
      true,
      2,
      false,
    ],
  ])
})

it('picks cube vertex 5 through pointer hover and click with a compatible entity-state sampler', async () => {
  vi.stubGlobal(
    'WebGL2RenderingContext',
    new Proxy({}, { get: (_, key) => (key === 'TEXTURE0' ? 33984 : key) }),
  )
  vi.stubGlobal('matchMedia', () => ({ matches: false }))
  vi.stubGlobal('devicePixelRatio', 1)
  vi.resetModules()
  const { Viewer } = await import('./viewer')
  initSync({ module: readFileSync('crates/core/pkg/feather_core_bg.wasm') })
  const part = toMesh(
    load_stl(new Uint8Array(readFileSync('crates/core/tests/data/cube_ascii.stl'))),
  )
  const canvas = document.createElement('canvas')
  canvas.width = 800
  canvas.height = 600
  canvas.setPointerCapture = vi.fn<(pointerId: number) => void>()
  vi.spyOn(canvas, 'getBoundingClientRect').mockReturnValue({
    left: 0,
    top: 0,
    width: 800,
    height: 600,
  } as DOMRect)
  const camera = new Camera()
  camera.aspect = canvas.width / canvas.height
  camera.fit(...bounds(part.positions))
  const pickFace = { program: 'face', u: {} }
  const pickEdge = { program: 'edge', u: { uInvProj: {}, uCapsule: {}, uWidth: {} } }
  const entityStateUniform = {}
  const pickVertex = {
    program: 'vertex',
    u: {
      uEntityState: entityStateUniform,
      uInvProj: {},
      uCapsule: {},
      uWidth: {},
      uHotWidth: {},
      uSizeByState: {},
    },
  }
  const floatTexture = {}
  const entityTexture = {}
  const pixel = new Uint32Array(4)
  const texture0 = WebGL2RenderingContext.TEXTURE0
  const textures = new Map<number, unknown>([[texture0, floatTexture]])
  let activeUnit = texture0 + 1
  let currentProgram: unknown
  let samplerUnit = 0
  const widths: unknown[][] = []
  const modes: unknown[][] = []
  const inverseMatrices: unknown[][] = []
  const depthFunctions: unknown[] = []
  const gl = {
    bindFramebuffer: noop,
    viewport: noop,
    enable: noop,
    clearBufferuiv: () => pixel.fill(0),
    clear: noop,
    useProgram: (program: unknown) => (currentProgram = program),
    uniformMatrix4fv: (location: unknown, _transpose: unknown, value: unknown) => {
      if (location === pickEdge.u.uInvProj || location === pickVertex.u.uInvProj)
        inverseMatrices.push([location, value])
    },
    uniform2f: noop,
    uniform1f: (location: unknown, value: unknown) => widths.push([location, value]),
    uniform1ui: noop,
    uniform1i: (location: unknown, unit: number) => {
      modes.push([location, unit])
      if (location === entityStateUniform) samplerUnit = unit
    },
    activeTexture: (unit: number) => (activeUnit = unit),
    bindTexture: (_target: number, texture: unknown) => textures.set(activeUnit, texture),
    bindVertexArray: noop,
    drawElements: () => (pixel[0] = 4),
    drawArraysInstanced: () => {
      if (currentProgram !== pickVertex.program) return
      if (textures.get(texture0 + samplerUnit) !== entityTexture) return
      pixel[0] = (2 << 30) | 6
    },
    depthFunc: (value: unknown) => depthFunctions.push(value),
    readPixels: (...args: unknown[]) => (args[args.length - 1] as Uint32Array).set(pixel),
    disable: noop,
    pixelStorei: noop,
    texSubImage2D: noop,
  }
  const onHover = vi.fn<(...args: unknown[]) => void>()
  const onSelect = vi.fn<(...args: unknown[]) => void>()
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    canvas,
    gl,
    camera,
    onSelect,
    options: { onHover },
    targets: { framebuffers: [] },
    mesh: {
      vaos: [{}, {}, {}],
      indexCount: part.indices.length,
      edgeCount: part.edgeCount,
      vertexCount: part.vertexPositions.length / 3,
    },
    partMesh: part,
    updateMarker: noop,
    programs: { pickFace, pickEdge, pickVertex },
    rotation: [1, 0, 0, 0, 1, 0, 0, 0, 1],
    deformation: 0,
    modeShape: null,
    modeStarted: 0,
    reducedMotion: { addEventListener: noop, matches: true },
    entityTexture,
    entityState: new Uint8Array(part.faceCount + part.edgeCount + part.vertexPositions.length / 3),
    entityTextureSize: [part.faceCount + part.edgeCount + part.vertexPositions.length / 3, 1],
    stateCount: {
      face: part.faceCount,
      edge: part.edgeCount,
      vertex: part.vertexPositions.length / 3,
    },
    stateOffset: {
      face: 0,
      edge: part.faceCount,
      vertex: part.faceCount + part.edgeCount,
    },
    supports: [],
    selected: { type: 'face', ids: [] },
    highlight: [],
    request: noop,
    picking: true,
    hover: null,
    pointers: new Map(),
    events: new AbortController(),
  }) as InstanceType<typeof Viewer>
  viewer['listen']()
  const point = Array.from(part.vertexPositions.subarray(15, 18))
  const { x, y } = camera.project(point, canvas.width, canvas.height)

  vi.useFakeTimers()
  canvas.dispatchEvent(new MouseEvent('pointermove', { clientX: x, clientY: y }))
  vi.advanceTimersToNextFrame()
  vi.useRealTimers()
  const hovered = viewer['hover']
  canvas.dispatchEvent(new MouseEvent('pointerdown', { clientX: x, clientY: y, button: 0 }))
  canvas.dispatchEvent(new MouseEvent('pointerup', { clientX: x, clientY: y, button: 0 }))

  expect(onSelect).toHaveBeenCalledWith(
    { type: 'vertex', id: 5 },
    false,
    expect.objectContaining({ screen: [x, y] }),
  )
  expect(onHover).toHaveBeenCalledWith({ type: 'vertex', id: 5 })
  expect(hovered).toEqual({ type: 'vertex', id: 5 })
  expect(widths).toEqual(
    expect.arrayContaining([
      [pickEdge.u.uWidth, 4],
      [pickVertex.u.uWidth, 12],
      [pickVertex.u.uHotWidth, 16],
    ]),
  )
  expect(modes).toEqual(
    expect.arrayContaining([
      [pickEdge.u.uCapsule, 1],
      [pickVertex.u.uCapsule, 0],
      [pickVertex.u.uSizeByState, 1],
    ]),
  )
  expect(inverseMatrices).toEqual(
    expect.arrayContaining([
      [pickEdge.u.uInvProj, camera.projection()[1]],
      [pickVertex.u.uInvProj, camera.projection()[1]],
    ]),
  )
  expect(depthFunctions).toContain(WebGL2RenderingContext.LEQUAL)
})

it('uses permanent displacement only for plastic warp, preserves buckling warp and uploads a new result', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const gl = {
    bindVertexArray: noop,
    disableVertexAttribArray: noop,
    deleteBuffer: noop,
    createBuffer: vi.fn<() => object>(() => ({})),
    bindBuffer: noop,
    bufferData: vi.fn<(...args: unknown[]) => void>(),
    enableVertexAttribArray: noop,
    vertexAttribPointer: noop,
    bindTexture: noop,
    texSubImage2D: noop,
  }
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    gl,
    resultFields: null,
    volumeMesh: {
      vaos: [{}],
      resultBuffers: [],
      lineDisplacement: {},
      surfaceNodes: new Uint32Array([0]),
      nodeCount: 1,
    },
    modeShape: null,
    field: 'plasticStrain',
    fieldMax: 1,
    resultMax: 1,
    partBox: [
      [0, 0, 0],
      [10, 0, 0],
    ],
    request: noop,
  }) as InstanceType<typeof Viewer>
  const displacement = new Float32Array([1, 2, 3])
  const permanentDisplacement = new Float32Array([4, 5, 6])
  const deformation = new Float32Array([2])
  const stress = new Float32Array([3])
  const stressUsage = new Float32Array([0.3])
  const plasticStrain = new Float32Array([4])
  const safetyFactor = new Float32Array([5])
  const fields = {
    displacement,
    permanentDisplacement,
    deformation,
    stress,
    stressUsage,
    safetyFactor,
    plasticStrain,
  }
  const uploads = () => gl.bufferData.mock.calls.map((call) => call[1])

  viewer.setResult(fields)
  expect(uploads()).toEqual([permanentDisplacement, plasticStrain, permanentDisplacement])

  gl.bufferData.mockClear()
  viewer.setField('stress', 0.4)
  expect(uploads()).toEqual([displacement, stressUsage, displacement])

  gl.bufferData.mockClear()
  viewer.setField('deformation', 2)
  expect(uploads()).toEqual([displacement, deformation, displacement])

  gl.bufferData.mockClear()
  viewer.setField('safetyFactor', 1.5)
  expect(uploads()).toEqual([displacement, safetyFactor, displacement])

  gl.bufferData.mockClear()
  viewer.setField('plasticStrain', 4)
  expect(uploads()).toEqual([permanentDisplacement, plasticStrain, permanentDisplacement])

  gl.bufferData.mockClear()
  viewer.setModeShape({
    factors: new Float64Array([2]),
    modes: new Float32Array([0, 3, 4]),
  })
  const buckling = viewer['modeShape']!
  expect(buckling).not.toBeNull()
  expect(uploads()).toEqual([buckling.displacement, buckling.scalar, buckling.displacement])

  gl.bufferData.mockClear()
  viewer.setModeShape(null)
  expect(uploads()).toEqual([permanentDisplacement, plasticStrain, permanentDisplacement])

  viewer.setDeformation(5)
  gl.bufferData.mockClear()
  const next = { ...fields, permanentDisplacement: new Float32Array([7, 8, 9]) }
  viewer.setResult(next)
  viewer.setDeformation(5)
  expect(uploads()).toEqual([next.permanentDisplacement, plasticStrain, next.permanentDisplacement])
  expect(viewer['deformation']).toBe(5)
})

it('builds slice caps with field values and the selected displacement', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer } = await import('./viewer')
  const gl = {
    bindBuffer: noop,
    bufferData: vi.fn<(...args: unknown[]) => void>(),
  }
  const positions = new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1])
  const tets = new Uint32Array([0, 1, 2, 3, 0, 0, 0, 0, 0, 0])
  const volumeDisplacement = new Float32Array(12)
  const volumePermanentDisplacement = new Float32Array(12)
  for (let node = 0; node < 4; node++) {
    volumeDisplacement[node * 3] = 10
    volumeDisplacement[node * 3 + 1] = 10
    volumePermanentDisplacement[node * 3] = 1
    volumePermanentDisplacement[node * 3 + 1] = 1
  }
  const volumePlasticStrain = new Float32Array([0.1, 0.2, 0.3, 0.4])
  const stressComponents = new Float32Array(24)
  const wallFI = new Float32Array([1, 2, 3, 4])
  const coreFI = new Float32Array([5, 6, 7, 8])
  const result = {
    nodePositions: positions,
    mesh: { tets, rawTets: new Uint8Array([1]) },
    fi: new Float32Array(4).fill(20),
    wallFI,
    coreFI,
    volumeDisplacement,
    volumePermanentDisplacement,
    volumePlasticStrain,
    stressComponents,
  } as Result
  const slice = {
    settings: { on: true, axis: 'z' as const, offset: 0.25, flip: false },
    result,
    rotation: [1, 0, 0, 0, 1, 0, 0, 0, 1] as const,
  }
  const gpu = {
    buffers: [{}, {}, {}, {}],
    capCount: 0,
  }
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    gl,
    slice,
    sliceBox: [
      [0, 0, 0],
      [1, 1, 1],
    ],
    sliceGpu: gpu,
    modeShape: null,
    deformation: 1,
    unit: 'mm',
    field: 'plasticStrain',
  }) as InstanceType<typeof Viewer>
  const expected = (displacement: Float32Array, values: Float32Array) =>
    sliceCap(positions, tets, values, displacement, [0, 0, 0.25], [0, 0, 1], 1)

  viewer['updateCap']()
  expect(gl.bufferData.mock.calls[gl.bufferData.mock.calls.length - 3]![1]).toEqual(
    expected(volumePermanentDisplacement, volumePlasticStrain).positions,
  )

  viewer['field'] = 'deformation'
  viewer['updateCap']()
  const deformation = new Float32Array(4).fill(Math.hypot(10, 10))
  expect(gl.bufferData.mock.calls[gl.bufferData.mock.calls.length - 3]![1]).toEqual(
    expected(volumeDisplacement, deformation).positions,
  )

  viewer['field'] = 'stress'
  viewer['updateCap']()
  expect(gl.bufferData.mock.calls[gl.bufferData.mock.calls.length - 3]![1]).toEqual(
    expected(volumeDisplacement, new Float32Array(4)).positions,
  )

  viewer['field'] = 'safetyFactor'
  viewer['updateCap']()
  expect(gl.bufferData.mock.calls[gl.bufferData.mock.calls.length - 1]![1]).toEqual(
    expected(volumeDisplacement, wallFI).values,
  )

  result.mesh.rawTets[0] = 0
  viewer['updateCap']()
  expect(gl.bufferData.mock.calls[gl.bufferData.mock.calls.length - 1]![1]).toEqual(
    expected(volumeDisplacement, coreFI).values,
  )

  result.wallStressUsage = new Float32Array([0.1, 0.2, 0.3, 0.4])
  result.coreStressUsage = new Float32Array([0.5, 0.6, 0.7, 0.8])
  viewer['field'] = 'stress'
  result.mesh.rawTets[0] = 1
  viewer['updateCap']()
  expect(gl.bufferData.mock.calls[gl.bufferData.mock.calls.length - 1]![1]).toEqual(
    expected(volumeDisplacement, result.wallStressUsage).values,
  )
  result.mesh.rawTets[0] = 0
  viewer['updateCap']()
  expect(gl.bufferData.mock.calls[gl.bufferData.mock.calls.length - 1]![1]).toEqual(
    expected(volumeDisplacement, result.coreStressUsage).values,
  )
})

it('normalizes the selected buckling mode and uses its magnitude as the scalar', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { normalizedMode } = await import('./viewer')
  const mode = normalizedMode(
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

it('holds buckling modes still and animates vibration modes unless the user prefers reduced motion', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', vi.fn<() => void>())
  const { Viewer, normalizedMode } = await import('./viewer')
  const modal = { frequencies: new Float64Array([120]), modes: new Float32Array([0, 0, 2]) }
  expect(normalizedMode(modal, 0, 10)!.max).toBeCloseTo(1)
  const reducedMotion = { matches: false }
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    deformation: 0,
    modeStarted: 0,
    reducedMotion,
    modeShape: { animate: false },
  })
  const now = vi.spyOn(performance, 'now').mockReturnValue(400)
  expect(viewer['displayDeformation']()).toBe(1)
  viewer['modeShape'] = { animate: true }
  expect(viewer['displayDeformation']()).toBeCloseTo(1)
  now.mockReturnValue(1200)
  expect(viewer['displayDeformation']()).toBeCloseTo(-1)
  reducedMotion.matches = true
  expect(viewer['displayDeformation']()).toBe(1)
  now.mockRestore()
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

it('sends the surface point and screen position of a pick click and keeps the anchor', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  const { Viewer } = await import('./viewer')
  const canvas = document.createElement('canvas')
  canvas.setPointerCapture = noop
  const onSelect = vi.fn<(...args: unknown[]) => void>()
  const onAnchorMove = vi.fn<(...args: unknown[]) => void>()
  const request = vi.fn<() => void>()
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    canvas,
    gl: new Proxy({}, { get: () => noop }),
    hover: null,
    picking: true,
    pointers: new Map(),
    events: new AbortController(),
    reducedMotion: { addEventListener: noop },
    options: { onAnchorMove },
    onSelect,
    request,
    updateEntityState: noop,
    pick: (x: number) => (x < 100 ? { type: 'face', id: x } : null),
    surfacePoint: (x: number) => (x < 100 ? [x, 2, 3] : null),
    partMesh: {
      positions: new Float32Array([0, 0, 0, 2, 0, 0]),
      faceIds: new Uint32Array([0, 0]),
      edgePositions: new Float32Array(),
      edgeIds: new Uint32Array(),
      vertexPositions: new Float32Array([4, 5, 6]),
    },
  }) as InstanceType<typeof Viewer>
  viewer['listen']()
  const click = (clientX: number, shiftKey = false) => {
    canvas.dispatchEvent(new MouseEvent('pointerdown', { clientX, clientY: 7, button: 0 }))
    canvas.dispatchEvent(new MouseEvent('pointerup', { clientX, clientY: 7, button: 0, shiftKey }))
  }

  click(3)
  expect(onSelect).toHaveBeenLastCalledWith({ type: 'face', id: 3 }, false, {
    point: [3, 2, 3],
    screen: [3, 7],
  })
  click(200, true)
  expect(onSelect).toHaveBeenLastCalledWith(null, true, { point: null, screen: [200, 7] })

  viewer.setAnchor([1, 2, 3])
  expect(viewer['anchors']).toEqual([[1, 2, 3]])
  viewer.setAnchor(null, { type: 'vertex', ids: [0] })
  expect(viewer['anchors']).toEqual([[4, 5, 6]])
  viewer.setAnchor([1, 2, 3], { type: 'face', ids: [0] }, 0)
  expect(viewer['anchors']).toEqual([[1, 2, 3]])
  expect(onAnchorMove).not.toHaveBeenCalled()
  viewer.setAnchor(null)
  expect(viewer['anchors']).toEqual([])
  expect(onAnchorMove).toHaveBeenCalledWith([])
  expect(request).toHaveBeenCalledTimes(4)
})

it('puts one panel anchor on each target entity and the picked point on the clicked one', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  const { MAX_LEADERS, Viewer } = await import('./viewer')
  const faces = MAX_LEADERS + 2
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    options: {},
    request: noop,
    partMesh: {
      positions: new Float32Array(Array.from({ length: faces }, (_, id) => [id, 0, 0]).flat()),
      faceIds: Uint32Array.from({ length: faces }, (_, id) => id),
      edgePositions: new Float32Array(),
      edgeIds: new Uint32Array(),
      vertexPositions: new Float32Array(),
    },
  }) as InstanceType<typeof Viewer>

  viewer.setAnchor([9, 9, 9], { type: 'face', ids: [0, 1, 2] }, 1)
  expect(viewer['anchors']).toEqual([
    [9, 9, 9],
    [0, 0, 0],
    [2, 0, 0],
  ])
  viewer.setAnchor(
    [9, 9, 9],
    { type: 'face', ids: Array.from({ length: faces }, (_, id) => id) },
    faces - 1,
  )
  expect(viewer['anchors']).toHaveLength(MAX_LEADERS)
  expect(viewer['anchors'][0]).toEqual([9, 9, 9])
})

it('shows a hover point on the part under the cursor and hides it when the cursor leaves', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.useFakeTimers()
  const { Viewer } = await import('./viewer')
  const canvas = document.createElement('canvas')
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    canvas,
    gl: new Proxy({}, { get: () => noop }),
    hover: null,
    picking: true,
    pointers: new Map(),
    events: new AbortController(),
    reducedMotion: { addEventListener: noop },
    options: {},
    request: noop,
    updateEntityState: noop,
    pick: (x: number) => (x < 100 ? { type: 'face', id: x } : null),
    surfacePoint: (x: number) => [x, 2, 3],
  }) as InstanceType<typeof Viewer>
  viewer['listen']()
  const move = (clientX: number) => {
    canvas.dispatchEvent(new MouseEvent('pointermove', { clientX }))
    vi.advanceTimersToNextFrame()
  }

  move(3)
  expect(viewer['hover']).toEqual({ type: 'face', id: 3 })
  expect(viewer['hoverPoint']?.position).toEqual([3, 2, 3])
  move(200)
  expect(viewer['hoverPoint']).toBeUndefined()
  move(4)
  canvas.dispatchEvent(new MouseEvent('pointerleave'))
  expect(viewer['hover']).toBeNull()
  expect(viewer['hoverPoint']).toBeUndefined()
  vi.useRealTimers()
})

it('sends a label anchor per item and weak point and marks the anchors behind the part', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  const { Viewer } = await import('./viewer')
  const { identityRotation } = await import('@/orientation')
  const onLabels = vi.fn<(...args: unknown[]) => void>()
  const camera = new Camera()
  camera.dist = 10
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    canvas: document.createElement('canvas'),
    camera,
    rotation: identityRotation(),
    options: { onLabels },
    hidden: new Map(),
    hiddenAt: -Infinity,
    supports: [{ id: 1, kind: 'fixed', target: { type: 'vertex', ids: [0] } }],
    loads: [
      { id: 2, kind: 'force', unit: 'N', vector: [0, 0, -1], target: { type: 'vertex', ids: [1] } },
    ],
    resultMarkers: [{ position: [0, 0, -1.5] }, { position: [1, 0, -2] }],
    markerLabelPoints: [
      [0, 0, -0.5],
      [1, 0, -2.5],
    ],
    partMesh: {
      positions: new Float32Array([-9, -9, 0, 9, -9, 0, 0, 9, 0, -9, -9, -2, 9, -9, -2, 0, 9, -2]),
      indices: new Uint32Array([0, 1, 2, 3, 4, 5]),
      faceIds: new Uint32Array(3),
      edgePositions: new Float32Array(),
      edgeIds: new Uint32Array(),
      vertexPositions: new Float32Array([0, 0, 1, 0, 0, -1]),
    },
  }) as InstanceType<typeof Viewer>
  viewer['emitLabels']()
  expect(onLabels).toHaveBeenCalledOnce()
  const [labels] = onLabels.mock.calls[0]! as [{ id: number; hidden: boolean }[]]
  expect(labels.map(({ id, hidden }) => [id, hidden])).toEqual([
    [1, false],
    [2, true],
    [-2, false],
    [-3, true],
  ])
})

it('sends one label line end per target entity with its own ray test, up to the cap', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  const { MAX_LEADERS, Viewer } = await import('./viewer')
  const { identityRotation } = await import('@/orientation')
  const onLabels = vi.fn<(...args: unknown[]) => void>()
  const camera = new Camera()
  camera.dist = 10
  const many = Array.from({ length: MAX_LEADERS + 1 }, (_, id) => id + 2)
  const viewer = Object.assign(Object.create(Viewer.prototype), {
    canvas: document.createElement('canvas'),
    camera,
    rotation: identityRotation(),
    options: { onLabels },
    hidden: new Map(),
    hiddenAt: -Infinity,
    supports: [{ id: 1, kind: 'fixed', target: { type: 'vertex', ids: [0, 1] } }],
    loads: [
      { id: 2, kind: 'force', unit: 'N', vector: [0, 0, -1], target: { type: 'vertex', ids: [0] } },
      {
        id: 3,
        kind: 'force',
        unit: 'N',
        vector: [0, 0, -1],
        target: { type: 'vertex', ids: many },
      },
    ],
    resultMarkers: [],
    markerLabelPoints: [],
    partMesh: {
      positions: new Float32Array([-9, -9, 0, 9, -9, 0, 0, 9, 0]),
      indices: new Uint32Array([0, 1, 2]),
      faceIds: new Uint32Array(3),
      edgePositions: new Float32Array(),
      edgeIds: new Uint32Array(),
      vertexPositions: new Float32Array([0, 0, 1, 0, 0, -1, ...many.flatMap((id) => [id, 0, 1])]),
    },
  }) as InstanceType<typeof Viewer>
  viewer['emitLabels']()
  const [labels] = onLabels.mock.calls[0]! as [LabelAnchor[]]
  const [support, single, capped] = labels
  expect(support!.ends.map(({ hidden }) => hidden)).toEqual([false, true])
  expect(support!.hidden).toBe(false)
  const { x, y, visible, hidden } = single!
  expect(single!.ends).toEqual([{ x, y, visible, hidden }])
  expect(capped!.ends).toHaveLength(MAX_LEADERS)
})

it('moves the ghost along the free mode and removes it after 3 s', async () => {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.useFakeTimers()
  const { motionView, Viewer } = await import('./viewer')
  const identity = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])
  const slide = motionView(identity, [1, 0, 0, 0, 0, 0], [5, 5, 5], 2)
  expect(Array.from(slide.subarray(12))).toEqual([2, 0, 0, 1])
  const turn = motionView(identity, [0, 0, 0, 0, 0, Math.PI / 2], [1, 0, 0], 1)
  const moved = [0, 1, 2].map((row) => turn[row]! * 2 + turn[12 + row]!)
  expect(moved[0]).toBeCloseTo(1)
  expect(moved[1]).toBeCloseTo(1)

  const viewer = Object.assign(Object.create(Viewer.prototype), {
    partBox: [
      [0, 0, 0],
      [3, 4, 0],
    ],
    reducedMotion: { matches: true },
    request: vi.fn<() => void>(),
  }) as InstanceType<typeof Viewer>
  viewer.showMotion([0, 1, 0, 0, 0, 0], [0, 0, 0])
  expect(viewer['ghostView'](identity)![13]).toBeCloseTo(0.5)
  vi.advanceTimersByTime(3000)
  expect(viewer['ghostView'](identity)).toBeNull()
  vi.useRealTimers()
})

it('moves the surface displacement onto the mesh line nodes', async () => {
  const { nodeDisplacement } = await import('./viewer')
  const surface = new Float32Array([1, 2, 3, 4, 5, 6, 1, 2, 3])
  expect([...nodeDisplacement(surface, new Uint32Array([2, 0, 2]), 3)]).toEqual([
    4, 5, 6, 0, 0, 0, 1, 2, 3,
  ])
})

async function symbolViewer() {
  vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
  vi.stubGlobal('matchMedia', () => ({ addEventListener: noop }))
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe = noop
      disconnect = noop
    },
  )
  const posted: { generation: number }[] = []
  let onMessage: (event: { data: unknown }) => void = noop
  vi.stubGlobal(
    'Worker',
    class {
      addEventListener = (type: string, listener: typeof onMessage) => {
        if (type === 'message') onMessage = listener
      }
      postMessage = (data: { generation: number }) => posted.push(data)
      terminate = noop
    },
  )
  const { Viewer } = await import('./viewer')
  const canvas = document.createElement('canvas')
  canvas.getContext = (() =>
    new Proxy(
      {
        createProgram: () => ({}),
        createShader: () => ({}),
        getShaderParameter: () => true,
        getProgramParameter: (_program: unknown, parameter: unknown) =>
          parameter === WebGL2RenderingContext.ACTIVE_UNIFORMS ? 0 : true,
        createVertexArray: () => ({}),
        createTexture: () => ({}),
      },
      { get: (target, key) => Reflect.get(target, key) ?? noop },
    )) as never
  canvas.getBoundingClientRect = () => ({ left: 0, top: 0, width: 400, height: 300 }) as DOMRect
  const viewer = new Viewer(canvas, noop)
  Object.assign(viewer, {
    request: noop,
    updateEntityState: noop,
    updateLoadRegion: noop,
    partMesh: {},
  })
  const reply = (index: number, ghostPoints = new Float32Array()) =>
    onMessage({
      data: {
        generation: posted[index]!.generation,
        arrows: new Float32Array(),
        fixed: new Float32Array(6),
        other: new Float32Array(),
        displacement: new Float32Array(),
        marks: new Float32Array(),
        ghostFill: new Float32Array(),
        ghostLines: new Float32Array(),
        ghostPoints,
      },
    })
  return { viewer, canvas, posted, reply }
}

it('builds the symbols in a worker, debounces the zoom and drops a build that a zoom cancels', async () => {
  const { viewer, canvas, posted, reply } = await symbolViewer()
  const wheel = () =>
    canvas.dispatchEvent(new WheelEvent('wheel', { deltaY: 200, cancelable: true }))
  const setSupports = () =>
    viewer.setSupportsAndLoads(
      [{ id: 1, kind: 'fixed', target: { type: 'face', ids: [0] } }],
      [],
      [1, 0, 0, 0, 1, 0, 0, 0, 1],
      'mm',
    )
  vi.useFakeTimers()

  setSupports()
  expect(posted).toHaveLength(1)
  expect(viewer['glyphs']).toBeUndefined()
  reply(0)
  const glyphs = viewer['glyphs']
  expect(glyphs).toBeDefined()

  wheel()
  wheel()
  vi.advanceTimersByTime(150)
  wheel()
  vi.advanceTimersByTime(150)
  expect(posted).toHaveLength(1)
  vi.advanceTimersByTime(50)
  expect(posted).toHaveLength(2)
  expect(viewer['glyphs']).toBe(glyphs)

  wheel()
  reply(1)
  expect(viewer['glyphs']).toBe(glyphs)
  vi.advanceTimersByTime(200)
  expect(posted).toHaveLength(3)

  setSupports()
  expect(posted).toHaveLength(3)
  reply(2)
  expect(posted).toHaveLength(4)
  expect(viewer['glyphs']).toBe(glyphs)
  reply(3)
  expect(viewer['glyphs']).not.toBe(glyphs)

  wheel()
  setSupports()
  expect(posted).toHaveLength(5)
  reply(4)
  vi.advanceTimersByTime(200)
  expect(posted).toHaveLength(5)
  viewer.dispose()
  vi.useRealTimers()
})

it('clips to the symbols at once and frames them only on a fit, with the glyph size from the part', async () => {
  const { viewer, posted, reply } = await symbolViewer()
  const camera = viewer['camera']
  Object.assign(viewer, {
    partMesh: { positions: new Float32Array([0, 0, 0, 1, 1, 1]) },
    partBox: [
      [0, 0, 0],
      [1, 1, 1],
    ],
  })
  viewer['setBox']()
  const { target, dist, radius } = camera
  const loads = (rotation: number[]) => viewer.setSupportsAndLoads([], [], rotation as never, 'mm')

  loads([1, 0, 0, 0, 1, 0, 0, 0, 1])
  reply(posted.length - 1, new Float32Array([10, 0, 0]))
  expect(camera.clip![1][0]).toBe(10)
  expect(camera.target).toEqual(target)
  expect(camera.dist).toBe(dist)

  viewer['fit'](true)
  expect(camera.target[0]).toBeCloseTo(5)
  expect(camera.radius).toBe(radius)
  expect(camera.frameRadius).toBeGreaterThan(radius * 5)
  viewer['updateArrows']()
  expect((posted[posted.length - 1] as unknown as { glyphRadius: number }).glyphRadius).toBeCloseTo(
    radius,
  )
  reply(posted.length - 1, new Float32Array([10, 0, 0]))

  loads([0, -1, 0, 1, 0, 0, 0, 0, 1])
  reply(posted.length - 1, new Float32Array([0, -20, 0]))
  expect(camera.target[0]).toBeCloseTo(9.5)
  viewer.dispose()
})
