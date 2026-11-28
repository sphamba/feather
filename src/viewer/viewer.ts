import { bounds, type GeneratedMesh, type PartMesh } from '@/mesh'
import { identityRotation, partToUsage, usageBounds, type Rotation } from '@/orientation'
import { loadArrows, supportGlyphs, type Load, type Support, type Unit } from '@/stores/project'
import { Camera } from './camera'
import { resultColorMap, type ResultField, type ResultFields } from './result'
import arrowFrag from './shaders/arrow.frag.glsl?raw'
import blurFrag from './shaders/blur.frag.glsl?raw'
import compositeFrag from './shaders/composite.frag.glsl?raw'
import edgeFrag from './shaders/edge.frag.glsl?raw'
import edgeVert from './shaders/edge.vert.glsl?raw'
import meshFrag from './shaders/mesh.frag.glsl?raw'
import meshVert from './shaders/mesh.vert.glsl?raw'
import pickFrag from './shaders/pick.frag.glsl?raw'
import lineFrag from './shaders/line.frag.glsl?raw'
import lineVert from './shaders/line.vert.glsl?raw'
import screenVert from './shaders/screen.vert.glsl?raw'
import gtaoFrag from './shaders/gtao.frag.glsl?raw'
import vertexFrag from './shaders/vertex.frag.glsl?raw'
import vertexVert from './shaders/vertex.vert.glsl?raw'
import { gizmoAxes, type ViewerOverlay } from './overlay'

const GL = WebGL2RenderingContext
const stacked = window.matchMedia('(max-width: 960px)')
const FIT_DISTANCE_PER_RADIUS = Math.sqrt(1 + 1 / Math.tan((35 * Math.PI) / 360) ** 2)

const span = (p: [number, number][]) => Math.hypot(p[0]![0] - p[1]![0], p[0]![1] - p[1]![1])

type EntityType = 'face' | 'edge' | 'vertex'
type EntityTarget = { type: EntityType; id: number }
type EntitySelection = { type: EntityType; ids: number[] }
type EntityHighlight = EntityTarget & { color?: 'support' | 'load' }
const ENTITY_TYPES = ['face', 'edge', 'vertex'] as const

interface Program {
  program: WebGLProgram
  u: Record<string, WebGLUniformLocation>
}

interface Targets {
  textures: WebGLTexture[]
  renderbuffers: WebGLRenderbuffer[]
  framebuffers: WebGLFramebuffer[]
}

interface GpuMesh {
  vaos: WebGLVertexArrayObject[]
  buffers: WebGLBuffer[]
  indexCount: number
  edgeCount: number
  vertexCount: number
}

interface GpuVolumeMesh {
  vaos: WebGLVertexArrayObject[]
  buffers: WebGLBuffer[]
  resultBuffers: WebGLBuffer[]
  indexCount: number
  lineCount: number
}

interface GpuPlate {
  vao: WebGLVertexArrayObject
  buffers: WebGLBuffer[]
  indexCount: number
  linesVao: WebGLVertexArrayObject
  gridCount: number
  size: number
}

function plateOutline(half: number, radius: number, z: number) {
  const points: number[][] = []
  for (const [x = 0, y = 0, start = 0] of [
    [half - radius, -half + radius, -90],
    [half - radius, half - radius, 0],
    [-half + radius, half - radius, 90],
    [-half + radius, -half + radius, 180],
  ])
    for (let i = 0; i <= 8; i++) {
      const angle = ((start + (i * 90) / 8) * Math.PI) / 180
      points.push([x + radius * Math.cos(angle), y + radius * Math.sin(angle), z])
    }
  return points
}

function plateGeometry(size: number) {
  const positions: number[] = []
  const normals: number[] = []
  const indices: number[] = []
  const triangle = (a: number[], b: number[], c: number[]) => {
    const u = b.map((value, axis) => value - a[axis]!)
    const v = c.map((value, axis) => value - a[axis]!)
    const cross = [
      u[1]! * v[2]! - u[2]! * v[1]!,
      u[2]! * v[0]! - u[0]! * v[2]!,
      u[0]! * v[1]! - u[1]! * v[0]!,
    ]
    const length = Math.hypot(...cross) || 1
    for (const point of [a, b, c]) {
      indices.push(positions.length / 3)
      positions.push(...point)
      normals.push(...cross.map((value) => value / length))
    }
  }
  const bevel = size * 0.003
  const thickness = size * 0.01
  const top = plateOutline(size / 2 - bevel, size * 0.03 - bevel, 0)
  const outer = plateOutline(size / 2, size * 0.03, -bevel)
  const bottom = outer.map(([x, y]) => [x!, y!, -thickness])
  for (let i = 0; i < top.length; i++) {
    const next = (i + 1) % top.length
    triangle([0, 0, 0], top[i]!, top[next]!)
    triangle(top[i]!, outer[i]!, outer[next]!)
    triangle(top[i]!, outer[next]!, top[next]!)
    triangle(outer[i]!, bottom[i]!, bottom[next]!)
    triangle(outer[i]!, bottom[next]!, outer[next]!)
    triangle([0, 0, -thickness], bottom[next]!, bottom[i]!)
  }
  return {
    positions: new Float32Array(positions),
    normals: new Float32Array(normals),
    indices: new Uint32Array(indices),
  }
}

export function modelView(view: Float32Array, rotation: Rotation): Float32Array {
  const result = new Float32Array(16)
  for (let column = 0; column < 3; column++)
    for (let row = 0; row < 4; row++)
      result[column * 4 + row] =
        view[row]! * rotation[column]! +
        view[4 + row]! * rotation[3 + column]! +
        view[8 + row]! * rotation[6 + column]!
  result.set(view.subarray(12), 12)
  return result
}

export class Viewer {
  private gl: WebGL2RenderingContext
  private camera = new Camera()
  private programs: Record<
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
  private screen: WebGLVertexArrayObject
  private targets?: Targets
  private mesh?: GpuMesh
  private partMesh?: PartMesh
  private volumeMesh?: GpuVolumeMesh
  private plate?: GpuPlate
  private plateLabel?: WebGLTexture
  private plateBox?: [number[], number[]]
  private partBox?: [number[], number[]]
  private resultFields: ResultFields | null = null
  private field: ResultField = 'stress'
  private fieldMax = 1
  private deformation = 0
  private bands = 0
  private colorMap: WebGLTexture
  private resultMarker?: {
    vao: WebGLVertexArrayObject
    buffer: WebGLBuffer
    position: [number, number, number]
  }
  private supports: Support[] = []
  private openFaces = new Set<number>()
  private loads: Load[] = []
  private rotation: Rotation = identityRotation()
  private unit: Unit = 'mm'
  private arrows?: { vao: WebGLVertexArrayObject; buffer: WebGLBuffer; count: number }
  private glyphs?: {
    vao: WebGLVertexArrayObject
    buffer: WebGLBuffer
    count: number
    fixedCount: number
  }
  private symbolsStale = false
  private symbolBuildDistance = 0
  private showMeshLines = true
  private picking = false
  private hover: EntityTarget | null = null
  private highlight: EntityHighlight[] = []
  private selected: EntitySelection = { type: 'face', ids: [] }
  private entityState = new Uint8Array()
  private stateCount: Record<EntityType, number> = { face: 0, edge: 0, vertex: 0 }
  private stateOffset: Record<EntityType, number> = { face: 0, edge: 0, vertex: 0 }
  private entityTextureSize: [number, number] = [1, 1]
  private entityTexture?: WebGLTexture
  private box?: [number[], number[]]
  private frame = 0
  private lost = false
  private pointers = new Map<number, [number, number]>()
  private down?: { id: number; x: number; y: number; dragged: boolean; multiple: boolean }
  private observer: ResizeObserver
  private events = new AbortController()

  constructor(
    private canvas: HTMLCanvasElement,
    private onSelect: (target: EntityTarget | null, toggle: boolean) => void,
    private onMarkerMove: (position: { x: number; y: number; visible: boolean } | null) => void,
    private options: {
      plate?: boolean
      onHover?: (target: EntityTarget | null) => void
      onOverlay?: (overlay: ViewerOverlay | null) => void
    } = {},
  ) {
    const gl = canvas.getContext('webgl2', {
      antialias: false,
      premultipliedAlpha: true,
      alpha: true,
    })
    if (!gl) throw new Error('WebGL2 is not available. The 3D view cannot show the part.')
    this.gl = gl
    this.programs = {
      mesh: this.program(meshVert, meshFrag),
      pickFace: this.program(meshVert, pickFrag),
      pickEdge: this.program(edgeVert, pickFrag),
      pickVertex: this.program(vertexVert, pickFrag),
      line: this.program(lineVert, lineFrag),
      edge: this.program(edgeVert, edgeFrag),
      vertex: this.program(vertexVert, vertexFrag),
      arrow: this.program(edgeVert, arrowFrag),
      gtao: this.program(screenVert, gtaoFrag),
      blur: this.program(screenVert, blurFrag),
      composite: this.program(screenVert, compositeFrag),
    }
    this.screen = gl.createVertexArray()
    this.colorMap = gl.createTexture()
    gl.bindTexture(GL.TEXTURE_2D, this.colorMap)
    gl.texStorage2D(GL.TEXTURE_2D, 1, GL.RGB8, 256, 1)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, GL.LINEAR)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, GL.LINEAR)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_WRAP_S, GL.CLAMP_TO_EDGE)
    gl.texSubImage2D(
      GL.TEXTURE_2D,
      0,
      0,
      0,
      256,
      1,
      GL.RGB,
      GL.UNSIGNED_BYTE,
      resultColorMap('stress'),
    )

    this.observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry!.contentRect
      canvas.width = Math.max(1, Math.round(width * devicePixelRatio))
      canvas.height = Math.max(1, Math.round(height * devicePixelRatio))
      this.camera.aspect = canvas.width / canvas.height
      this.resize()
    })
    this.observer.observe(canvas)
    this.listen()
  }

  setMesh(mesh: PartMesh, preserveCamera = false) {
    const gl = this.gl
    this.freeVolumeMesh()
    this.freeMesh()
    this.partMesh = mesh
    const buffers: WebGLBuffer[] = []
    const buffer = (target: number, data: Float32Array | Uint32Array) => {
      const b = gl.createBuffer()
      gl.bindBuffer(target, b)
      gl.bufferData(target, data, GL.STATIC_DRAW)
      buffers.push(b)
    }
    const attribute = (location: number, data: Float32Array | Uint32Array, size: number) => {
      buffer(GL.ARRAY_BUFFER, data)
      gl.enableVertexAttribArray(location)
      if (data instanceof Uint32Array)
        gl.vertexAttribIPointer(location, size, GL.UNSIGNED_INT, 0, 0)
      else gl.vertexAttribPointer(location, size, GL.FLOAT, false, 0, 0)
    }
    const vaos = [gl.createVertexArray(), gl.createVertexArray(), gl.createVertexArray()]
    gl.bindVertexArray(vaos[0]!)
    attribute(0, mesh.positions, 3)
    attribute(1, mesh.normals, 3)
    attribute(2, mesh.faceIds, 1)
    buffer(GL.ELEMENT_ARRAY_BUFFER, mesh.indices)
    gl.bindVertexArray(vaos[1]!)
    buffer(GL.ARRAY_BUFFER, mesh.edgePositions)
    for (const location of [0, 1]) {
      gl.enableVertexAttribArray(location)
      gl.vertexAttribPointer(location, 3, GL.FLOAT, false, 24, location * 12)
      gl.vertexAttribDivisor(location, 1)
    }
    buffer(GL.ARRAY_BUFFER, mesh.edgeIds)
    gl.enableVertexAttribArray(2)
    gl.vertexAttribIPointer(2, 1, GL.UNSIGNED_INT, 8, 0)
    gl.vertexAttribDivisor(2, 1)
    gl.bindVertexArray(vaos[2]!)
    attribute(0, mesh.vertexPositions, 3)
    gl.vertexAttribDivisor(0, 1)
    gl.bindVertexArray(null)
    this.mesh = {
      vaos,
      buffers,
      indexCount: mesh.indices.length,
      edgeCount: mesh.edgePositions.length / 6,
      vertexCount: mesh.vertexPositions.length / 3,
    }
    this.stateCount = {
      face: mesh.faceCount,
      edge: mesh.edgeCount,
      vertex: mesh.vertexPositions.length / 3,
    }
    this.stateOffset = {
      face: 0,
      edge: mesh.faceCount,
      vertex: mesh.faceCount + mesh.edgeCount,
    }
    const count = mesh.faceCount + mesh.edgeCount + this.stateCount.vertex
    const maxSize = gl.getParameter(GL.MAX_TEXTURE_SIZE) as number
    const width = Math.max(1, Math.min(count, maxSize))
    const height = Math.max(1, Math.ceil(count / width))
    this.entityState = new Uint8Array(width * height)
    this.entityTextureSize = [width, height]
    this.entityTexture = gl.createTexture()
    gl.bindTexture(GL.TEXTURE_2D, this.entityTexture)
    gl.texStorage2D(GL.TEXTURE_2D, 1, GL.R8UI, width, height)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, GL.NEAREST)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, GL.NEAREST)
    this.hover = null
    this.options?.onHover?.(null)
    this.highlight = []
    this.selected = { type: 'face', ids: [] }
    this.updateEntityState()
    this.partBox = this.options.plate
      ? bounds(mesh.positions)
      : usageBounds(mesh.positions, this.rotation)
    this.setBox(preserveCamera)
    this.updateArrows()
    this.request()
  }

  setPlate(sizeMm: number) {
    const gl = this.gl
    if (this.plate) {
      gl.deleteVertexArray(this.plate.vao)
      gl.deleteVertexArray(this.plate.linesVao)
      this.plate.buffers.forEach((buffer) => gl.deleteBuffer(buffer))
    }
    gl.deleteTexture(this.plateLabel ?? null)
    const data = plateGeometry(sizeMm)
    const buffers: WebGLBuffer[] = []
    const buffer = (target: number, values: Float32Array | Uint32Array) => {
      const handle = gl.createBuffer()
      buffers.push(handle)
      gl.bindBuffer(target, handle)
      gl.bufferData(target, values, GL.STATIC_DRAW)
    }
    const attribute = (location: number, values: Float32Array | Uint32Array, size: number) => {
      buffer(GL.ARRAY_BUFFER, values)
      gl.enableVertexAttribArray(location)
      if (values instanceof Uint32Array)
        gl.vertexAttribIPointer(location, size, GL.UNSIGNED_INT, 0, 0)
      else gl.vertexAttribPointer(location, size, GL.FLOAT, false, 0, 0)
    }
    const vao = gl.createVertexArray()
    gl.bindVertexArray(vao)
    attribute(0, data.positions, 3)
    attribute(1, data.normals, 3)
    attribute(2, new Uint32Array(data.positions.length / 3), 1)
    buffer(GL.ELEMENT_ARRAY_BUFFER, data.indices)

    const a = sizeMm * 0.46
    const z = sizeMm * 0.0002
    const lines: number[] = []
    const segment = (x0: number, y0: number, x1: number, y1: number) =>
      lines.push(x0, y0, z, x1, y1, z)
    segment(-a, -a, a, -a)
    segment(a, -a, a, a)
    segment(a, a, -a, a)
    segment(-a, a, -a, -a)
    for (let i = 1; i < 10; i++) {
      const at = -a + (i * 2 * a) / 10
      segment(at, -a, at, a)
      segment(-a, at, a, at)
    }
    const gridCount = lines.length / 3
    const cross = sizeMm * 0.05
    segment(-cross, 0, cross, 0)
    segment(0, -cross, 0, cross)
    const linesVao = gl.createVertexArray()
    gl.bindVertexArray(linesVao)
    attribute(0, new Float32Array(lines), 3)
    gl.bindVertexArray(null)
    this.plate = {
      vao,
      buffers,
      indexCount: data.indices.length,
      linesVao,
      gridCount,
      size: sizeMm,
    }
    this.plateBox = [
      [-sizeMm / 2, -sizeMm / 2, -sizeMm * 0.01],
      [sizeMm / 2, sizeMm / 2, 0],
    ]

    const label = document.createElement('canvas')
    label.width = 512
    label.height = 96
    const context = label.getContext('2d')!
    context.fillStyle = 'white'
    context.font = '600 48px sans-serif'
    context.textBaseline = 'middle'
    context.fillText(`${sizeMm / 10} × ${sizeMm / 10} cm`, 12, 48)
    this.plateLabel = gl.createTexture()
    gl.bindTexture(GL.TEXTURE_2D, this.plateLabel)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, GL.LINEAR)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, GL.LINEAR)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_WRAP_S, GL.CLAMP_TO_EDGE)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_WRAP_T, GL.CLAMP_TO_EDGE)
    gl.pixelStorei(GL.UNPACK_FLIP_Y_WEBGL, 1)
    gl.texImage2D(GL.TEXTURE_2D, 0, GL.RGBA, GL.RGBA, GL.UNSIGNED_BYTE, label)
    gl.pixelStorei(GL.UNPACK_FLIP_Y_WEBGL, 0)
    this.setBox()
  }

  private setBox(preserveCamera = false, preserveRotation = false) {
    const { partBox: part, plateBox: plate } = this
    this.box =
      part && plate
        ? [
            part[0].map((value, axis) => Math.min(value, plate[0][axis]!)),
            part[1].map((value, axis) => Math.max(value, plate[1][axis]!)),
          ]
        : (part ?? plate)
    if (!preserveCamera) this.fit(preserveRotation)
  }

  setVolumeMesh(mesh: GeneratedMesh | null) {
    const gl = this.gl
    this.freeVolumeMesh()
    if (!mesh) {
      this.request()
      return
    }
    const buffers: WebGLBuffer[] = []
    const buffer = (target: number, data: Float32Array | Uint32Array) => {
      const b = gl.createBuffer()
      gl.bindBuffer(target, b)
      gl.bufferData(target, data, GL.STATIC_DRAW)
      buffers.push(b)
    }
    const vaos = [gl.createVertexArray(), gl.createVertexArray()]
    gl.bindVertexArray(vaos[0]!)
    buffer(GL.ARRAY_BUFFER, mesh.positions)
    gl.enableVertexAttribArray(0)
    gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, 0)
    buffer(GL.ARRAY_BUFFER, mesh.normals)
    gl.enableVertexAttribArray(1)
    gl.vertexAttribPointer(1, 3, GL.FLOAT, false, 0, 0)
    const faceIds = new Uint32Array(mesh.positions.length / 3)
    for (let i = 0; i < mesh.indices.length; i++)
      faceIds[mesh.indices[i]!] = mesh.boundaryFaceIds[Math.floor(i / 3)]!
    buffer(GL.ARRAY_BUFFER, faceIds)
    gl.enableVertexAttribArray(2)
    gl.vertexAttribIPointer(2, 1, GL.UNSIGNED_INT, 0, 0)
    buffer(GL.ELEMENT_ARRAY_BUFFER, mesh.indices)
    gl.bindVertexArray(vaos[1]!)
    buffer(GL.ARRAY_BUFFER, mesh.linePositions)
    gl.enableVertexAttribArray(0)
    gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, 0)
    buffer(GL.ELEMENT_ARRAY_BUFFER, mesh.lineIndices)
    gl.bindVertexArray(null)
    this.volumeMesh = {
      vaos,
      buffers,
      resultBuffers: [],
      indexCount: mesh.indices.length,
      lineCount: mesh.lineIndices.length,
    }
    this.request()
  }

  setResult(fields: ResultFields | null) {
    if (
      this.resultFields === fields &&
      (!fields || (this.volumeMesh?.resultBuffers.length ?? 0) === 2)
    )
      return
    this.resultFields = fields
    this.clearResultAttributes()
    const surface = this.volumeMesh
    if (fields && surface) {
      const gl = this.gl
      gl.bindVertexArray(surface.vaos[0]!)
      for (const [location, data, size] of [
        [3, fields.displacement, 3],
        [4, fields[this.field], 1],
      ] as const) {
        const buffer = gl.createBuffer()
        gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
        gl.bufferData(GL.ARRAY_BUFFER, data, GL.DYNAMIC_DRAW)
        gl.enableVertexAttribArray(location)
        gl.vertexAttribPointer(location, size, GL.FLOAT, false, 0, 0)
        surface.resultBuffers.push(buffer)
      }
      gl.bindVertexArray(null)
    }
    this.request()
  }

  setField(field: ResultField, max: number) {
    if (this.field === field && this.fieldMax === max) return
    this.field = field
    this.fieldMax = max
    const gl = this.gl
    gl.bindTexture(GL.TEXTURE_2D, this.colorMap)
    gl.texSubImage2D(
      GL.TEXTURE_2D,
      0,
      0,
      0,
      256,
      1,
      GL.RGB,
      GL.UNSIGNED_BYTE,
      resultColorMap(field),
    )
    const buffer = this.volumeMesh?.resultBuffers[1]
    if (buffer && this.resultFields) {
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
      gl.bufferData(GL.ARRAY_BUFFER, this.resultFields[field], GL.DYNAMIC_DRAW)
    }
    this.request()
  }

  setDeformation(k: number) {
    if (this.deformation === k) return
    this.deformation = k
    this.request()
  }

  setBands(n: number) {
    const bands = n === 0 ? 0 : Math.min(20, Math.max(2, Math.round(n)))
    if (this.bands === bands) return
    this.bands = bands
    this.request()
  }

  setResultMarker(position: [number, number, number] | null) {
    if (position && this.resultMarker?.position.every((value, axis) => value === position[axis]))
      return
    this.freeResultMarker()
    if (position) {
      const gl = this.gl
      const vao = gl.createVertexArray()
      const buffer = gl.createBuffer()
      gl.bindVertexArray(vao)
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
      gl.bufferData(GL.ARRAY_BUFFER, new Float32Array(position), GL.STATIC_DRAW)
      gl.enableVertexAttribArray(0)
      gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, 0)
      gl.vertexAttribDivisor(0, 1)
      gl.bindVertexArray(null)
      this.resultMarker = { vao, buffer, position: [...position] }
    }
    this.request()
  }

  showWeakPoint(point: [number, number, number]) {
    this.camera.focus(partToUsage(point, this.rotation))
    this.request()
  }

  setShowMeshLines(show: boolean) {
    if (this.showMeshLines === show) return
    this.showMeshLines = show
    this.request()
  }

  setPicking(picking: boolean) {
    if (this.picking === picking) return
    this.picking = picking
    this.hover = null
    this.updateEntityState()
  }

  setSelection(selection: EntitySelection) {
    this.selected = { type: selection.type, ids: [...selection.ids] }
    this.updateEntityState()
  }

  setOpenFaces(faces: Iterable<number>) {
    this.openFaces = new Set(faces)
    this.updateEntityState()
  }

  setRotation(rotation: Rotation) {
    if (this.options.plate) return
    const changed = this.rotation.some((value, axis) => value !== rotation[axis])
    this.rotation = [...rotation] as Rotation
    if (changed) {
      if (this.partMesh) this.partBox = usageBounds(this.partMesh.positions, this.rotation)
      this.setBox(false, true)
    }
    this.updateArrows()
  }

  setHighlight(highlight: EntityHighlight[]) {
    this.highlight = highlight.map((target) => ({ ...target }))
    this.updateEntityState()
  }

  setSupportsAndLoads(supports: Support[], loads: Load[], rotation: Rotation, unit: Unit) {
    this.supports = supports
    this.loads = loads
    this.unit = unit
    this.setRotation(rotation)
    this.updateEntityState()
    this.request()
  }

  dispose() {
    cancelAnimationFrame(this.frame)
    this.observer.disconnect()
    this.events.abort()
    this.gl.getExtension('WEBGL_lose_context')?.loseContext()
  }

  private fit(preserveRotation = false) {
    if (!this.box) return
    this.camera.fit(...this.box, preserveRotation)
    this.symbolsStale = true
    this.request()
  }

  private request() {
    if (this.frame || this.lost) return
    this.frame = requestAnimationFrame(() => {
      this.frame = 0
      this.draw()
    })
  }

  private program(vertex: string, fragment: string): Program {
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
    const [hw, hh] = [Math.max(1, w >> 1), Math.max(1, h >> 1)]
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

  private updateEntityState() {
    if (!this.entityTexture) return
    this.entityState.fill(0)
    for (const support of this.supports) {
      const { type, ids } = support.target
      for (const id of ids) {
        if (id < 0 || id >= this.stateCount[type]) continue
        const index = this.stateOffset[type] + id
        if (support.kind === 'fixed') this.entityState[index] = 3
        else if (this.entityState[index] !== 3) this.entityState[index] = 4
      }
    }
    for (const id of this.openFaces)
      if (id >= 0 && id < this.stateCount.face) this.entityState[id] = 5
    if (this.picking) {
      const selectedOffset = this.stateOffset[this.selected.type]
      for (const id of this.selected.ids)
        if (id >= 0 && id < this.stateCount[this.selected.type])
          this.entityState[selectedOffset + id] = 2
      if (this.hover) {
        const { type, id } = this.hover
        const index = this.stateOffset[type] + id
        if (id >= 0 && id < this.stateCount[type] && this.entityState[index] !== 2)
          this.entityState[index] = 1
      }
    }
    for (const { type, id, color } of this.highlight) {
      if (id < 0 || id >= this.stateCount[type]) continue
      const support = this.supports.find(
        (item) => item.target.type === type && item.target.ids.includes(id),
      )
      const flag =
        color === 'load' || (!color && !support) ? 16 : support && support.kind !== 'fixed' ? 32 : 8
      const index = this.stateOffset[type] + id
      this.entityState[index] = this.entityState[index]! | flag
    }
    const gl = this.gl
    gl.bindTexture(GL.TEXTURE_2D, this.entityTexture)
    gl.pixelStorei(GL.UNPACK_ALIGNMENT, 1)
    gl.texSubImage2D(
      GL.TEXTURE_2D,
      0,
      0,
      0,
      ...this.entityTextureSize,
      GL.RED_INTEGER,
      GL.UNSIGNED_BYTE,
      this.entityState,
    )
    gl.pixelStorei(GL.UNPACK_ALIGNMENT, 4)
    this.request()
  }

  private draw() {
    const { gl, targets, mesh, volumeMesh, programs: p } = this
    if (!targets) return
    const { width: w, height: h } = this.canvas
    const [hw, hh] = [Math.max(1, w >> 1), Math.max(1, h >> 1)]
    gl.bindFramebuffer(GL.FRAMEBUFFER, null)
    gl.viewport(0, 0, w, h)
    gl.clearColor(0, 0, 0, 0)
    if (!mesh) {
      this.options.onOverlay?.(null)
      return gl.clear(GL.COLOR_BUFFER_BIT)
    }
    if (this.symbolsStale && Math.abs(this.camera.dist / this.symbolBuildDistance - 1) > 0.15)
      this.updateArrows()

    const [color, normal, depth, ao0, ao1] = targets.textures
    const [main, aoFbo0, aoFbo1, msaa] = targets.framebuffers
    const view = this.camera.view()
    const partView = this.options.plate ? view : modelView(view, this.rotation)
    const [proj, invProj] = this.camera.projection()
    const radius = this.camera.radius * 0.15
    const lineWidth = (stacked.matches ? 2 : 4) * devicePixelRatio
    const surface = this.picking ? undefined : volumeMesh
    const indexCount = surface?.indexCount ?? mesh.indexCount
    const use = (program: Program, textures: Record<string, WebGLTexture>) => {
      gl.useProgram(program.program)
      Object.entries(textures).forEach(([name, t], i) => {
        gl.activeTexture(GL.TEXTURE0 + i)
        gl.bindTexture(GL.TEXTURE_2D, t)
        gl.uniform1i(program.u[name]!, i)
      })
      return program.u
    }

    gl.enable(GL.DEPTH_TEST)
    let u = use(p.mesh, {
      uEntityState: this.entityTexture!,
      uColorMap: this.colorMap,
      uLabel: this.plateLabel ?? this.colorMap,
    })
    const drawPlate = () => {
      if (!this.plate) return
      gl.uniformMatrix4fv(u.uView!, false, view)
      gl.uniform1i(u.uPlate!, 1)
      gl.uniform1i(u.uResult!, 0)
      gl.uniform1f(u.uDeformation!, 0)
      gl.uniform1f(u.uPlateSize!, this.plate.size)
      gl.bindVertexArray(this.plate.vao)
      gl.drawElements(GL.TRIANGLES, this.plate.indexCount, GL.UNSIGNED_INT, 0)
    }
    gl.uniformMatrix4fv(u.uView!, false, partView)
    gl.uniformMatrix4fv(u.uProj!, false, proj)
    gl.uniform3f(u.uUp!, view[8]!, view[9]!, view[10]!)
    gl.uniform1f(u.uDeformation!, this.deformation)
    gl.uniform1i(u.uResult!, surface?.resultBuffers.length === 2 ? 1 : 0)
    gl.uniform1i(u.uPlate!, 0)
    gl.uniform1i(u.uXray!, 0)
    gl.uniform1f(u.uMax!, this.fieldMax)
    gl.uniform1i(u.uBands!, this.bands)
    gl.bindVertexArray(surface?.vaos[0] ?? mesh.vaos[0]!)
    gl.bindFramebuffer(GL.FRAMEBUFFER, main!)
    gl.drawBuffers([GL.NONE, GL.COLOR_ATTACHMENT1])
    gl.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT)
    gl.drawElements(GL.TRIANGLES, indexCount, GL.UNSIGNED_INT, 0)
    drawPlate()

    gl.bindFramebuffer(GL.FRAMEBUFFER, msaa!)
    gl.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT)
    gl.uniformMatrix4fv(u.uView!, false, partView)
    gl.uniform1i(u.uPlate!, 0)
    gl.uniform1i(u.uResult!, surface?.resultBuffers.length === 2 ? 1 : 0)
    gl.uniform1f(u.uDeformation!, this.deformation)
    gl.bindVertexArray(surface?.vaos[0] ?? mesh.vaos[0]!)
    gl.enable(GL.POLYGON_OFFSET_FILL)
    gl.polygonOffset(lineWidth / 2, 1)
    gl.drawElements(GL.TRIANGLES, indexCount, GL.UNSIGNED_INT, 0)
    drawPlate()
    gl.disable(GL.POLYGON_OFFSET_FILL)

    gl.depthMask(false)
    if (this.plate) {
      gl.enable(GL.BLEND)
      gl.blendFunc(GL.SRC_ALPHA, GL.ONE_MINUS_SRC_ALPHA)
      gl.depthFunc(GL.LEQUAL)
      gl.lineWidth(1)
      u = use(p.line, {})
      gl.uniformMatrix4fv(u.uView!, false, view)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.uniform4f(u.uColor!, 1, 1, 1, 0.25)
      gl.bindVertexArray(this.plate.linesVao)
      gl.drawArrays(GL.LINES, 0, this.plate.gridCount)
      gl.uniform4f(u.uColor!, 1, 1, 1, 0.6)
      gl.drawArrays(GL.LINES, this.plate.gridCount, 4)
      gl.disable(GL.BLEND)
      gl.depthFunc(GL.LESS)
    }
    if (this.showMeshLines && volumeMesh?.lineCount) {
      gl.enable(GL.BLEND)
      gl.blendFunc(GL.SRC_ALPHA, GL.ONE_MINUS_SRC_ALPHA)
      gl.lineWidth(1)
      u = use(p.line, {})
      gl.uniformMatrix4fv(u.uView!, false, partView)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.uniform4f(u.uColor!, 0.3, 0.34, 0.38, 1)
      gl.bindVertexArray(volumeMesh.vaos[1]!)
      gl.drawElements(GL.LINES, volumeMesh.lineCount, GL.UNSIGNED_INT, 0)
      gl.disable(GL.BLEND)
    }
    if (!this.options.plate) {
      gl.enable(GL.BLEND)
      gl.blendFunc(GL.ONE, GL.ONE_MINUS_SRC_ALPHA)
      gl.depthFunc(GL.LEQUAL)
      u = use(p.edge, { uEntityState: this.entityTexture! })
      gl.uniform1i(u.uXray!, 0)
      gl.uniformMatrix4fv(u.uView!, false, partView)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.uniform2f(u.uViewport!, w, h)
      gl.uniform1f(u.uWidth!, lineWidth)
      gl.uniform1ui(u.uStateOffset!, this.stateOffset.edge)
      gl.bindVertexArray(mesh.vaos[1]!)
      gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, mesh.edgeCount)
      if (this.picking || this.supports.some((support) => support.target.type === 'vertex')) {
        u = use(p.vertex, { uEntityState: this.entityTexture! })
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.uniform2f(u.uViewport!, w, h)
        gl.uniform1f(u.uWidth!, 12 * devicePixelRatio)
        gl.uniform1f(u.uHotWidth!, 16 * devicePixelRatio)
        gl.uniform1i(u.uSizeByState!, 1)
        gl.uniform1i(u.uXray!, 0)
        gl.uniform1ui(u.uStateOffset!, this.stateOffset.vertex)
        gl.bindVertexArray(mesh.vaos[2]!)
        gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, mesh.vertexCount)
      }
      if (this.resultMarker) {
        u = use(p.vertex, { uEntityState: this.entityTexture! })
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.uniform2f(u.uViewport!, w, h)
        gl.uniform1f(u.uWidth!, 8 * devicePixelRatio)
        gl.uniform1i(u.uSizeByState!, 0)
        gl.uniform1i(u.uXray!, 0)
        gl.uniform1ui(u.uStateOffset!, this.stateOffset.vertex)
        gl.bindVertexArray(this.resultMarker.vao)
        gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, 1)
      }
      if (this.arrows?.count) {
        u = use(p.arrow, {})
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.uniform2f(u.uViewport!, w, h)
        gl.uniform1f(u.uWidth!, 8 * devicePixelRatio)
        gl.bindVertexArray(this.arrows.vao)
        gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, this.arrows.count)
      }
      if (this.glyphs?.count) {
        u = use(p.line, {})
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.bindVertexArray(this.glyphs.vao)
        if (this.glyphs.fixedCount) {
          gl.uniform4f(u.uColor!, 0.118, 0.62, 0.416, 1)
          gl.drawArrays(GL.LINES, 0, this.glyphs.fixedCount)
        }
        if (this.glyphs.count > this.glyphs.fixedCount) {
          gl.uniform4f(u.uColor!, 0.89, 0.659, 0.106, 1)
          gl.drawArrays(
            GL.LINES,
            this.glyphs.fixedCount,
            this.glyphs.count - this.glyphs.fixedCount,
          )
        }
      }
      if (this.highlight.length || (this.picking && (this.hover || this.selected.ids.length))) {
        gl.disable(GL.DEPTH_TEST)
        u = use(p.mesh, {
          uEntityState: this.entityTexture!,
          uColorMap: this.colorMap,
          uLabel: this.plateLabel ?? this.colorMap,
        })
        gl.uniform1i(u.uXray!, 1)
        gl.uniform1i(u.uPlate!, 0)
        gl.uniform1i(u.uResult!, surface?.resultBuffers.length === 2 ? 1 : 0)
        gl.uniform1f(u.uDeformation!, this.deformation)
        gl.bindVertexArray(surface?.vaos[0] ?? mesh.vaos[0]!)
        gl.drawElements(GL.TRIANGLES, indexCount, GL.UNSIGNED_INT, 0)
        gl.uniform1i(u.uXray!, 0)

        u = use(p.edge, { uEntityState: this.entityTexture! })
        gl.uniform1i(u.uXray!, 1)
        gl.bindVertexArray(mesh.vaos[1]!)
        gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, mesh.edgeCount)
        gl.uniform1i(u.uXray!, 0)

        u = use(p.vertex, { uEntityState: this.entityTexture! })
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.uniform2f(u.uViewport!, w, h)
        gl.uniform1f(u.uWidth!, 12 * devicePixelRatio)
        gl.uniform1f(u.uHotWidth!, 16 * devicePixelRatio)
        gl.uniform1i(u.uSizeByState!, 1)
        gl.uniform1i(u.uXray!, 1)
        gl.uniform1ui(u.uStateOffset!, this.stateOffset.vertex)
        gl.bindVertexArray(mesh.vaos[2]!)
        gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, mesh.vertexCount)
        gl.uniform1i(u.uXray!, 0)
      }
    }
    gl.depthFunc(GL.LESS)
    gl.disable(GL.BLEND)
    gl.depthMask(true)
    gl.disable(GL.DEPTH_TEST)

    gl.bindFramebuffer(GL.DRAW_FRAMEBUFFER, main!)
    gl.drawBuffers([GL.COLOR_ATTACHMENT0, GL.NONE])
    gl.blitFramebuffer(0, 0, w, h, 0, 0, w, h, GL.COLOR_BUFFER_BIT, GL.NEAREST)

    gl.bindVertexArray(this.screen)
    gl.viewport(0, 0, hw, hh)
    gl.bindFramebuffer(GL.FRAMEBUFFER, aoFbo0!)
    u = use(p.gtao, { uDepth: depth!, uNormal: normal! })
    gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
    gl.uniform1f(u.uRadius!, radius)
    gl.drawArrays(GL.TRIANGLES, 0, 3)

    for (const [fbo, source, dir] of [
      [aoFbo1!, ao0!, [1, 0]],
      [aoFbo0!, ao1!, [0, 1]],
    ] as const) {
      gl.bindFramebuffer(GL.FRAMEBUFFER, fbo)
      u = use(p.blur, { uAo: source, uDepth: depth!, uNormal: normal! })
      gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
      gl.uniform2f(u.uDir!, dir[0], dir[1])
      gl.uniform1f(u.uRadius!, radius)
      gl.drawArrays(GL.TRIANGLES, 0, 3)
    }

    gl.bindFramebuffer(GL.FRAMEBUFFER, null)
    gl.viewport(0, 0, w, h)
    use(p.composite, { uColor: color!, uAo: ao0! })
    gl.drawArrays(GL.TRIANGLES, 0, 3)
    const markerPosition = this.resultMarker
      ? partToUsage(this.resultMarker.position, this.rotation)
      : null
    this.onMarkerMove(
      markerPosition
        ? this.camera.project(markerPosition, this.canvas.clientWidth, this.canvas.clientHeight)
        : null,
    )
    if (!this.options.plate) {
      let box = null
      if (this.partBox) {
        const [lo, hi] = this.partBox
        const project = (point: number[]) =>
          this.camera.project(point, this.canvas.clientWidth, this.canvas.clientHeight)
        box = [0, 1, 2].map((axis) => {
          const to = [...lo]
          to[axis] = hi[axis]!
          return {
            from: project(lo),
            to: project(to),
            middle: project(to.map((value, index) => (value + lo[index]!) / 2)),
          }
        })
      }
      this.options.onOverlay?.({ box, gizmo: gizmoAxes(view) })
    }
  }

  private updateArrows() {
    this.freeArrows()
    this.freeGlyphs()
    this.symbolBuildDistance = this.camera.dist
    this.symbolsStale = false
    if (this.partMesh) {
      const data = loadArrows(
        this.loads,
        this.partMesh,
        this.rotation,
        this.unit,
        this.camera.radius,
      )
      if (data.length) {
        const gl = this.gl
        const vao = gl.createVertexArray()
        const buffer = gl.createBuffer()
        gl.bindVertexArray(vao)
        gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
        gl.bufferData(GL.ARRAY_BUFFER, data, GL.STATIC_DRAW)
        for (const location of [0, 1]) {
          gl.enableVertexAttribArray(location)
          gl.vertexAttribPointer(location, 3, GL.FLOAT, false, 24, location * 12)
          gl.vertexAttribDivisor(location, 1)
        }
        gl.vertexAttribI4ui(2, 0, 0, 0, 0)
        this.arrows = { vao, buffer, count: data.length / 6 }
      }
      const radius = this.camera.dist / FIT_DISTANCE_PER_RADIUS
      const fixed = supportGlyphs(
        this.supports.filter((support) => support.kind === 'fixed'),
        this.partMesh,
        radius,
      )
      const other = supportGlyphs(
        this.supports.filter((support) => support.kind !== 'fixed'),
        this.partMesh,
        radius,
      )
      if (fixed.length || other.length) {
        const glyphs = new Float32Array(fixed.length + other.length)
        glyphs.set(fixed)
        glyphs.set(other, fixed.length)
        const gl = this.gl
        const vao = gl.createVertexArray()
        const buffer = gl.createBuffer()
        gl.bindVertexArray(vao)
        gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
        gl.bufferData(GL.ARRAY_BUFFER, glyphs, GL.STATIC_DRAW)
        gl.enableVertexAttribArray(0)
        gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, 0)
        this.glyphs = {
          vao,
          buffer,
          count: glyphs.length / 3,
          fixedCount: fixed.length / 3,
        }
      }
    }
  }

  private freeGlyphs() {
    if (this.glyphs) {
      this.gl.deleteVertexArray(this.glyphs.vao)
      this.gl.deleteBuffer(this.glyphs.buffer)
      this.glyphs = undefined
    }
  }

  private freeArrows() {
    if (this.arrows) {
      this.gl.deleteVertexArray(this.arrows.vao)
      this.gl.deleteBuffer(this.arrows.buffer)
      this.arrows = undefined
    }
  }

  private clearResultAttributes() {
    const surface = this.volumeMesh
    if (!surface) return
    const gl = this.gl
    gl.bindVertexArray(surface.vaos[0]!)
    gl.disableVertexAttribArray(3)
    gl.disableVertexAttribArray(4)
    gl.bindVertexArray(null)
    surface.resultBuffers.forEach((buffer) => gl.deleteBuffer(buffer))
    surface.resultBuffers = []
  }

  private freeResultMarker() {
    if (this.resultMarker) {
      this.gl.deleteVertexArray(this.resultMarker.vao)
      this.gl.deleteBuffer(this.resultMarker.buffer)
      this.resultMarker = undefined
    }
  }

  private freeMesh() {
    this.freeArrows()
    this.freeGlyphs()
    this.partMesh = undefined
    this.mesh?.vaos.forEach((v) => this.gl.deleteVertexArray(v))
    this.mesh?.buffers.forEach((b) => this.gl.deleteBuffer(b))
    this.gl.deleteTexture(this.entityTexture ?? null)
    this.entityTexture = undefined
    this.mesh = undefined
  }

  private freeVolumeMesh() {
    this.resultFields = null
    this.freeResultMarker()
    this.volumeMesh?.vaos.forEach((v) => this.gl.deleteVertexArray(v))
    this.volumeMesh?.buffers.forEach((b) => this.gl.deleteBuffer(b))
    this.volumeMesh?.resultBuffers.forEach((b) => this.gl.deleteBuffer(b))
    this.volumeMesh = undefined
  }

  private ndc(x: number, y: number) {
    const r = this.canvas.getBoundingClientRect()
    return [((x - r.left) / r.width) * 2 - 1, 1 - ((y - r.top) / r.height) * 2] as const
  }

  private pick(x: number, y: number): EntityTarget | null {
    const { gl, targets, mesh, programs: p } = this
    if (!targets || !mesh) return null
    const { width: w, height: h } = this.canvas
    const [nx, ny] = this.ndc(x, y)
    const px = Math.floor(((nx + 1) * w) / 2)
    const py = Math.floor(((ny + 1) * h) / 2)
    if (px < 0 || py < 0 || px >= w || py >= h) return null

    gl.bindFramebuffer(GL.FRAMEBUFFER, targets.framebuffers[4]!)
    gl.viewport(0, 0, w, h)
    gl.enable(GL.DEPTH_TEST)
    gl.clearBufferuiv(GL.COLOR, 0, new Uint32Array(4))
    gl.clear(GL.DEPTH_BUFFER_BIT)
    const view = this.camera.view()
    const partView = this.options.plate ? view : modelView(view, this.rotation)
    const proj = this.camera.projection()[0]
    let u = p.pickFace.u
    gl.useProgram(p.pickFace.program)
    gl.uniformMatrix4fv(u.uView!, false, partView)
    gl.uniformMatrix4fv(u.uProj!, false, proj)
    gl.uniform1f(u.uDeformation!, this.deformation)
    gl.uniform1ui(u.uType!, 0)
    gl.bindVertexArray(mesh.vaos[0]!)
    gl.drawElements(GL.TRIANGLES, mesh.indexCount, GL.UNSIGNED_INT, 0)

    gl.depthFunc(GL.LEQUAL)
    if (this.plate) {
      gl.colorMask(false, false, false, false)
      gl.uniformMatrix4fv(u.uView!, false, view)
      gl.uniform1f(u.uDeformation!, 0)
      gl.bindVertexArray(this.plate.vao)
      gl.drawElements(GL.TRIANGLES, this.plate.indexCount, GL.UNSIGNED_INT, 0)
      gl.colorMask(true, true, true, true)
    }
    if (!this.options.plate) {
      u = p.pickEdge.u
      gl.useProgram(p.pickEdge.program)
      gl.uniformMatrix4fv(u.uView!, false, partView)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.uniform2f(u.uViewport!, w, h)
      gl.uniform1f(u.uWidth!, 12 * devicePixelRatio)
      gl.uniform1ui(u.uType!, 1)
      gl.bindVertexArray(mesh.vaos[1]!)
      gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, mesh.edgeCount)

      u = p.pickVertex.u
      gl.useProgram(p.pickVertex.program)
      gl.uniformMatrix4fv(u.uView!, false, partView)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.uniform2f(u.uViewport!, w, h)
      gl.uniform1f(u.uWidth!, 20 * devicePixelRatio)
      gl.uniform1i(u.uSizeByState!, 0)
      gl.uniform1f(u.uPickOffset!, 0.000002)
      gl.uniform1ui(u.uType!, 2)
      gl.depthFunc(GL.LESS)
      gl.bindVertexArray(mesh.vaos[2]!)
      gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, mesh.vertexCount)
    }
    gl.depthFunc(GL.LESS)

    const pixel = new Uint32Array(4)
    gl.readPixels(px, py, 1, 1, GL.RGBA_INTEGER, GL.UNSIGNED_INT, pixel)
    gl.bindFramebuffer(GL.FRAMEBUFFER, null)
    gl.disable(GL.DEPTH_TEST)
    const value = pixel[0]!
    if (!value) return null
    return { type: ENTITY_TYPES[value >>> 30]!, id: (value & 0x3fffffff) - 1 }
  }

  private setHover(target: EntityTarget | null) {
    if (this.hover?.type === target?.type && this.hover?.id === target?.id) return
    this.hover = target
    this.options.onHover?.(target)
    this.updateEntityState()
  }

  private listen() {
    const c = this.canvas
    const signal = this.events.signal
    const on: HTMLCanvasElement['addEventListener'] = (
      type: string,
      fn: EventListenerOrEventListenerObject,
      extra?: AddEventListenerOptions | boolean,
    ) => c.addEventListener(type, fn, { signal, ...(extra as object) })

    on('webglcontextlost', () => {
      this.lost = true
      cancelAnimationFrame(this.frame)
    })
    on('contextmenu', (e) => e.preventDefault())
    on('dblclick', () => {
      this.setHover(null)
      this.fit(!this.options.plate)
    })
    on(
      'wheel',
      (e) => {
        e.preventDefault()
        this.setHover(null)
        this.camera.zoom(
          Math.exp(e.deltaY * (e.deltaMode ? 0.05 : 0.0015)),
          ...this.ndc(e.clientX, e.clientY),
        )
        this.symbolsStale = true
        this.request()
      },
      { passive: false },
    )
    on('pointerdown', (e) => {
      c.setPointerCapture(e.pointerId)
      if (e.button === 0) {
        if (this.down) this.down.multiple = true
        else
          this.down = {
            id: e.pointerId,
            x: e.clientX,
            y: e.clientY,
            dragged: false,
            multiple: false,
          }
      }
      this.setHover(null)
      this.pointers.set(e.pointerId, [e.clientX, e.clientY])
    })
    on('pointerup', (e) => {
      const down = this.down
      if (down?.id === e.pointerId) {
        this.down = undefined
        if (
          e.button === 0 &&
          this.picking &&
          !down.dragged &&
          !down.multiple &&
          this.pointers.size === 1
        )
          this.onSelect(this.pick(e.clientX, e.clientY), e.shiftKey)
      }
      this.pointers.delete(e.pointerId)
    })
    const cancel = (e: PointerEvent) => {
      if (this.down?.id === e.pointerId) this.down = undefined
      this.pointers.delete(e.pointerId)
    }
    on('pointercancel', cancel)
    on('lostpointercapture', cancel)
    on('pointerleave', () => {
      if (!this.pointers.size) this.setHover(null)
    })
    on('pointermove', (e) => {
      const last = this.pointers.get(e.pointerId)
      if (!last) {
        if (this.picking && !this.pointers.size) this.setHover(this.pick(e.clientX, e.clientY))
        return
      }
      if (
        this.down?.id === e.pointerId &&
        Math.hypot(e.clientX - this.down.x, e.clientY - this.down.y) > 4
      )
        this.down.dragged = true
      const before = [...this.pointers.values()]
      this.pointers.set(e.pointerId, [e.clientX, e.clientY])
      if (before.length === 1) {
        const [dx, dy] = [e.clientX - last[0], e.clientY - last[1]]
        if (e.buttons & 2 || e.shiftKey) {
          const r = c.getBoundingClientRect()
          this.camera.pan((dx / r.width) * 2, (-dy / r.height) * 2)
        } else this.camera.orbit(dx, dy)
      } else if (before.length === 2) {
        const after = [...this.pointers.values()]
        const mid = (p: [number, number][]) =>
          this.ndc((p[0]![0] + p[1]![0]) / 2, (p[0]![1] + p[1]![1]) / 2)
        const [m0, m1] = [mid(before), mid(after)]
        this.camera.pan(m1[0] - m0[0], m1[1] - m0[1])
        this.camera.zoom(span(before) / Math.max(span(after), 1), ...m1)
        this.symbolsStale = true
      }
      this.request()
    })
  }
}
