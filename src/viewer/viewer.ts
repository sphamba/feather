import type { BucklingData } from '@/core'
import { bounds, faceAreas, type GeneratedMesh, type PartMesh } from '@/mesh'
import {
  identityRotation,
  interpolateRotation,
  partToUsage,
  usageBounds,
  usageToPart,
  type Rotation,
  type Vector3,
} from '@/orientation'
import { UNITS, type Load, type Support, type Unit } from '@/stores/project'
import { Camera, tweenView, viewOf, type View } from './camera'
import {
  resultColorMap,
  stressValues,
  warpDisplacement,
  type Result,
  type ResultField,
  type ResultFields,
} from './result'
import { sliceCap } from './slice'
import type { SymbolRequest, SymbolResult } from './symbols.worker'
import arrowFrag from './shaders/arrow.frag.glsl?raw'
import arrowVert from './shaders/arrow.vert.glsl?raw'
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
import impostorCommon from './shaders/impostor-common.glsl?raw'
import pickImpostorFrag from './shaders/pick-impostor.frag.glsl?raw'
import vertexFrag from './shaders/vertex.frag.glsl?raw'
import vertexVert from './shaders/vertex.vert.glsl?raw'
import { boxDimensions, gizmoAxes, type ViewerOverlay } from './overlay'
import { localizedLoadRegion, nearestSurfacePoint, rayHit } from './load-region'

const GL = WebGL2RenderingContext
const stacked = window.matchMedia('(max-width: 960px)')
const FIT_DISTANCE_PER_RADIUS = Math.sqrt(1 + 1 / Math.tan((35 * Math.PI) / 360) ** 2)
const FORCE_ARROW_LINE_WIDTH = 8
const SYMBOL_ZOOM_DELAY = 200
const impostor = (fragment: string) => `${impostorCommon}\n${fragment}`

const span = (p: [number, number][]) => Math.hypot(p[0]![0] - p[1]![0], p[0]![1] - p[1]![1])
const axisIndex = (axis: SliceSettings['axis']) => (axis === 'x' ? 0 : axis === 'y' ? 1 : 2)
const dot = (a: ArrayLike<number>, b: ArrayLike<number>) =>
  a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!
const fieldValues = (fields: ResultFields, field: ResultField) =>
  (field === 'stress' ? fields.stressUsage : undefined) ?? fields[field] ?? fields.stress

export function layerOrigin(
  box: [ArrayLike<number>, ArrayLike<number>],
  direction: ArrayLike<number>,
) {
  let result = Infinity
  for (let corner = 0; corner < 8; corner++) {
    const point = [0, 1, 2].map((axis) => box[(corner >> axis) & 1]![axis]!)
    result = Math.min(result, dot(point, direction))
  }
  return result
}

export function normalizedBucklingMode(result: BucklingData, mode: number, diagonal: number) {
  const count = result.factors.length
  if (!count || mode < 0 || mode >= count || result.modes.length % count !== 0) return null
  const factor = result.factors[mode]!
  if (!Number.isFinite(factor) || factor <= 0) return null
  const length = result.modes.length / count
  if (length % 3 !== 0) return null
  const source = result.modes.subarray(mode * length, (mode + 1) * length)
  let sourceMax = 0
  for (let i = 0; i < length; i += 3)
    sourceMax = Math.max(sourceMax, Math.hypot(source[i]!, source[i + 1]!, source[i + 2]!))
  const scale = sourceMax > 0 && diagonal > 0 ? (0.1 * diagonal) / sourceMax : 0
  const displacement = new Float32Array(length)
  const scalar = new Float32Array(length / 3)
  for (let i = 0; i < length; i += 3) {
    for (let axis = 0; axis < 3; axis++) displacement[i + axis] = source[i + axis]! * scale
    scalar[i / 3] = Math.hypot(displacement[i]!, displacement[i + 1]!, displacement[i + 2]!)
  }
  return { displacement, scalar, max: sourceMax * scale }
}

/** Per-node displacement from per-surface-vertex displacement. */
export function nodeDisplacement(
  displacement: Float32Array,
  surfaceNodes: Uint32Array,
  count: number,
) {
  const nodes = new Float32Array(count * 3)
  surfaceNodes.forEach((node, i) => nodes.set(displacement.subarray(i * 3, i * 3 + 3), node * 3))
  return nodes
}

type ActiveBuckling = NonNullable<ReturnType<typeof normalizedBucklingMode>> & {
  result: BucklingData
  mode: number
}

type EntityType = 'face' | 'edge' | 'vertex'
type EntityTarget = { type: EntityType; id: number }
type EntitySelection = { type: EntityType; ids: number[] }
type EntityHighlight = EntityTarget & { color?: 'support' | 'load' }
type HighlightPosition = { x: number; y: number; visible: boolean; text: string }
type ScreenEnd = { x: number; y: number; visible: boolean; hidden: boolean }
export type LabelAnchor = ScreenEnd & { id: number; ends: ScreenEnd[] }
/**
 * Leader lines per panel or label, one per target entity. Each line end of a label has its own ray
 * test on the whole part mesh, so this bounds the cost of a label with many entities.
 */
export const MAX_LEADERS = 8
/** Label id of the first labeled result marker. The next markers go down from it. */
export const MARKER_LABEL = -2
/**
 * Boundary triangles above which `setVolumeMesh` can stall a frame. The upload also holds every
 * node and tet edge of the mesh, so at this size it is some tens of MB and takes more than one
 * 60 Hz frame.
 */
export const MESH_UPLOAD_SPINNER_TRIANGLES = 100_000
type Marker = { vao: WebGLVertexArrayObject; buffer: WebGLBuffer; position: Vector3 }
const ENTITY_TYPES = ['face', 'edge', 'vertex'] as const

export function highlightCenter(
  mesh: PartMesh,
  targets: readonly EntityTarget[],
): [number, number, number] | null {
  const byType = {
    face: new Set<number>(),
    edge: new Set<number>(),
    vertex: new Set<number>(),
  }
  for (const { type, id } of targets) byType[type].add(id)
  const center = [0, 0, 0]
  let count = 0
  const add = (positions: Float32Array, offset: number) => {
    for (let axis = 0; axis < 3; axis++) center[axis]! += positions[offset + axis]!
    count++
  }
  for (let vertex = 0; vertex < mesh.faceIds.length; vertex++)
    if (byType.face.has(mesh.faceIds[vertex]!)) add(mesh.positions, vertex * 3)
  for (let endpoint = 0; endpoint < mesh.edgeIds.length; endpoint++)
    if (byType.edge.has(mesh.edgeIds[endpoint]!)) add(mesh.edgePositions, endpoint * 3)
  for (const id of byType.vertex) {
    const offset = id * 3
    if (id >= 0 && offset + 2 < mesh.vertexPositions.length) add(mesh.vertexPositions, offset)
  }
  return count ? (center.map((value) => value / count) as [number, number, number]) : null
}

/** One point per target entity, at most `MAX_LEADERS`, with `point` for the entity `pointId`. */
function entityPoints(
  mesh: PartMesh,
  { type, ids }: EntitySelection,
  point?: number[] | null,
  pointId?: number,
) {
  const first = point && pointId !== undefined && ids.includes(pointId) ? [pointId] : []
  return [...first, ...ids.filter((id) => id !== first[0])].slice(0, MAX_LEADERS).flatMap((id) => {
    const end = id === first[0] ? point : highlightCenter(mesh, [{ type, id }])
    return end ? [end] : []
  })
}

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
  lineDisplacement: WebGLBuffer
  surfaceNodes: Uint32Array
  nodeCount: number
  indexCount: number
  lineCount: number
}

export interface SliceSettings {
  on: boolean
  axis: 'x' | 'y' | 'z'
  offset: number
  flip: boolean
}

interface ActiveSlice {
  settings: SliceSettings
  result: Result
  rotation: Rotation
}

interface GpuSlice {
  planeVao: WebGLVertexArrayObject
  capVao: WebGLVertexArrayObject
  buffers: WebGLBuffer[]
  capCount: number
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

/** `view` times the rigid motion of a mode: translation from components 0 to 2, rotation from components 3 to 5 around `center`. */
export function motionView(view: Float32Array, mode: number[], center: number[], scale: number) {
  const [tx = 0, ty = 0, tz = 0, ...turn] = mode.map((value) => value * scale)
  const angle = Math.hypot(...turn)
  const [x, y, z] = angle ? turn.map((value) => value / angle) : [0, 0, 1]
  const [c, s, k] = [Math.cos(angle), Math.sin(angle), 1 - Math.cos(angle)]
  const r: Rotation = [
    c + x! * x! * k,
    x! * y! * k - z! * s,
    x! * z! * k + y! * s,
    y! * x! * k + z! * s,
    c + y! * y! * k,
    y! * z! * k - x! * s,
    z! * x! * k - y! * s,
    z! * y! * k + x! * s,
    c + z! * z! * k,
  ]
  const result = modelView(view, r)
  const d = [tx, ty, tz].map(
    (t, row) =>
      t +
      center[row]! -
      r[row * 3]! * center[0]! -
      r[row * 3 + 1]! * center[1]! -
      r[row * 3 + 2]! * center[2]!,
  )
  for (let row = 0; row < 4; row++)
    result[12 + row] =
      view[12 + row]! + view[row]! * d[0]! + view[4 + row]! * d[1]! + view[8 + row]! * d[2]!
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
  private slice?: ActiveSlice
  private sliceGpu?: GpuSlice
  private sliceStale = false
  private capStale = false
  private sliceBox?: [Vector3, Vector3]
  private clip = new Float32Array(4)
  private field: ResultField = 'stress'
  private fieldMax = 1
  private resultMax = 1
  private deformation = 0
  private layerStep = 0
  private layerDirection: Vector3 = [0, 0, 1]
  private layerPitch = 0.4
  private layerOrigin = 0
  private buckling: ActiveBuckling | null = null
  private bucklingStarted = 0
  private reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)')
  private motion?: { mode: number[]; center: number[]; start: number }
  private motionTimer = 0
  private bands = 0
  private colorMap: WebGLTexture
  private resultMarkers: Marker[] = []
  private markerLabelPoints: number[][] = []
  private hoverPoint?: Marker
  private hoverFrame = 0
  private hoverAt: [number, number] = [0, 0]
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
  private symbolTimer = 0
  private symbolWorker?: Worker
  private symbolMesh?: PartMesh
  private symbolGeneration = 0
  private symbolBusy = false
  private symbolQueued = false
  private zoomBuild = false
  private showMeshLines = true
  private showEdges = true
  private picking = false
  private facesOnly = false
  private anchors: number[][] = []
  private turn?: {
    start: number
    duration: number
    view?: [View, View]
    rotation: Rotation
    pivot: Vector3
    center: number[]
  }
  private labelAnchors?: {
    id: number
    point: number[]
    ends: { point: number[]; at?: number[] }[]
  }[]
  private surfaceCenter?: number[]
  private hidden = new Map<number, boolean[]>()
  private hiddenAt = -Infinity
  private hiddenTimer = 0
  private points: number[] = []
  private sourceMesh?: PartMesh
  private vertexBuffer?: WebGLBuffer
  private hover: EntityTarget | null = null
  private highlight: EntityHighlight[] = []
  private highlightText = ''
  private selected: EntitySelection = { type: 'face', ids: [] }
  private entityState = new Uint8Array()
  private stateCount: Record<EntityType, number> = { face: 0, edge: 0, vertex: 0 }
  private stateOffset: Record<EntityType, number> = { face: 0, edge: 0, vertex: 0 }
  private entityTextureSize: [number, number] = [1, 1]
  private entityTexture?: WebGLTexture
  private loadMaskTexture?: WebGLTexture
  private loadMaskSize: [number, number] = [1, 1]
  private loadSegmentsTexture?: WebGLTexture
  private loadSegmentsSize: [number, number] = [1, 1]
  private loadSegmentCount = 0
  private zoneRadius = 0
  private zoneClip = false
  private appliedZones?: { mesh: PartMesh; mask: Uint8Array; segments: number[] }
  private box?: [number[], number[]]
  private boxLines?: { vao: WebGLVertexArrayObject; buffer: WebGLBuffer }
  private frame = 0
  private lost = false
  private pointers = new Map<number, [number, number]>()
  private down?: { id: number; x: number; y: number; dragged: boolean; multiple: boolean }
  private pointerType = 'mouse'
  private lastTap?: { time: number; x: number; y: number }
  private observer: ResizeObserver
  private events = new AbortController()

  constructor(
    private canvas: HTMLCanvasElement,
    private onSelect: (
      target: EntityTarget | null,
      toggle: boolean,
      hit: { point: number[] | null; screen: [number, number] },
    ) => void,
    private options: {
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
    this.programs = {
      mesh: this.program(meshVert, meshFrag),
      pickFace: this.program(meshVert, pickFrag),
      pickEdge: this.program(edgeVert, impostor(pickImpostorFrag)),
      pickVertex: this.program(vertexVert, impostor(pickImpostorFrag)),
      line: this.program(lineVert, lineFrag),
      edge: this.program(edgeVert, impostor(edgeFrag)),
      vertex: this.program(vertexVert, impostor(vertexFrag)),
      arrow: this.program(arrowVert, arrowFrag),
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

    // A resize clears the canvas. The draw here comes before the paint, so the view never shows empty.
    this.observer = new ResizeObserver(([entry]) => {
      this.setSize(entry!.contentRect.width, entry!.contentRect.height)
      if (this.lost) return
      cancelAnimationFrame(this.frame)
      this.frame = 0
      this.draw()
    })
    this.observer.observe(canvas)
    this.listen()
  }

  private setSize(width: number, height: number) {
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

  setMesh(mesh: PartMesh, preserveCamera = false) {
    const gl = this.gl
    this.freeVolumeMesh()
    this.freeMesh()
    this.sourceMesh = mesh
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
    const positions = new Float32Array(mesh.indices.length * 3)
    const normals = new Float32Array(mesh.indices.length * 3)
    const faceIds = new Uint32Array(mesh.indices.length)
    const triangleIds = new Uint32Array(mesh.indices.length)
    const indices = new Uint32Array(mesh.indices.length)
    for (let corner = 0; corner < mesh.indices.length; corner++) {
      const source = mesh.indices[corner]!
      positions.set(mesh.positions.subarray(source * 3, source * 3 + 3), corner * 3)
      normals.set(mesh.normals.subarray(source * 3, source * 3 + 3), corner * 3)
      faceIds[corner] = mesh.faceIds[source]!
      triangleIds[corner] = Math.floor(corner / 3)
      indices[corner] = corner
    }
    attribute(0, positions, 3)
    attribute(1, normals, 3)
    attribute(2, faceIds, 1)
    attribute(5, triangleIds, 1)
    buffer(GL.ELEMENT_ARRAY_BUFFER, indices)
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
    this.vertexBuffer = buffers[buffers.length - 1]
    gl.vertexAttribDivisor(0, 1)
    gl.bindVertexArray(null)
    this.mesh = {
      vaos,
      buffers,
      indexCount: mesh.indices.length,
      edgeCount: mesh.edgePositions.length / 6,
      vertexCount: 0,
    }
    this.uploadVertices()
    this.hover = null
    this.hoverPoint = this.updateMarker(this.hoverPoint, null)
    this.options?.onHover?.(null)
    this.highlight = []
    this.highlightText = ''
    this.options.onHighlightMove?.(null)
    this.selected = { type: 'face', ids: [] }
    this.updateEntityState()
    this.updateLoadRegion()
    this.partBox = this.options.plate
      ? bounds(mesh.positions)
      : usageBounds(mesh.positions, this.rotation)
    this.updateLayerOrigin()
    this.setBox(preserveCamera)
    this.updateArrows()
    this.request()
  }

  setPlate(size: number, sizeMm: number) {
    const gl = this.gl
    if (this.plate) {
      gl.deleteVertexArray(this.plate.vao)
      gl.deleteVertexArray(this.plate.linesVao)
      this.plate.buffers.forEach((buffer) => gl.deleteBuffer(buffer))
    }
    gl.deleteTexture(this.plateLabel ?? null)
    const data = plateGeometry(size)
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

    const a = size * 0.46
    const z = size * 0.0002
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
    const cross = size * 0.05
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
      size,
    }
    this.plateBox = [
      [-size / 2, -size / 2, -size * 0.01],
      [size / 2, size / 2, 0],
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
    if (!preserveCamera || this.options.plate) this.fit(preserveCamera || preserveRotation)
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
    buffer(GL.ARRAY_BUFFER, new Float32Array(mesh.linePositions.length))
    gl.enableVertexAttribArray(3)
    gl.vertexAttribPointer(3, 3, GL.FLOAT, false, 0, 0)
    const lineDisplacement = buffers[buffers.length - 1]!
    buffer(GL.ELEMENT_ARRAY_BUFFER, mesh.lineIndices)
    gl.bindVertexArray(null)
    this.volumeMesh = {
      vaos,
      buffers,
      resultBuffers: [],
      lineDisplacement,
      surfaceNodes: mesh.surfaceNodes,
      nodeCount: mesh.linePositions.length / 3,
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
      for (const [location, size] of [
        [3, 3],
        [4, 1],
      ] as const) {
        const buffer = gl.createBuffer()
        gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
        gl.enableVertexAttribArray(location)
        gl.vertexAttribPointer(location, size, GL.FLOAT, false, 0, 0)
        surface.resultBuffers.push(buffer)
      }
      gl.bindVertexArray(null)
      this.uploadResult()
    }
    this.request()
  }

  private uploadResult() {
    const surface = this.volumeMesh
    if (!this.resultFields || surface?.resultBuffers.length !== 2) return
    const displacement =
      this.buckling?.displacement ?? warpDisplacement(this.resultFields, this.field)
    const gl = this.gl
    for (const [buffer, data] of [
      [surface.resultBuffers[0]!, displacement],
      [
        surface.resultBuffers[1]!,
        this.buckling?.scalar ?? fieldValues(this.resultFields, this.field),
      ],
      [
        surface.lineDisplacement,
        nodeDisplacement(displacement, surface.surfaceNodes, surface.nodeCount),
      ],
    ] as const) {
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
      gl.bufferData(GL.ARRAY_BUFFER, data, GL.DYNAMIC_DRAW)
    }
  }

  setField(field: ResultField, max: number) {
    if (this.field === field && this.resultMax === max) return
    this.field = field
    this.resultMax = max
    this.fieldMax = this.buckling?.max ?? max
    this.capStale = true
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
    this.uploadResult()
    this.request()
  }

  setBuckling(result: BucklingData | null, mode = 0) {
    if (result === this.buckling?.result && mode === this.buckling.mode) return
    const box = this.partBox
    const diagonal = box ? Math.hypot(...box[0].map((value, axis) => box[1][axis]! - value)) : 0
    const normalized = result ? normalizedBucklingMode(result, mode, diagonal) : null
    this.buckling = result && normalized ? { result, mode, ...normalized } : null
    this.labelAnchors = undefined
    this.bucklingStarted = performance.now()
    this.fieldMax = this.buckling?.max ?? this.resultMax
    this.capStale = true
    this.uploadResult()
    this.request()
  }

  private displayDeformation() {
    if (!this.buckling) return this.deformation
    if (this.reducedMotion.matches) return 1
    const time = ((performance.now() - this.bucklingStarted) / 1600) * Math.PI * 2
    return 0.5 - 0.5 * Math.cos(time)
  }

  setDeformation(k: number) {
    if (this.deformation === k) return
    this.deformation = k
    this.capStale = true
    this.request()
  }

  setSlice(settings: SliceSettings | null, result: Result | null, rotation: Rotation) {
    this.slice =
      settings?.on && result
        ? { settings: { ...settings }, result, rotation: [...rotation] as Rotation }
        : undefined
    this.sliceStale = true
    this.capStale = true
    this.clip.fill(0)
    this.updateClip()
    this.request()
  }

  private updateClip() {
    if (!this.slice) {
      this.sliceBox = undefined
      return
    }
    const { settings, result, rotation } = this.slice
    const axis = axisIndex(settings.axis)
    const box = usageBounds(result.nodePositions, rotation)
    const normal: Vector3 = [0, 0, 0]
    const origin = box[0].map((value, index) => (value + box[1][index]!) / 2) as Vector3
    normal[axis] = settings.flip ? -1 : 1
    origin[axis] = settings.offset
    const partNormal = usageToPart(normal, rotation)
    const partOrigin = usageToPart(origin, rotation)
    this.clip.set([...partNormal, -dot(partNormal, partOrigin)])
    this.sliceBox = box
  }

  setLayers(step: number, direction: Vector3, pitch: number) {
    this.layerStep = step
    this.layerDirection = [...direction]
    this.layerPitch = Number.isFinite(pitch) ? Math.max(1e-6, pitch) : 0.4
    this.updateLayerOrigin()
    this.request()
  }

  private updateLayerOrigin() {
    if (!this.partMesh) return
    const direction: Vector3 = this.options.plate ? [0, 0, 1] : this.layerDirection
    this.layerOrigin = layerOrigin(bounds(this.partMesh.positions), direction)
  }

  private layerUniforms(u: Record<string, WebGLUniformLocation>, on: boolean) {
    const direction: Vector3 = this.options.plate ? [0, 0, 1] : this.layerDirection
    this.gl.uniform1i(u.uLayers!, on && (this.options.plate || this.layerStep > 0) ? 1 : 0)
    this.gl.uniform3f(u.uLayerDirection!, ...direction)
    this.gl.uniform1f(u.uLayerPitch!, this.layerPitch)
    this.gl.uniform1f(u.uLayerOrigin!, this.layerOrigin)
  }

  setBands(n: number) {
    const bands = n === 0 ? 0 : Math.min(20, Math.max(2, Math.round(n)))
    if (this.bands === bands) return
    this.bands = bands
    this.request()
  }

  /**
   * Each marker with an undeformed point in `labelPoints` gets a label anchor. The ray test for
   * the hidden state uses the nearest part surface point to it: the part mesh does not deform and
   * the point can be a node inside the part.
   */
  setResultMarkers(positions: number[][], labelPoints: number[][] = []) {
    this.markerLabelPoints = labelPoints
    this.labelAnchors = undefined
    this.hiddenAt = -Infinity
    if (this.resultMarkers.length > positions.length) this.request()
    this.resultMarkers.slice(positions.length).forEach((marker) => this.freeMarker(marker))
    this.resultMarkers = positions.map((position, index) =>
      this.updateMarker(this.resultMarkers[index], position)!,
    )
  }

  private updateMarker(marker: Marker | undefined, position: number[] | null) {
    if (position ? marker?.position.every((value, axis) => value === position[axis]) : !marker)
      return marker
    this.freeMarker(marker)
    this.request()
    if (!position) return undefined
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
    return { vao, buffer, position: [...position] as Vector3 }
  }

  /**
   * Turns the camera the least so that the target normal is at most 45° from the view direction
   * (no turn below 50° when the anchor shows), with the same distance. Then pans the anchor to the
   * center of `free`, a rectangle of the canvas in pixels.
   */
  turnTo({ type, ids }: EntitySelection, free?: { x: number; y: number; w: number; h: number }) {
    const mesh = this.partMesh
    const box = this.partBox
    const point =
      mesh &&
      highlightCenter(
        mesh,
        ids.map((id) => ({ type, id })),
      )
    if (!mesh || !box || !point) return
    const center = partToUsage(point, this.rotation)
    const areas = type === 'face' ? faceAreas(mesh) : []
    const normal =
      type === 'face'
        ? partToUsage(
            [0, 1, 2].map((axis) =>
              ids.reduce((sum, id) => sum + (areas[id]?.vector[axis] ?? 0), 0),
            ) as Vector3,
            this.rotation,
          )
        : center.map((value, axis) => value - (box[0][axis]! + box[1][axis]!) / 2)
    const length = Math.hypot(...normal)
    if (!length) return
    const camera = this.camera
    const { yaw, pitch } = camera
    const { clientWidth: w, clientHeight: h } = this.canvas
    const area = free ?? { x: 0, y: 0, w, h }
    const shown = camera.project(center, w, h)
    const inside =
      shown.visible &&
      shown.x >= area.x &&
      shown.x <= area.x + area.w &&
      shown.y >= area.y &&
      shown.y <= area.y + area.h
    const back = [Math.cos(pitch) * Math.cos(yaw), Math.cos(pitch) * Math.sin(yaw), Math.sin(pitch)]
    const n = normal.map((value) => value / length)
    const cos = back.reduce((sum, value, axis) => sum + value * n[axis]!, 0)
    const angle = Math.acos(Math.max(-1, Math.min(1, cos)))
    const DEG = Math.PI / 180
    if (shown.visible && angle <= 50 * DEG && inside) return
    let [newYaw, newPitch] = [yaw, pitch]
    if (!shown.visible || angle > 50 * DEG) {
      const side = n.map((value, axis) => value - cos * back[axis]!)
      const size = Math.hypot(...side)
      const toward =
        size > 1e-6 ? side.map((value) => value / size) : [-Math.sin(yaw), Math.cos(yaw), 0]
      const phi = Math.max(0, angle - 45 * DEG)
      const view = back.map((value, axis) => Math.cos(phi) * value + Math.sin(phi) * toward[axis]!)
      const turn = Math.atan2(view[1]!, view[0]!) - yaw
      if (Math.hypot(view[0]!, view[1]!) > 1e-6)
        newYaw = yaw + Math.atan2(Math.sin(turn), Math.cos(turn))
      newPitch = Math.max(
        -89 * DEG,
        Math.min(89 * DEG, Math.asin(Math.max(-1, Math.min(1, view[2]!)))),
      )
    }
    this.animate(() => {
      Object.assign(camera, { yaw: newYaw, pitch: newPitch, target: center })
      camera.pan(((area.x + area.w / 2) * 2) / w - 1, 1 - ((area.y + area.h / 2) * 2) / h)
    }, 400)
  }

  /** Applies the final view and part rotation at once, then draws a short tween to them from the shown state. */
  private animate(apply: () => void, duration = 250) {
    const view = viewOf(this.camera)
    const [rotation, offset] = this.shownModel()
    const [lo, hi] = this.partMesh
      ? bounds(this.partMesh.positions)
      : [
          [0, 0, 0],
          [0, 0, 0],
        ]
    const pivot = lo.map((value, axis) => (value + hi[axis]!) / 2) as Vector3
    const center = partToUsage(pivot, rotation).map((value, axis) => value + offset[axis]!)
    apply()
    const to = viewOf(this.camera)
    this.turn = { start: performance.now(), duration, view: [view, to], rotation, pivot, center }
    this.request()
  }

  private turnProgress() {
    if (!this.turn || this.reducedMotion.matches) return 1
    const t = Math.min(1, (performance.now() - this.turn.start) / this.turn.duration)
    return t * t * (3 - 2 * t)
  }

  /** The shown part rotation and usage offset: the part turns about its box center, which moves on a line. */
  private shownModel(k = this.turnProgress()): [Rotation, number[]] {
    const turn = this.turn
    if (!turn || k >= 1) return [this.rotation, [0, 0, 0]]
    const rotation = interpolateRotation(turn.rotation, this.rotation, k)
    const end = partToUsage(turn.pivot, this.rotation)
    const now = partToUsage(turn.pivot, rotation)
    return [
      rotation,
      turn.center.map((value, axis) => value + (end[axis]! - value) * k - now[axis]!),
    ]
  }

  private stepTurn() {
    const k = this.turnProgress()
    const model = this.shownModel(k)
    if (!this.turn) return model
    if (this.turn.view) {
      Object.assign(this.camera, tweenView(...this.turn.view, k))
      this.symbolsStale = true
    }
    if (k < 1) this.request()
    else {
      if (this.turn.view) this.updateArrows()
      this.turn = undefined
    }
    return model
  }

  showWeakPoint(point: [number, number, number]) {
    this.camera.focus(partToUsage(point, this.rotation))
    this.request()
  }

  setShowEdges(show: boolean) {
    if (this.showEdges === show) return
    this.showEdges = show
    this.request()
  }

  setShowMeshLines(show: boolean) {
    if (this.showMeshLines === show) return
    this.showMeshLines = show
    this.request()
  }

  setPoints(points: number[]) {
    this.points = [...points]
    if (!this.sourceMesh) return
    this.uploadVertices()
    this.updateEntityState()
    this.updateLoadRegion()
    this.updateArrows()
    this.request()
  }

  setAnchor(point: number[] | null, target?: EntitySelection, pointId?: number) {
    this.anchors =
      target && this.partMesh
        ? entityPoints(this.partMesh, target, point, pointId)
        : point
          ? [point]
          : []
    if (!this.anchors.length) this.options.onAnchorMove?.([])
    this.request()
  }

  private uploadVertices() {
    const gl = this.gl
    const mesh = this.sourceMesh!
    const vertexPositions = new Float32Array(mesh.vertexPositions.length + this.points.length)
    vertexPositions.set(mesh.vertexPositions)
    vertexPositions.set(this.points, mesh.vertexPositions.length)
    this.partMesh = { ...mesh, vertexPositions }
    this.labelAnchors = undefined
    this.surfaceCenter = undefined
    this.hiddenAt = -Infinity
    gl.bindBuffer(GL.ARRAY_BUFFER, this.vertexBuffer!)
    gl.bufferData(GL.ARRAY_BUFFER, vertexPositions, GL.STATIC_DRAW)
    const vertex = vertexPositions.length / 3
    this.mesh!.vertexCount = vertex
    this.stateCount = { face: mesh.faceCount, edge: mesh.edgeCount, vertex }
    this.stateOffset = { face: 0, edge: mesh.faceCount, vertex: mesh.faceCount + mesh.edgeCount }
    const count = mesh.faceCount + mesh.edgeCount + vertex
    const maxSize = gl.getParameter(GL.MAX_TEXTURE_SIZE) as number
    const width = Math.max(1, Math.min(count, maxSize))
    const height = Math.max(1, Math.ceil(count / width))
    this.entityState = new Uint8Array(width * height)
    this.entityTextureSize = [width, height]
    gl.deleteTexture(this.entityTexture ?? null)
    this.entityTexture = gl.createTexture()
    gl.bindTexture(GL.TEXTURE_2D, this.entityTexture)
    gl.texStorage2D(GL.TEXTURE_2D, 1, GL.R8UI, width, height)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, GL.NEAREST)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, GL.NEAREST)
  }

  private toPart(vector: number[]) {
    return this.options.plate ? vector : usageToPart(vector as Vector3, this.rotation)
  }

  private eye() {
    const view = this.camera.view()
    const [right, up, back] = [0, 1, 2].map((row) => [view[row]!, view[4 + row]!, view[8 + row]!])
    const origin = [0, 1, 2].map(
      (axis) => -(right![axis]! * view[12]! + up![axis]! * view[13]! + back![axis]! * view[14]!),
    )
    return { right: right!, up: up!, back: back!, origin }
  }

  private surfacePoint(x: number, y: number) {
    if (!this.partMesh) return null
    const [nx, ny] = this.ndc(x, y)
    const [proj] = this.camera.projection()
    const { right, up, back, origin } = this.eye()
    const direction = [0, 1, 2].map(
      (axis) => (right[axis]! * nx) / proj[0]! + (up[axis]! * ny) / proj[5]! - back[axis]!,
    )
    return rayHit(
      this.partMesh.positions,
      this.partMesh.indices,
      this.toPart(origin),
      this.toPart(direction),
    )
  }

  setPicking(picking: boolean, facesOnly = false) {
    if (this.picking === picking && this.facesOnly === facesOnly) return
    this.picking = picking
    this.facesOnly = facesOnly
    this.setHover(null)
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

  /** With `animate`, the part and the camera fit turn to the new rotation in a short tween. */
  setRotation(rotation: Rotation, animate = false) {
    if (this.options.plate) return
    const changed = this.rotation.some((value, axis) => value !== rotation[axis])
    if (changed) {
      const update = () => {
        this.rotation = [...rotation] as Rotation
        if (this.partMesh) this.partBox = usageBounds(this.partMesh.positions, this.rotation)
        this.setBox(false, true)
      }
      if (animate) this.animate(update)
      else {
        this.turn = undefined
        update()
      }
      this.surfaceCenter = undefined
      if (this.slice) {
        this.slice.rotation = [...rotation] as Rotation
        this.sliceStale = true
        this.capStale = true
        this.clip.fill(0)
        this.updateClip()
      }
    }
    this.updateArrows()
  }

  setHighlight(highlight: EntityHighlight[], text?: string, loadRadius?: number, clip = false) {
    this.highlight = highlight.map((target) => ({ ...target }))
    this.highlightText = text ?? ''
    this.zoneRadius = loadRadius ?? 0
    this.zoneClip = clip
    this.options?.onHighlightMove?.(null)
    this.updateEntityState()
    this.updateLoadRegion()
  }

  /** Mask bits and segment kinds: 1 selected, 2 fixed, 4 rests or lift, 8 load. */
  private updateLoadRegion() {
    this.loadSegmentCount = 0
    const mesh = this.partMesh
    if (!mesh) return
    const add = (
      mask: Uint8Array,
      segments: number[],
      { type, ids }: EntitySelection,
      radius: number,
      kind: number,
    ) => {
      if (type === 'face' || !(radius > 0 && Number.isFinite(radius))) return
      const region = localizedLoadRegion(mesh, {
        type,
        ids,
        radius,
        clip: kind === 4 || (kind === 1 && this.zoneClip),
      })
      for (let triangle = 0; triangle < region.mask.length; triangle++)
        if (region.mask[triangle]) mask[triangle] = mask[triangle]! | kind
      for (let offset = 0; offset + 5 < region.segments.length; offset += 6)
        segments.push(
          ...region.segments.subarray(offset, offset + 3),
          radius,
          ...region.segments.subarray(offset + 3, offset + 6),
          kind,
        )
    }
    if (this.appliedZones?.mesh !== mesh) {
      const mask = new Uint8Array(mesh.indices.length / 3)
      const segments: number[] = []
      for (const item of [...this.supports, ...this.loads])
        if ('radius' in item)
          add(
            mask,
            segments,
            item.target,
            item.radius ?? 0,
            item.kind === 'fixed' ? 2 : item.kind === 'force' ? 8 : 4,
          )
      this.appliedZones = { mesh, mask, segments }
    }
    const gl = this.gl
    const maxSize = gl.getParameter(GL.MAX_TEXTURE_SIZE) as number
    const size = (count: number): [number, number] => {
      const width = Math.max(1, Math.min(count, maxSize))
      return [width, Math.max(1, Math.ceil(count / width))]
    }
    const maskSize = size(this.appliedZones.mask.length)
    const mask = new Uint8Array(maskSize[0] * maskSize[1])
    mask.set(this.appliedZones.mask)
    const segments = [...this.appliedZones.segments]
    const first = this.highlight[0]
    if (first?.color)
      add(
        mask,
        segments,
        { type: first.type, ids: this.highlight.map(({ id }) => id) },
        this.zoneRadius,
        1,
      )
    if (!segments.length) return
    this.loadSegmentCount = segments.length / 8
    if (
      !this.loadMaskTexture ||
      maskSize.some((value, axis) => value !== this.loadMaskSize[axis])
    ) {
      gl.deleteTexture(this.loadMaskTexture ?? null)
      this.loadMaskTexture = gl.createTexture()
      this.loadMaskSize = maskSize
      gl.bindTexture(GL.TEXTURE_2D, this.loadMaskTexture)
      gl.texStorage2D(GL.TEXTURE_2D, 1, GL.R8UI, ...maskSize)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, GL.NEAREST)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, GL.NEAREST)
    }
    gl.bindTexture(GL.TEXTURE_2D, this.loadMaskTexture)
    gl.pixelStorei(GL.UNPACK_ALIGNMENT, 1)
    gl.texSubImage2D(GL.TEXTURE_2D, 0, 0, 0, ...maskSize, GL.RED_INTEGER, GL.UNSIGNED_BYTE, mask)
    gl.pixelStorei(GL.UNPACK_ALIGNMENT, 4)

    const segmentsSize = size(segments.length / 4)
    if (
      !this.loadSegmentsTexture ||
      segmentsSize.some((value, axis) => value !== this.loadSegmentsSize[axis])
    ) {
      gl.deleteTexture(this.loadSegmentsTexture ?? null)
      this.loadSegmentsTexture = gl.createTexture()
      this.loadSegmentsSize = segmentsSize
      gl.bindTexture(GL.TEXTURE_2D, this.loadSegmentsTexture)
      gl.texStorage2D(GL.TEXTURE_2D, 1, GL.RGBA32F, ...segmentsSize)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, GL.NEAREST)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, GL.NEAREST)
    }
    const data = new Float32Array(segmentsSize[0] * segmentsSize[1] * 4)
    data.set(segments)
    gl.bindTexture(GL.TEXTURE_2D, this.loadSegmentsTexture)
    gl.texSubImage2D(GL.TEXTURE_2D, 0, 0, 0, ...segmentsSize, GL.RGBA, GL.FLOAT, data)
    this.request()
  }

  private loadRegionUniforms(u: Record<string, WebGLUniformLocation>, on: boolean) {
    this.gl.uniform1i(u.uLoadRegionOn!, on ? 1 : 0)
    this.gl.uniform1i(u.uLoadSegmentCount!, this.loadSegmentCount)
  }

  /** Shows a ghost of the part that moves 2 times to and fro along a free mode for 3 s (spec section 5). */
  showMotion(mode: number[], center: number[]) {
    this.motion = { mode, center, start: performance.now() }
    clearTimeout(this.motionTimer)
    this.motionTimer = window.setTimeout(() => {
      this.motion = undefined
      this.request()
    }, 3000)
    this.request()
  }

  private ghostView(partView: Float32Array) {
    const box = this.partBox
    if (!this.motion || !box) return null
    const { mode, center, start } = this.motion
    const diagonal = Math.hypot(...box[0].map((value, axis) => box[1][axis]! - value))
    const reach = Math.hypot(...mode.slice(0, 3)) + (Math.hypot(...mode.slice(3)) * diagonal) / 2
    const phase = this.reducedMotion.matches
      ? 1
      : Math.sin((4 * Math.PI * (performance.now() - start)) / 3000)
    return motionView(partView, mode, center, reach ? (0.1 * diagonal * phase) / reach : 0)
  }

  setSupportsAndLoads(
    supports: Support[],
    loads: Load[],
    rotation: Rotation,
    unit: Unit,
    animate = false,
  ) {
    this.supports = supports
    this.loads = loads
    this.labelAnchors = undefined
    this.hiddenAt = -Infinity
    this.unit = unit
    this.appliedZones = undefined
    this.setRotation(rotation, animate)
    this.updateEntityState()
    this.updateLoadRegion()
    this.request()
  }

  dispose() {
    cancelAnimationFrame(this.frame)
    clearTimeout(this.hiddenTimer)
    clearTimeout(this.motionTimer)
    clearTimeout(this.symbolTimer)
    this.symbolWorker?.terminate()
    this.observer.disconnect()
    this.events.abort()
    this.gl.getExtension('WEBGL_lose_context')?.loseContext()
  }

  private centerAt(x: number, y: number) {
    this.setHover(null)
    const point = this.surfacePoint(x, y)
    this.animate(() => {
      if (!point) return this.fit(!this.options.plate)
      this.camera.target = this.options.plate ? point : partToUsage(point as Vector3, this.rotation)
    })
  }

  private fit(preserveRotation = false) {
    const box = this.options.plate ? this.partBox : this.box
    if (!box) return
    if (this.turn) this.turn.view = undefined
    this.camera.fit(...box, preserveRotation, this.options.plate ? this.box : undefined)
    if (this.options.plate) this.camera.dist *= 1.1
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
      for (const id of support.kind === 'contact' ? (support.bFaces ?? []) : [])
        if (id >= 0 && id < this.stateCount.face && !this.entityState[id]) this.entityState[id] = 6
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

  private ensureSliceGpu() {
    if (this.sliceGpu) return this.sliceGpu
    const gl = this.gl
    const buffers = Array.from({ length: 4 }, () => gl.createBuffer())
    const planeVao = gl.createVertexArray()
    gl.bindVertexArray(planeVao)
    gl.bindBuffer(GL.ARRAY_BUFFER, buffers[0]!)
    gl.bufferData(GL.ARRAY_BUFFER, new Float32Array(14 * 3), GL.DYNAMIC_DRAW)
    gl.enableVertexAttribArray(0)
    gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, 0)
    const capVao = gl.createVertexArray()
    gl.bindVertexArray(capVao)
    for (const [location, buffer] of [
      [0, buffers[1]],
      [1, buffers[2]],
      [4, buffers[3]],
    ] as const) {
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer!)
      gl.bufferData(GL.ARRAY_BUFFER, new Float32Array(), GL.DYNAMIC_DRAW)
      gl.enableVertexAttribArray(location)
      gl.vertexAttribPointer(location, location === 4 ? 1 : 3, GL.FLOAT, false, 0, 0)
    }
    gl.vertexAttribI4ui(2, 0, 0, 0, 0)
    gl.vertexAttrib3f(3, 0, 0, 0)
    gl.bindVertexArray(null)
    this.sliceGpu = {
      planeVao,
      capVao,
      buffers,
      capCount: 0,
    }
    return this.sliceGpu
  }

  private updateSlicePlane() {
    this.sliceStale = false
    if (!this.slice) return
    this.updateClip()
    const box = this.sliceBox!
    const axis = axisIndex(this.slice.settings.axis)
    const axes = [0, 1, 2].filter((index) => index !== axis)
    const diagonal = Math.hypot(...box[0].map((value, index) => box[1][index]! - value))
    const ranges = axes.map((index) => {
      const center = (box[0][index]! + box[1][index]!) / 2
      const half = ((box[1][index]! - box[0][index]!) * 1.1) / 2 + Math.max(diagonal * 0.001, 1e-9)
      return [center - half, center + half]
    })
    const corner = (a: number, b: number) => {
      const point: Vector3 = [0, 0, 0]
      point[axis] = this.slice!.settings.offset
      point[axes[0]!] = ranges[0]![a]!
      point[axes[1]!] = ranges[1]![b]!
      return point
    }
    const corners = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)]
    const order = [0, 1, 2, 0, 2, 3, 0, 1, 1, 2, 2, 3, 3, 0]
    const positions = new Float32Array(order.flatMap((index) => corners[index]!))
    const gl = this.gl
    const gpu = this.ensureSliceGpu()
    gl.bindBuffer(GL.ARRAY_BUFFER, gpu.buffers[0]!)
    gl.bufferData(GL.ARRAY_BUFFER, positions, GL.DYNAMIC_DRAW)
  }

  private updateCap() {
    this.capStale = false
    if (!this.slice) return
    if (this.buckling) {
      const gpu = this.ensureSliceGpu()
      gpu.capCount = 0
      return
    }
    const { settings, result, rotation } = this.slice
    const values = new Float32Array(result.volumeDisplacement.length / 3)
    let coreValues: ArrayLike<number> = values
    if (this.field === 'deformation') {
      for (let node = 0; node < values.length; node++)
        values[node] =
          Math.hypot(...result.volumeDisplacement.subarray(node * 3, node * 3 + 3)) *
          UNITS[this.unit]
    } else if (this.field === 'plasticStrain') {
      if (result.volumePlasticStrain)
        values.set(result.volumePlasticStrain.subarray(0, values.length))
    } else if (this.field === 'safetyFactor') {
      values.set(result.wallFI)
      coreValues = result.coreFI
    } else {
      values.set(result.wallStressUsage ?? stressValues(result.stressComponents))
      if (result.coreStressUsage) coreValues = result.coreStressUsage
      else if (result.coreStressComponents?.length === result.stressComponents.length)
        coreValues = stressValues(result.coreStressComponents)
    }
    const box = this.sliceBox!
    const axis = axisIndex(settings.axis)
    const origin = box[0].map((value, index) => (value + box[1][index]!) / 2) as Vector3
    const normal: Vector3 = [0, 0, 0]
    origin[axis] = settings.offset
    normal[axis] = 1
    const partNormal = usageToPart(normal, rotation)
    const displacement =
      this.field === 'plasticStrain'
        ? (result.volumePermanentDisplacement ?? new Float32Array(result.volumeDisplacement.length))
        : result.volumeDisplacement
    const cap = sliceCap(
      result.nodePositions,
      result.mesh.tets,
      values,
      displacement,
      usageToPart(origin, rotation),
      partNormal,
      this.displayDeformation(),
      result.mesh.prisms,
      result.mesh.rawTets,
      coreValues,
      result.mesh.pyramids,
    )
    const normals = new Float32Array(cap.positions.length)
    for (let i = 0; i < normals.length; i += 3) normals.set(partNormal, i)
    const gl = this.gl
    const gpu = this.ensureSliceGpu()
    for (const [buffer, data] of [
      [gpu.buffers[1], cap.positions],
      [gpu.buffers[2], normals],
      [gpu.buffers[3], cap.values],
    ] as const) {
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer!)
      gl.bufferData(GL.ARRAY_BUFFER, data, GL.DYNAMIC_DRAW)
    }
    gpu.capCount = cap.values.length
  }

  private clipUniforms(u: Record<string, WebGLUniformLocation>, on: boolean) {
    this.gl.uniform4fv(u.uClip!, this.clip)
    this.gl.uniform1i(u.uClipOn!, on ? 1 : 0)
  }

  private drawBoxLines(view: Float32Array, proj: Float32Array, invProj: Float32Array) {
    if (this.options.plate || this.layerStep !== 0 || !this.partBox) return
    const gl = this.gl
    if (!this.boxLines) {
      const vao = gl.createVertexArray()
      const buffer = gl.createBuffer()
      gl.bindVertexArray(vao)
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
      for (const location of [0, 1]) {
        gl.enableVertexAttribArray(location)
        gl.vertexAttribPointer(location, 3, GL.FLOAT, false, 24, location * 12)
        gl.vertexAttribDivisor(location, 1)
      }
      gl.vertexAttribI4ui(2, 0, 0, 0, 0)
      this.boxLines = { vao, buffer }
    }
    const { vao, buffer } = this.boxLines
    const positions = new Float32Array(
      boxDimensions(...this.partBox).flatMap((line) => [...line.from, ...line.to]),
    )
    gl.bindVertexArray(vao)
    gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
    gl.bufferData(GL.ARRAY_BUFFER, positions, GL.DYNAMIC_DRAW)
    const program = this.programs.edge
    const u = program.u
    gl.useProgram(program.program)
    gl.activeTexture(GL.TEXTURE0)
    gl.bindTexture(GL.TEXTURE_2D, this.entityTexture!)
    gl.uniform1i(u.uEntityState!, 0)
    gl.uniform1ui(u.uStateOffset!, 0)
    gl.uniform1i(u.uXray!, 0)
    gl.uniformMatrix4fv(u.uView!, false, view)
    gl.uniformMatrix4fv(u.uProj!, false, proj)
    gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
    gl.uniform2f(u.uViewport!, this.canvas.width, this.canvas.height)
    gl.uniform1f(u.uWidth!, 3 * devicePixelRatio)
    gl.enable(GL.BLEND)
    gl.blendFunc(GL.ONE, GL.ONE_MINUS_SRC_ALPHA)
    gl.depthMask(false)
    gl.depthFunc(GL.GREATER)
    gl.uniform4f(u.uFlatColor!, 24 / 255, 33 / 255, 43 / 255, 0.3)
    gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, 3)
    gl.depthFunc(GL.LEQUAL)
    gl.uniform4f(u.uFlatColor!, 24 / 255, 33 / 255, 43 / 255, 1)
    gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, 3)
    gl.uniform4f(u.uFlatColor!, 0, 0, 0, 0)
    gl.depthFunc(GL.LESS)
    gl.disable(GL.BLEND)
  }

  private draw() {
    const { gl, targets, mesh, volumeMesh, programs: p } = this
    if (!targets) return
    const { width: w, height: h } = this.canvas
    const [hw, hh] = [Math.max(1, w >> 1), Math.max(1, h >> 1)]
    gl.bindFramebuffer(GL.FRAMEBUFFER, null)
    gl.viewport(0, 0, w, h)
    gl.clearColor(0, 0, 0, 0)
    const [rotation, offset] = this.stepTurn()
    if (!mesh) {
      this.options.onHighlightMove?.(null)
      this.options.onOverlay?.(null)
      return gl.clear(GL.COLOR_BUFFER_BIT)
    }
    if (this.symbolsStale && Math.abs(this.camera.dist / this.symbolBuildDistance - 1) > 0.15)
      this.updateArrows()
    if (this.sliceStale) this.updateSlicePlane()
    if (this.capStale) this.updateCap()
    const deformation = this.displayDeformation()

    const [color, normal, depth, ao0, ao1] = targets.textures
    const [main, aoFbo0, aoFbo1, msaa] = targets.framebuffers
    const view = this.camera.view()
    const partView = this.options.plate ? view : modelView(view, rotation, offset)
    const [proj, invProj] = this.camera.projection()
    const radius = this.camera.radius * 0.15
    const lineWidth = (stacked.matches ? 2 : 4) * devicePixelRatio
    const surface = volumeMesh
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
      uLoadMask: this.loadMaskTexture ?? this.entityTexture!,
      uLoadSegments: this.loadSegmentsTexture ?? this.colorMap,
    })
    const drawCap = () => {
      if (!this.slice || !this.sliceGpu?.capCount || surface?.resultBuffers.length !== 2) return
      gl.uniformMatrix4fv(u.uView!, false, partView)
      gl.uniform1i(u.uResult!, 1)
      gl.uniform1f(u.uDeformation!, 0)
      gl.uniform1i(u.uPlate!, 0)
      gl.uniform1i(u.uCap!, 1)
      this.layerUniforms(u, false)
      this.clipUniforms(u, false)
      gl.bindVertexArray(this.sliceGpu.capVao)
      gl.drawArrays(GL.TRIANGLES, 0, this.sliceGpu.capCount)
      gl.uniform1i(u.uCap!, 0)
    }
    const drawPlate = () => {
      if (!this.plate) return
      gl.uniformMatrix4fv(u.uView!, false, view)
      gl.uniform1i(u.uPlate!, 1)
      gl.uniform1i(u.uCap!, 0)
      this.layerUniforms(u, false)
      this.clipUniforms(u, false)
      gl.uniform1i(u.uResult!, 0)
      gl.uniform1f(u.uDeformation!, 0)
      gl.uniform1f(u.uPlateSize!, this.plate.size)
      gl.bindVertexArray(this.plate.vao)
      gl.drawElements(GL.TRIANGLES, this.plate.indexCount, GL.UNSIGNED_INT, 0)
    }
    gl.uniformMatrix4fv(u.uView!, false, partView)
    gl.uniformMatrix4fv(u.uProj!, false, proj)
    gl.uniform3f(u.uUp!, view[8]!, view[9]!, view[10]!)
    this.layerUniforms(u, true)
    gl.uniform1f(u.uDeformation!, deformation)
    gl.uniform1i(u.uResult!, surface?.resultBuffers.length === 2 ? 1 : 0)
    gl.uniform1i(u.uPlate!, 0)
    gl.uniform1i(u.uXray!, 0)
    gl.uniform1i(u.uCap!, 0)
    this.clipUniforms(u, !!this.slice)
    gl.uniform1f(u.uMax!, this.fieldMax)
    gl.uniform1i(u.uBands!, this.bands)
    this.loadRegionUniforms(u, !surface && this.loadSegmentCount > 0)
    gl.bindVertexArray(surface?.vaos[0] ?? mesh.vaos[0]!)
    gl.bindFramebuffer(GL.FRAMEBUFFER, main!)
    gl.drawBuffers([GL.NONE, GL.COLOR_ATTACHMENT1])
    gl.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT)
    gl.drawElements(GL.TRIANGLES, indexCount, GL.UNSIGNED_INT, 0)
    drawCap()
    drawPlate()

    gl.bindFramebuffer(GL.FRAMEBUFFER, msaa!)
    gl.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT)
    gl.uniformMatrix4fv(u.uView!, false, partView)
    gl.uniform1i(u.uPlate!, 0)
    gl.uniform1i(u.uResult!, surface?.resultBuffers.length === 2 ? 1 : 0)
    gl.uniform1f(u.uDeformation!, deformation)
    gl.uniform1i(u.uCap!, 0)
    this.layerUniforms(u, true)
    this.clipUniforms(u, !!this.slice)
    gl.bindVertexArray(surface?.vaos[0] ?? mesh.vaos[0]!)
    gl.drawElements(GL.TRIANGLES, indexCount, GL.UNSIGNED_INT, 0)
    drawCap()
    drawPlate()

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
      gl.depthFunc(GL.LEQUAL)
      gl.lineWidth(1)
      u = use(p.line, {})
      gl.uniformMatrix4fv(u.uView!, false, partView)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      const result = surface?.resultBuffers.length === 2
      if (result) gl.uniform4f(u.uColor!, 0.02, 0.02, 0.03, 1)
      else gl.uniform4f(u.uColor!, 0.3, 0.34, 0.38, 1)
      gl.uniform1f(u.uDeformation!, result ? deformation : 0)
      this.clipUniforms(u, !!this.slice)
      gl.bindVertexArray(volumeMesh.vaos[1]!)
      gl.drawElements(GL.LINES, volumeMesh.lineCount, GL.UNSIGNED_INT, 0)
      gl.uniform1f(u.uDeformation!, 0)
      this.clipUniforms(u, false)
      gl.disable(GL.BLEND)
      gl.depthFunc(GL.LESS)
    }
    this.drawBoxLines(view, proj, invProj)
    if (!this.options.plate) {
      gl.enable(GL.BLEND)
      gl.depthMask(true)
      gl.blendFunc(GL.ONE, GL.ONE_MINUS_SRC_ALPHA)
      gl.depthFunc(GL.LEQUAL)
      u = use(p.edge, { uEntityState: this.entityTexture! })
      gl.uniform1i(u.uXray!, 0)
      gl.uniformMatrix4fv(u.uView!, false, partView)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
      gl.uniform2f(u.uViewport!, w, h)
      gl.uniform1f(u.uWidth!, lineWidth)
      gl.uniform1ui(u.uStateOffset!, this.stateOffset.edge)
      gl.bindVertexArray(mesh.vaos[1]!)
      if (this.showEdges) gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, mesh.edgeCount)
      if (this.picking || this.supports.some((support) => support.target.type === 'vertex')) {
        u = use(p.vertex, { uEntityState: this.entityTexture! })
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
        gl.uniform2f(u.uViewport!, w, h)
        gl.uniform1f(u.uWidth!, 12 * devicePixelRatio)
        gl.uniform1f(u.uHotWidth!, 16 * devicePixelRatio)
        gl.uniform1i(u.uSizeByState!, 1)
        gl.uniform1i(u.uXray!, 0)
        gl.uniform1ui(u.uStateOffset!, this.stateOffset.vertex)
        gl.bindVertexArray(mesh.vaos[2]!)
        gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, mesh.vertexCount)
      }
      for (const [marker, rgb, width] of [
        ...this.resultMarkers.map((item) => [item, [0.85, 0.1, 0.1], 24] as const),
        [this.hoverPoint, [0.08, 0.4, 0.8], 16] as const,
      ]) {
        if (!marker || this.buckling) continue
        const hidden = !!this.slice && dot(marker.position, this.clip) + this.clip[3]! > 0
        if (hidden) {
          gl.disable(GL.DEPTH_TEST)
          gl.depthMask(false)
          gl.disable(GL.SAMPLE_ALPHA_TO_COVERAGE)
          gl.enable(GL.BLEND)
        }
        u = use(p.vertex, { uEntityState: this.entityTexture! })
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
        gl.uniform2f(u.uViewport!, w, h)
        gl.uniform1f(u.uWidth!, width * devicePixelRatio)
        gl.uniform1i(u.uSizeByState!, 0)
        gl.uniform1i(u.uXray!, hidden ? 1 : 0)
        gl.uniform1i(u.uMarker!, 1)
        gl.uniform3fv(u.uMarkerColor!, rgb)
        gl.uniform1ui(u.uStateOffset!, this.stateOffset.vertex)
        gl.bindVertexArray(marker.vao)
        gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, 1)
        gl.uniform1i(u.uMarker!, 0)
        if (hidden) gl.enable(GL.DEPTH_TEST)
      }
      gl.disable(GL.SAMPLE_ALPHA_TO_COVERAGE)
      gl.depthMask(false)
      gl.enable(GL.BLEND)
      if (this.arrows?.count) {
        u = use(p.arrow, {})
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.uniform2f(u.uViewport!, w, h)
        gl.uniform1f(u.uWidth!, FORCE_ARROW_LINE_WIDTH * devicePixelRatio)
        gl.uniform1f(u.uHeadSize!, 2.5)
        gl.uniform4f(u.uColor!, 0.153, 0.278, 0.847, 1)
        gl.bindVertexArray(this.arrows.vao)
        gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, this.arrows.count)
      }
      if (this.glyphs?.count) {
        u = use(p.arrow, {})
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.uniform2f(u.uViewport!, w, h)
        gl.uniform1f(u.uWidth!, FORCE_ARROW_LINE_WIDTH * devicePixelRatio)
        gl.uniform1f(u.uHeadSize!, 0)
        gl.bindVertexArray(this.glyphs.vao)
        gl.bindBuffer(GL.ARRAY_BUFFER, this.glyphs.buffer)
        for (const location of [0, 1])
          gl.vertexAttribPointer(location, 3, GL.FLOAT, false, 24, location * 12)
        if (this.glyphs.fixedCount) {
          gl.uniform4f(u.uColor!, 0.118, 0.62, 0.416, 1)
          gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, this.glyphs.fixedCount)
        }
        if (this.glyphs.count > this.glyphs.fixedCount) {
          for (const location of [0, 1])
            gl.vertexAttribPointer(
              location,
              3,
              GL.FLOAT,
              false,
              24,
              this.glyphs.fixedCount * 24 + location * 12,
            )
          gl.uniform4f(u.uColor!, 0.89, 0.659, 0.106, 1)
          gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, this.glyphs.count - this.glyphs.fixedCount)
        }
      }
      const ghost = this.ghostView(partView)
      if (ghost) {
        u = use(p.mesh, {
          uEntityState: this.entityTexture!,
          uColorMap: this.colorMap,
          uLabel: this.plateLabel ?? this.colorMap,
          uLoadMask: this.loadMaskTexture ?? this.entityTexture!,
          uLoadSegments: this.loadSegmentsTexture ?? this.colorMap,
        })
        gl.uniformMatrix4fv(u.uView!, false, ghost)
        gl.uniform1i(u.uGhost!, 1)
        gl.uniform1i(u.uPlate!, 0)
        gl.uniform1i(u.uCap!, 0)
        gl.uniform1i(u.uResult!, 0)
        gl.uniform1f(u.uDeformation!, 0)
        this.layerUniforms(u, false)
        this.clipUniforms(u, false)
        gl.bindVertexArray(mesh.vaos[0]!)
        gl.drawElements(GL.TRIANGLES, mesh.indexCount, GL.UNSIGNED_INT, 0)
        gl.uniform1i(u.uGhost!, 0)
        gl.uniformMatrix4fv(u.uView!, false, partView)
      }
      if (this.highlight.length || (this.picking && (this.hover || this.selected.ids.length))) {
        gl.disable(GL.DEPTH_TEST)
        gl.depthMask(false)
        gl.disable(GL.SAMPLE_ALPHA_TO_COVERAGE)
        u = use(p.mesh, {
          uEntityState: this.entityTexture!,
          uColorMap: this.colorMap,
          uLabel: this.plateLabel ?? this.colorMap,
          uLoadMask: this.loadMaskTexture ?? this.entityTexture!,
          uLoadSegments: this.loadSegmentsTexture ?? this.colorMap,
        })
        gl.uniform1i(u.uXray!, 1)
        gl.uniform1i(u.uPlate!, 0)
        gl.uniform1i(u.uCap!, 0)
        this.layerUniforms(u, false)
        this.clipUniforms(u, !!this.slice)
        gl.uniform1i(u.uResult!, surface?.resultBuffers.length === 2 ? 1 : 0)
        gl.uniform1f(u.uDeformation!, deformation)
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
        gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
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
    if (this.slice && this.sliceGpu) {
      gl.enable(GL.DEPTH_TEST)
      gl.enable(GL.BLEND)
      gl.blendFunc(GL.SRC_ALPHA, GL.ONE_MINUS_SRC_ALPHA)
      gl.depthFunc(GL.LESS)
      gl.lineWidth(2 * devicePixelRatio)
      u = use(p.line, {})
      gl.uniformMatrix4fv(u.uView!, false, view)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.bindVertexArray(this.sliceGpu.planeVao)
      gl.uniform4f(u.uColor!, 0.2, 0.65, 0.95, 0.15)
      gl.enable(GL.POLYGON_OFFSET_FILL)
      gl.polygonOffset(1, 1)
      gl.drawArrays(GL.TRIANGLES, 0, 6)
      gl.disable(GL.POLYGON_OFFSET_FILL)
      gl.depthFunc(GL.LEQUAL)
      gl.uniform4f(u.uColor!, 0.2, 0.65, 0.95, 0.9)
      gl.drawArrays(GL.LINES, 6, 8)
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
    const center =
      this.partMesh && this.highlightText ? highlightCenter(this.partMesh, this.highlight) : null
    this.options.onHighlightMove?.(
      center
        ? {
            ...this.camera.project(
              partToUsage(center, this.rotation),
              this.canvas.clientWidth,
              this.canvas.clientHeight,
            ),
            text: this.highlightText,
          }
        : null,
    )
    if (this.anchors.length)
      this.options.onAnchorMove?.(
        this.anchors.map((anchor) =>
          this.camera.project(
            partToUsage(anchor as Vector3, this.rotation),
            this.canvas.clientWidth,
            this.canvas.clientHeight,
          ),
        ),
      )
    this.emitLabels()
    if (!this.options.plate) {
      let box = null
      if (this.partBox) {
        const [lo, hi] = this.partBox
        const project = (point: number[]) =>
          this.camera.project(point, this.canvas.clientWidth, this.canvas.clientHeight)
        const projectedBoxCenter = project(lo.map((value, axis) => (value + hi[axis]!) / 2))
        box = boxDimensions(lo, hi).map((line) => {
          const from = project(line.from)
          const to = project(line.to)
          const middle = project(line.middle)
          const x = middle.x - projectedBoxCenter.x
          const y = middle.y - projectedBoxCenter.y
          const away = Math.hypot(x, y)
          if (away) {
            middle.x += (12 * x) / away
            middle.y += (12 * y) / away
          }
          return { from, to, middle }
        })
      }
      this.options.onOverlay?.({ box, gizmo: gizmoAxes(view) })
    }
    if ((this.buckling || this.motion) && !this.reducedMotion.matches) this.request()
  }

  /** Label anchors with a throttled ray test for the anchors behind the part (spec section 3). */
  private emitLabels() {
    const mesh = this.partMesh
    if (!this.options.onLabels || !mesh) return
    this.labelAnchors ??= [
      ...[...this.supports, ...this.loads].flatMap(({ id, target }) => {
        const point = highlightCenter(
          mesh,
          target.ids.map((entity) => ({ type: target.type, id: entity })),
        )
        return point
          ? [{ id, point, ends: entityPoints(mesh, target).map((end) => ({ point: end })) }]
          : []
      }),
      ...(this.buckling ? [] : this.resultMarkers).flatMap(({ position }, index) => {
        const at = this.markerLabelPoints[index]
        return at
          ? [
              {
                id: MARKER_LABEL - index,
                point: position,
                ends: [{ point: position, at: nearestSurfacePoint(mesh, at) }],
              },
            ]
          : []
      }),
    ]
    if (!this.labelAnchors.length) return this.options.onLabels([], null)
    const now = performance.now()
    if (now - this.hiddenAt >= 100) {
      this.hiddenAt = now
      const eye = this.toPart(this.eye().origin)
      this.hidden = new Map(
        this.labelAnchors.map(({ id, ends }) => [
          id,
          ends.map(({ point, at = point }) => {
            const direction = at.map((value, axis) => value - eye[axis]!)
            const hit = rayHit(mesh.positions, mesh.indices, eye, direction)
            const t = hit ? Math.hypot(...hit.map((value, axis) => value - eye[axis]!)) : Infinity
            return t < 0.999 * Math.hypot(...direction)
          }),
        ]),
      )
    } else
      this.hiddenTimer ||= window.setTimeout(() => {
        this.hiddenTimer = 0
        this.request()
      }, 100)
    const { clientWidth: w, clientHeight: h } = this.canvas
    const box = this.partBox
    this.options.onLabels(
      this.labelAnchors.map(({ id, point, ends }) => {
        const hidden = this.hidden.get(id) ?? []
        return {
          id,
          ...this.camera.project(partToUsage(point as Vector3, this.rotation), w, h),
          hidden: ends.every((_, index) => hidden[index]),
          ends: ends.map((end, index) => ({
            ...this.camera.project(partToUsage(end.point as Vector3, this.rotation), w, h),
            hidden: hidden[index] ?? false,
          })),
        }
      }),
      box
        ? this.camera.project(
            partToUsage(
              (this.surfaceCenter ??= nearestSurfacePoint(
                mesh,
                usageToPart(
                  box[0].map((value, axis) => (value + box[1][axis]!) / 2) as Vector3,
                  this.rotation,
                ),
              )) as Vector3,
              this.rotation,
            ),
            w,
            h,
          )
        : null,
    )
  }

  /** Builds the symbols after the zoom stops, and drops a zoom-caused build that is not complete. */
  private zoomed() {
    this.symbolsStale = false
    clearTimeout(this.symbolTimer)
    if (this.zoomBuild) {
      this.zoomBuild = false
      this.symbolGeneration++
      this.symbolQueued = false
      this.symbolBuildDistance = 0
    }
    this.symbolTimer = window.setTimeout(() => {
      if (Math.abs(this.camera.dist / this.symbolBuildDistance - 1) > 0.15) this.updateArrows(true)
    }, SYMBOL_ZOOM_DELAY)
  }

  /** Builds the symbols in a worker. The current symbols stay until the newest build is complete. */
  private updateArrows(zoom = false) {
    this.symbolBuildDistance = this.camera.dist
    this.symbolsStale = false
    this.zoomBuild = zoom
    this.symbolGeneration++
    this.symbolQueued = false
    if (!this.partMesh) {
      this.freeArrows()
      this.freeGlyphs()
    } else if (this.symbolBusy) this.symbolQueued = true
    else this.postSymbols()
  }

  private postSymbols() {
    const mesh = this.partMesh!
    if (!this.symbolWorker) {
      this.symbolWorker = new Worker(new URL('./symbols.worker.ts', import.meta.url), {
        type: 'module',
      })
      const settle = ({ data }: Partial<MessageEvent<SymbolResult>>) => {
        this.symbolBusy = false
        if (this.symbolQueued) this.postSymbols()
        else if (data?.generation === this.symbolGeneration) this.uploadSymbols(data)
      }
      this.symbolWorker.addEventListener('message', settle)
      this.symbolWorker.addEventListener('error', settle)
    }
    // Store data can be a reactive proxy, which a worker message cannot clone.
    const { loads, supports, rotation } = JSON.parse(
      JSON.stringify({ loads: this.loads, supports: this.supports, rotation: this.rotation }),
    ) as Pick<SymbolRequest, 'loads' | 'supports' | 'rotation'>
    const request: SymbolRequest = {
      generation: this.symbolGeneration,
      mesh: mesh === this.symbolMesh ? undefined : mesh,
      loads,
      supports,
      rotation,
      unit: this.unit,
      arrowRadius: this.camera.radius,
      glyphRadius: this.camera.dist / FIT_DISTANCE_PER_RADIUS,
    }
    this.symbolWorker.postMessage(request, [])
    this.symbolMesh = mesh
    this.symbolBusy = true
    this.symbolQueued = false
  }

  private uploadSymbols({ arrows: data, fixed, other }: SymbolResult) {
    this.freeArrows()
    this.freeGlyphs()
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
      for (const location of [0, 1]) {
        gl.enableVertexAttribArray(location)
        gl.vertexAttribPointer(location, 3, GL.FLOAT, false, 24, location * 12)
        gl.vertexAttribDivisor(location, 1)
      }
      gl.vertexAttribI4ui(2, 0, 0, 0, 0)
      this.glyphs = {
        vao,
        buffer,
        count: glyphs.length / 6,
        fixedCount: fixed.length / 6,
      }
    }
    this.request()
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

  private freeMarker(marker?: Marker) {
    if (!marker) return
    this.gl.deleteVertexArray(marker.vao)
    this.gl.deleteBuffer(marker.buffer)
  }

  private freeMesh() {
    this.freeArrows()
    this.freeGlyphs()
    this.partMesh = undefined
    this.sourceMesh = undefined
    this.vertexBuffer = undefined
    this.mesh?.vaos.forEach((v) => this.gl.deleteVertexArray(v))
    this.mesh?.buffers.forEach((b) => this.gl.deleteBuffer(b))
    this.gl.deleteTexture(this.entityTexture ?? null)
    this.entityTexture = undefined
    this.gl.deleteTexture(this.loadMaskTexture ?? null)
    this.loadMaskTexture = undefined
    this.gl.deleteTexture(this.loadSegmentsTexture ?? null)
    this.loadSegmentsTexture = undefined
    this.loadSegmentCount = 0
    this.appliedZones = undefined
    this.mesh = undefined
  }

  private freeVolumeMesh() {
    this.resultFields = null
    this.resultMarkers.forEach((marker) => this.freeMarker(marker))
    this.resultMarkers = []
    this.labelAnchors = undefined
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
    const [proj, invProj] = this.camera.projection()
    let u = p.pickFace.u
    gl.useProgram(p.pickFace.program)
    gl.uniformMatrix4fv(u.uView!, false, partView)
    gl.uniformMatrix4fv(u.uProj!, false, proj)
    gl.uniform1f(u.uDeformation!, this.displayDeformation())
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
    if (!this.options.plate && !this.facesOnly) {
      u = p.pickEdge.u
      gl.useProgram(p.pickEdge.program)
      gl.uniformMatrix4fv(u.uView!, false, partView)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
      gl.uniform2f(u.uViewport!, w, h)
      gl.uniform1f(u.uWidth!, (stacked.matches ? 2 : 4) * devicePixelRatio)
      gl.uniform1i(u.uCapsule!, 1)
      gl.uniform1ui(u.uType!, 1)
      gl.bindVertexArray(mesh.vaos[1]!)
      gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, mesh.edgeCount)

      u = p.pickVertex.u
      gl.useProgram(p.pickVertex.program)
      gl.activeTexture(GL.TEXTURE0)
      gl.bindTexture(GL.TEXTURE_2D, this.entityTexture!)
      gl.uniform1i(u.uEntityState!, 0)
      gl.uniformMatrix4fv(u.uView!, false, partView)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
      gl.uniform2f(u.uViewport!, w, h)
      gl.uniform1f(u.uWidth!, 12 * devicePixelRatio)
      gl.uniform1f(u.uHotWidth!, 16 * devicePixelRatio)
      gl.uniform1i(u.uSizeByState!, 1)
      gl.uniform1i(u.uCapsule!, 0)
      gl.uniform1ui(u.uType!, 2)
      gl.depthFunc(GL.LEQUAL)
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

  private setHover(target: EntityTarget | null, point: number[] | null = null) {
    if (!target) {
      cancelAnimationFrame(this.hoverFrame)
      this.hoverFrame = 0
    }
    this.hoverPoint = this.updateMarker(this.hoverPoint, point)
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
    this.reducedMotion.addEventListener(
      'change',
      () => {
        this.bucklingStarted = performance.now()
        this.request()
      },
      { signal },
    )
    on('contextmenu', (e) => e.preventDefault())
    on('dblclick', (e) => {
      if (this.pointerType === 'mouse') this.centerAt(e.clientX, e.clientY)
    })
    on(
      'wheel',
      (e) => {
        e.preventDefault()
        this.setHover(null)
        if (this.turn) this.turn.view = undefined
        this.camera.zoom(
          Math.exp(e.deltaY * (e.deltaMode ? 0.05 : 0.0015)),
          ...this.ndc(e.clientX, e.clientY),
        )
        this.zoomed()
        this.request()
      },
      { passive: false },
    )
    on('pointerdown', (e) => {
      c.setPointerCapture(e.pointerId)
      if (this.turn) this.turn.view = undefined
      this.pointerType = e.pointerType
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
        const tap = e.button === 0 && !down.dragged && !down.multiple && this.pointers.size === 1
        if (tap && this.picking) {
          const r = c.getBoundingClientRect()
          this.onSelect(this.pick(e.clientX, e.clientY), e.shiftKey, {
            point: this.surfacePoint(e.clientX, e.clientY),
            screen: [e.clientX - r.left, e.clientY - r.top],
          })
        }
        if (tap && e.pointerType !== 'mouse') {
          const last = this.lastTap
          const double =
            last &&
            e.timeStamp - last.time < 500 &&
            Math.hypot(e.clientX - last.x, e.clientY - last.y) < 30
          this.lastTap = double ? undefined : { time: e.timeStamp, x: e.clientX, y: e.clientY }
          if (double) this.centerAt(e.clientX, e.clientY)
        }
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
        if (!this.pointers.size && this.picking) {
          this.hoverAt = [e.clientX, e.clientY]
          this.hoverFrame ||= requestAnimationFrame(() => {
            this.hoverFrame = 0
            const target = this.pick(...this.hoverAt)
            const point = target && !this.options.plate ? this.surfacePoint(...this.hoverAt) : null
            this.setHover(target, point)
          })
        }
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
        this.zoomed()
      }
      this.request()
    })
  }
}
