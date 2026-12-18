import type { BucklingData, ModalData } from '@/engine/core'
import type { Vector3, Rotation } from '@/model/orientation'
import { resultColorMap, warpDisplacement, type ResultField, type ResultFields } from './result'
import { modelView, ViewerScene } from '@/viewer/scene'

const GL = WebGL2RenderingContext
const fieldValues = (fields: ResultFields, field: ResultField) =>
  (field === 'stress' ? fields.stressUsage : undefined) ?? fields[field] ?? fields.stress

export type ModeData = BucklingData | ModalData

/** The selected mode, scaled to a largest displacement of 10 % of `diagonal`. */
export function normalizedMode(result: ModeData, mode: number, diagonal: number) {
  const values = 'factors' in result ? result.factors : result.frequencies
  const count = values.length
  if (!count || mode < 0 || mode >= count || result.modes.length % count !== 0) return null
  const factor = values[mode]!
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

type ActiveMode = NonNullable<ReturnType<typeof normalizedMode>> & {
  result: ModeData
  mode: number
  animate: boolean
}

export type Marker = { vao: WebGLVertexArrayObject; buffer: WebGLBuffer; position: Vector3 }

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

export abstract class ViewerDeformation extends ViewerScene {
  protected resultFields: ResultFields | null = null
  protected field: ResultField = 'stress'
  protected fieldMax = 1
  private resultMax = 1
  private deformation = 0
  protected load = 1
  protected modeShape: ActiveMode | null = null
  protected modeStarted = 0
  protected reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)')
  protected motion?: { mode: number[]; center: number[]; start: number }
  protected motionTimer = 0
  protected bands = 0
  protected colorMap!: WebGLTexture
  protected resultMarkers: Marker[] = []
  protected markerLabelPoints: number[][] = []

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
      this.modeShape?.displacement ?? warpDisplacement(this.resultFields, this.field)
    const gl = this.gl
    for (const [buffer, data] of [
      [surface.resultBuffers[0]!, displacement],
      [
        surface.resultBuffers[1]!,
        this.modeShape?.scalar ?? fieldValues(this.resultFields, this.field),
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
    this.fieldMax = this.modeShape?.max ?? max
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

  /** Shows a mode shape. With `animate`, it oscillates unless the user prefers reduced motion. */
  setModeShape(result: ModeData | null, mode = 0, animate = false) {
    if (
      result === this.modeShape?.result &&
      mode === this.modeShape.mode &&
      animate === this.modeShape.animate
    )
      return
    const box = this.partBox
    const diagonal = box ? Math.hypot(...box[0].map((value, axis) => box[1][axis]! - value)) : 0
    const normalized = result ? normalizedMode(result, mode, diagonal) : null
    this.modeShape = result && normalized ? { result, mode, animate, ...normalized } : null
    this.labelAnchors = undefined
    this.modeStarted = performance.now()
    this.fieldMax = this.modeShape?.max ?? this.resultMax
    this.capStale = true
    this.uploadResult()
    this.request()
  }

  protected displayDeformation() {
    if (!this.modeShape) return this.deformation * this.load
    if (!this.modeShape.animate || this.reducedMotion.matches) return 1
    const time = ((performance.now() - this.modeStarted) / 1600) * Math.PI * 2
    return Math.sin(time)
  }

  setDeformation(k: number) {
    if (this.deformation === k) return
    this.deformation = k
    this.capStale = true
    this.request()
  }

  /** Shows the result at the fraction `k` of the load: the deformation and the field values scale with `k`. */
  setLoad(k: number) {
    if (this.load === k) return
    this.load = k
    this.capStale = true
    this.request()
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

  protected updateMarker(marker: Marker | undefined, position: number[] | null) {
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

  protected ghostView(partView: Float32Array) {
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

  protected freeMarker(marker?: Marker) {
    if (!marker) return
    this.gl.deleteVertexArray(marker.vao)
    this.gl.deleteBuffer(marker.buffer)
  }
}
