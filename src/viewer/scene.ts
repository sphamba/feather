import type { PartMesh } from '@/model/mesh'
import { identityRotation, usageToPart, type Rotation, type Vector3 } from '@/model/orientation'
import { Camera, type View } from './camera'
import type { ViewerOverlay } from './overlay/overlay'

const GL = WebGL2RenderingContext
export const stacked = window.matchMedia('(max-width: 960px)')
/** The box that holds both boxes. */
export const joinBoxes = (a?: [number[], number[]], b?: [number[], number[]]) =>
  a && b
    ? ([
        a[0].map((value, axis) => Math.min(value, b[0][axis]!)),
        a[1].map((value, axis) => Math.max(value, b[1][axis]!)),
      ] as [number[], number[]])
    : (a ?? b)
export const dot = (a: ArrayLike<number>, b: ArrayLike<number>) =>
  a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!

export type EntityType = 'face' | 'edge' | 'vertex'
export type EntityTarget = { type: EntityType; id: number }
export type EntitySelection = { type: EntityType; ids: number[] }
export type EntityHighlight = EntityTarget & { color?: 'support' | 'load' }
export type HighlightPosition = { x: number; y: number; visible: boolean; text: string }
type ScreenEnd = { x: number; y: number; visible: boolean; hidden: boolean }
export type LabelAnchor = ScreenEnd & { id: number; ends: ScreenEnd[] }

export interface Program {
  program: WebGLProgram
  u: Record<string, WebGLUniformLocation>
}

export interface Targets {
  textures: WebGLTexture[]
  renderbuffers: WebGLRenderbuffer[]
  framebuffers: WebGLFramebuffer[]
}

export interface GpuMesh {
  vaos: WebGLVertexArrayObject[]
  buffers: WebGLBuffer[]
  indexCount: number
  edgeCount: number
  vertexCount: number
}

export interface GpuVolumeMesh {
  vaos: WebGLVertexArrayObject[]
  buffers: WebGLBuffer[]
  resultBuffers: WebGLBuffer[]
  lineDisplacement: WebGLBuffer
  surfaceNodes: Uint32Array
  nodeCount: number
  indexCount: number
  lineCount: number
}

export interface GpuPlate {
  vao: WebGLVertexArrayObject
  buffers: WebGLBuffer[]
  indexCount: number
  linesVao: WebGLVertexArrayObject
  gridCount: number
  size: number
}

export function modelView(
  view: Float32Array,
  rotation: Rotation,
  offset = [0, 0, 0],
): Float32Array {
  const result = new Float32Array(16)
  for (let column = 0; column < 3; column++)
    for (let row = 0; row < 4; row++)
      result[column * 4 + row] =
        view[row]! * rotation[column]! +
        view[4 + row]! * rotation[3 + column]! +
        view[8 + row]! * rotation[6 + column]!
  for (let row = 0; row < 4; row++)
    result[12 + row] = offset.reduce(
      (sum, value, axis) => sum + view[axis * 4 + row]! * value,
      view[12 + row]!,
    )
  return result
}

export abstract class ViewerScene {
  protected gl: WebGL2RenderingContext
  protected camera = new Camera()
  protected programs!: Record<
    | 'mesh'
    | 'pickFace'
    | 'pickEdge'
    | 'pickVertex'
    | 'line'
    | 'edge'
    | 'vertex'
    | 'arrow'
    | 'gtao'
    | 'blur'
    | 'composite',
    Program
  >
  protected screen!: WebGLVertexArrayObject
  protected targets?: Targets
  protected mesh?: GpuMesh
  protected partMesh?: PartMesh
  protected volumeMesh?: GpuVolumeMesh
  protected plate?: GpuPlate
  protected plateLabel?: WebGLTexture
  protected plateBox?: [number[], number[]]
  protected partBox?: [number[], number[]]
  /** The usage box of all symbols: arrows, ghosts and support glyphs. */
  protected glyphBox?: [number[], number[]]
  /** The usage box of the force arrows of the result. */
  protected forceBox?: [number[], number[]]
  protected rotation: Rotation = identityRotation()
  protected symbolsStale = false
  protected capStale = false
  protected turn?: {
    start: number
    duration: number
    view?: [View, View]
    rotation: Rotation
    pivot: Vector3
    center: number[]
  }
  protected labelAnchors?: {
    id: number
    point: number[]
    ends: { point: number[]; at?: number[] }[]
  }[]
  protected surfaceCenter?: number[]
  protected hidden = new Map<number, boolean[]>()
  protected hiddenAt = -Infinity
  protected hiddenTimer = 0
  private box?: [number[], number[]]
  protected frame = 0
  protected lost = false

  constructor(
    protected canvas: HTMLCanvasElement,
    protected onSelect: (
      target: EntityTarget | null,
      toggle: boolean,
      hit: { point: number[] | null; screen: [number, number] },
    ) => void,
    protected options: {
      plate?: boolean
      onHover?: (target: EntityTarget | null) => void
      onHighlightMove?: (position: HighlightPosition | null) => void
      onOverlay?: (overlay: ViewerOverlay | null) => void
      onAnchorMove?: (positions: { x: number; y: number; visible: boolean }[]) => void
      onLabels?: (labels: LabelAnchor[], center: { x: number; y: number } | null) => void
    } = {},
  ) {
    const gl = canvas.getContext('webgl2', {
      antialias: false,
      premultipliedAlpha: true,
      alpha: true,
    })
    if (!gl) throw new Error('WebGL2 is not available. The 3D view cannot show the part.')
    this.gl = gl
    gl.vertexAttribI4ui(5, 0, 0, 0, 0)
  }

  protected abstract draw(): void

  protected setSize(width: number, height: number) {
    const canvas = this.canvas
    const nextWidth = Math.max(1, Math.round(width * devicePixelRatio))
    const nextHeight = Math.max(1, Math.round(height * devicePixelRatio))
    const changed = canvas.width !== nextWidth || canvas.height !== nextHeight
    canvas.width = nextWidth
    canvas.height = nextHeight
    this.camera.aspect = canvas.width / canvas.height
    if (changed) this.fit(true)
    this.resize()
  }

  /** Draws the view now and returns a WebP image of the part box, with the `width` and `height` in pixels. */
  snapshot(width = 200, height = 176) {
    const { canvas, partBox: box } = this
    const { clientWidth: cw, clientHeight: ch } = canvas
    if (!box || this.lost || !cw || !ch) return ''
    if (!this.targets) this.setSize(cw, ch)
    this.draw()
    const corners = [0, 1, 2, 3, 4, 5, 6, 7].map((i) =>
      this.camera.project(
        [0, 1, 2].map((axis) => box[(i >> axis) & 1]![axis]!),
        cw,
        ch,
      ),
    )
    const xs = corners.map((corner) => corner.x)
    const ys = corners.map((corner) => corner.y)
    const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)]
    const size = Math.max(x1 - x0, ((y1 - y0) * width) / height) * 1.1
    const k = canvas.width / cw
    const out = document.createElement('canvas')
    out.width = width
    out.height = height
    out
      .getContext('2d')
      ?.drawImage(
        canvas,
        ((x0 + x1) / 2 - size / 2) * k,
        ((y0 + y1) / 2 - (size * height) / width / 2) * k,
        size * k,
        ((size * height) / width) * k,
        0,
        0,
        width,
        height,
      )
    return out.toDataURL('image/webp', 0.8)
  }

  protected setBox(preserveCamera = false, preserveRotation = false) {
    const { partBox: part, plateBox: plate } = this
    this.box = joinBoxes(part, plate)
    this.setClip()
    if (!preserveCamera || this.options.plate) this.fit(preserveCamera || preserveRotation)
  }

  protected toPart(vector: number[]) {
    return this.options.plate ? vector : usageToPart(vector as Vector3, this.rotation)
  }

  protected eye() {
    const view = this.camera.view()
    const [right, up, back] = [0, 1, 2].map((row) => [view[row]!, view[4 + row]!, view[8 + row]!])
    const origin = [0, 1, 2].map(
      (axis) => -(right![axis]! * view[12]! + up![axis]! * view[13]! + back![axis]! * view[14]!),
    )
    return { right: right!, up: up!, back: back!, origin }
  }

  protected fit(preserveRotation = false) {
    const box = this.options.plate ? this.partBox : this.box
    if (!box) return
    if (this.turn) this.turn.view = undefined
    this.camera.fit(...box, preserveRotation, this.options.plate ? box : this.setClip())
    if (this.options.plate) this.camera.dist *= 1.1
    this.symbolsStale = true
    this.request()
  }

  /** Sets the near and far planes so that they include the part, the plate and all symbols. */
  protected setClip() {
    return (this.camera.clip = joinBoxes(joinBoxes(this.box, this.glyphBox), this.forceBox))
  }

  protected request() {
    if (this.frame || this.lost) return
    this.frame = requestAnimationFrame(() => {
      this.frame = 0
      this.draw()
    })
  }

  protected program(vertex: string, fragment: string): Program {
    const gl = this.gl
    const program = gl.createProgram()
    for (const [type, source] of [
      [GL.VERTEX_SHADER, vertex],
      [GL.FRAGMENT_SHADER, fragment],
    ] as const) {
      const shader = gl.createShader(type)!
      gl.shaderSource(shader, source)
      gl.compileShader(shader)
      if (!gl.getShaderParameter(shader, GL.COMPILE_STATUS))
        throw new Error(gl.getShaderInfoLog(shader) ?? 'Shader compile error')
      gl.attachShader(program, shader)
    }
    gl.linkProgram(program)
    if (!gl.getProgramParameter(program, GL.LINK_STATUS))
      throw new Error(gl.getProgramInfoLog(program) ?? 'Program link error')
    const u: Record<string, WebGLUniformLocation> = {}
    for (let i = 0; i < gl.getProgramParameter(program, GL.ACTIVE_UNIFORMS); i++) {
      const name = gl.getActiveUniform(program, i)!.name
      u[name] = gl.getUniformLocation(program, name)!
    }
    return { program, u }
  }

  private resize() {
    const gl = this.gl
    const { width: w, height: h } = this.canvas
    this.targets?.textures.forEach((t) => gl.deleteTexture(t))
    this.targets?.renderbuffers.forEach((r) => gl.deleteRenderbuffer(r))
    this.targets?.framebuffers.forEach((f) => gl.deleteFramebuffer(f))
    const texture = (format: number, width: number, height: number, filter: number) => {
      const t = gl.createTexture()
      gl.bindTexture(GL.TEXTURE_2D, t)
      gl.texStorage2D(GL.TEXTURE_2D, 1, format, width, height)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, filter)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, filter)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_WRAP_S, GL.CLAMP_TO_EDGE)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_WRAP_T, GL.CLAMP_TO_EDGE)
      return t
    }
    const framebuffer = (colors: WebGLTexture[], depth?: WebGLTexture) => {
      const f = gl.createFramebuffer()
      gl.bindFramebuffer(GL.FRAMEBUFFER, f)
      colors.forEach((t, i) =>
        gl.framebufferTexture2D(GL.FRAMEBUFFER, GL.COLOR_ATTACHMENT0 + i, GL.TEXTURE_2D, t, 0),
      )
      if (depth)
        gl.framebufferTexture2D(GL.FRAMEBUFFER, GL.DEPTH_ATTACHMENT, GL.TEXTURE_2D, depth, 0)
      return f
    }
    const samples = Math.min(4, gl.getParameter(GL.MAX_SAMPLES) as number)
    const renderbuffers = [GL.RGBA8, GL.DEPTH_COMPONENT24].map((format) => {
      const r = gl.createRenderbuffer()
      gl.bindRenderbuffer(GL.RENDERBUFFER, r)
      gl.renderbufferStorageMultisample(GL.RENDERBUFFER, samples, format, w, h)
      return r
    })
    const msaa = gl.createFramebuffer()
    gl.bindFramebuffer(GL.FRAMEBUFFER, msaa)
    gl.framebufferRenderbuffer(
      GL.FRAMEBUFFER,
      GL.COLOR_ATTACHMENT0,
      GL.RENDERBUFFER,
      renderbuffers[0]!,
    )
    gl.framebufferRenderbuffer(
      GL.FRAMEBUFFER,
      GL.DEPTH_ATTACHMENT,
      GL.RENDERBUFFER,
      renderbuffers[1]!,
    )
    const s = this.options.plate ? 0 : 1
    const [hw, hh] = [Math.max(1, w >> s), Math.max(1, h >> s)]
    const textures = [
      texture(GL.RGBA8, w, h, GL.NEAREST),
      texture(GL.RGBA8, w, h, GL.NEAREST),
      texture(GL.DEPTH_COMPONENT24, w, h, GL.NEAREST),
      texture(GL.R8, hw, hh, GL.LINEAR),
      texture(GL.R8, hw, hh, GL.LINEAR),
      texture(GL.R32UI, w, h, GL.NEAREST),
    ]
    const [color, normal, depth, ao0, ao1, id] = textures as [WebGLTexture, ...WebGLTexture[]]
    const framebuffers = [
      framebuffer([color, normal!], depth),
      framebuffer([ao0!]),
      framebuffer([ao1!]),
      msaa,
      framebuffer([id!], depth),
    ]
    gl.bindFramebuffer(GL.FRAMEBUFFER, null)
    this.targets = { textures, renderbuffers, framebuffers }
    this.request()
  }

  protected ndc(x: number, y: number) {
    const r = this.canvas.getBoundingClientRect()
    return [((x - r.left) / r.width) * 2 - 1, 1 - ((y - r.top) / r.height) * 2] as const
  }
}
