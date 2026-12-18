import { boundaryFace, bounds, type GeneratedMesh } from '@/model/mesh'
import { usageBounds, usageToPart, type Rotation, type Vector3 } from '@/model/orientation'
import { UNITS } from '@/stores/project'
import { stressValues, type Result } from '@/viewer/render/result'
import { dot } from '@/viewer/scene'
import {
  ELEMENT_COLORS,
  elementValues,
  keptFaces,
  meshSliceData,
  sectionOutline,
  sliceCap,
} from './slice'
import { ViewerGlyphs } from '@/viewer/overlay/glyphs'

const GL = WebGL2RenderingContext
const axisIndex = (axis: SliceSettings['axis']) => (axis === 'x' ? 0 : axis === 'y' ? 1 : 2)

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

export interface SliceSettings {
  on: boolean
  axis: 'x' | 'y' | 'z'
  offset: number
  flip: boolean
  colorBy?: 'type' | 'print' | 'aspect'
  whole?: boolean
}

export interface ActiveSlice {
  settings: SliceSettings
  result: Result | null
  /** The volume mesh of the Solve step. Its elements get the colors of `settings.colorBy`. */
  mesh: GeneratedMesh | null
  rotation: Rotation
}

export interface GpuSlice {
  planeVao: WebGLVertexArrayObject
  capVao: WebGLVertexArrayObject
  buffers: WebGLBuffer[]
  capCount: number
  surfaceVao: WebGLVertexArrayObject
  surfaceCount: number
  lineVao: WebGLVertexArrayObject
  lineCount: number
  mesh?: GeneratedMesh
  colorBy?: SliceSettings['colorBy']
  elementValues: Float32Array
  zero: Float32Array
}

/** The two fill triangles and the four outline lines of the quad through four corners, as positions. */
function planeVertices(corners: ArrayLike<number>) {
  return new Float32Array(
    [0, 1, 2, 0, 2, 3, 0, 1, 1, 2, 2, 3, 3, 0].flatMap((corner) =>
      [0, 1, 2].map((axis) => corners[3 * corner + axis]!),
    ),
  )
}

const ELEMENT_RGB = ELEMENT_COLORS.flatMap((color) =>
  [1, 3, 5].map((offset) => parseInt(color.slice(offset, offset + 2), 16) / 255),
)

export abstract class ViewerSlicing extends ViewerGlyphs {
  protected slice?: ActiveSlice
  protected sliceGpu?: GpuSlice
  protected sliceStale = false
  protected guidePlane?: { vao: WebGLVertexArrayObject; buffer: WebGLBuffer; shown: boolean }
  private sliceBox?: [Vector3, Vector3]
  protected clip = new Float32Array(4)
  protected layerStep = 0
  private layerDirection: Vector3 = [0, 0, 1]
  private layerPitch = 0.4
  private layerOrigin = 0

  /** With `mesh`, the slice cuts the elements of the volume mesh and ignores `result`. */
  setSlice(
    settings: SliceSettings | null,
    result: Result | null,
    rotation: Rotation,
    mesh: GeneratedMesh | null = null,
  ) {
    this.slice =
      settings?.on && (result || mesh)
        ? {
            settings: { ...settings },
            result: mesh ? null : result,
            mesh,
            rotation: [...rotation] as Rotation,
          }
        : undefined
    this.sliceStale = true
    this.capStale = true
    this.clip.fill(0)
    this.updateClip()
    this.request()
  }

  /** Shows the quad through the four corners, in part coordinates, without a cut. */
  setGuidePlane(corners: ArrayLike<number> | null) {
    const gl = this.gl
    if (corners && !this.guidePlane) {
      const vao = gl.createVertexArray()
      const buffer = gl.createBuffer()
      gl.bindVertexArray(vao)
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
      gl.enableVertexAttribArray(0)
      gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, 0)
      gl.bindVertexArray(null)
      this.guidePlane = { vao, buffer, shown: false }
    }
    if (!this.guidePlane) return
    if (corners) this.upload(this.guidePlane.buffer, planeVertices(corners))
    this.guidePlane.shown = !!corners
    this.request()
  }

  protected updateClip() {
    if (!this.slice) {
      this.sliceBox = undefined
      return
    }
    const { settings, result, mesh, rotation } = this.slice
    const axis = axisIndex(settings.axis)
    const box = usageBounds(mesh ? mesh.positions : result!.nodePositions, rotation)
    const normal: Vector3 = [0, 0, 0]
    const origin = box[0].map((value, index) => (value + box[1][index]!) / 2) as Vector3
    normal[axis] = settings.flip ? -1 : 1
    origin[axis] = settings.offset
    const partNormal = usageToPart(normal, rotation)
    const partOrigin = usageToPart(origin, rotation)
    this.clip.set([...partNormal, -dot(partNormal, partOrigin)])
    this.sliceBox = box
  }

  /** `pitch`: the layer height that the view shows, in part units. */
  setLayers(step: number, direction: Vector3, pitch: number) {
    this.layerStep = step
    this.layerDirection = [...direction]
    this.layerPitch = Number.isFinite(pitch) ? Math.max(1e-6, pitch) : 0.4
    this.updateLayerOrigin()
    this.request()
  }

  protected updateLayerOrigin() {
    if (!this.partMesh) return
    const direction: Vector3 = this.options.plate ? [0, 0, 1] : this.layerDirection
    this.layerOrigin = layerOrigin(bounds(this.partMesh.positions), direction)
  }

  protected layerUniforms(u: Record<string, WebGLUniformLocation>, on: boolean) {
    const direction: Vector3 = this.options.plate ? [0, 0, 1] : this.layerDirection
    this.gl.uniform1i(u.uLayers!, on && (this.options.plate || this.layerStep > 0) ? 1 : 0)
    this.gl.uniform3f(u.uLayerDirection!, ...direction)
    this.gl.uniform1f(u.uLayerPitch!, this.layerPitch)
    this.gl.uniform1f(u.uLayerOrigin!, this.layerOrigin)
  }

  private ensureSliceGpu() {
    if (this.sliceGpu) return this.sliceGpu
    const gl = this.gl
    const buffers = Array.from({ length: 9 }, () => gl.createBuffer())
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
    const surfaceVao = gl.createVertexArray()
    gl.bindVertexArray(surfaceVao)
    for (const [location, buffer] of [
      [0, buffers[4]],
      [1, buffers[5]],
      [2, buffers[6]],
      [4, buffers[7]],
    ] as const) {
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer!)
      gl.enableVertexAttribArray(location)
      if (location === 2) gl.vertexAttribIPointer(location, 1, GL.UNSIGNED_INT, 0, 0)
      else gl.vertexAttribPointer(location, location === 4 ? 1 : 3, GL.FLOAT, false, 0, 0)
    }
    const lineVao = gl.createVertexArray()
    gl.bindVertexArray(lineVao)
    gl.bindBuffer(GL.ARRAY_BUFFER, buffers[8]!)
    gl.enableVertexAttribArray(0)
    gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, 0)
    gl.vertexAttribI4ui(2, 0, 0, 0, 0)
    gl.vertexAttrib3f(3, 0, 0, 0)
    gl.bindVertexArray(null)
    this.sliceGpu = {
      planeVao,
      capVao,
      buffers,
      capCount: 0,
      surfaceVao,
      surfaceCount: 0,
      lineVao,
      lineCount: 0,
      elementValues: new Float32Array(),
      zero: new Float32Array(),
    }
    return this.sliceGpu
  }

  protected updateSlicePlane() {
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
    this.upload(this.ensureSliceGpu().buffers[0]!, planeVertices(corners.flat()))
  }

  protected updateCap() {
    this.capStale = false
    if (!this.slice) return
    if (this.modeShape) {
      const gpu = this.ensureSliceGpu()
      gpu.capCount = 0
      return
    }
    if (this.slice.mesh) return this.updateMeshCap()
    const { settings, rotation } = this.slice
    const result = this.slice.result!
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
      result.mesh.rawCells,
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

  private upload(buffer: WebGLBuffer, data: Float32Array | Uint32Array) {
    this.gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
    this.gl.bufferData(GL.ARRAY_BUFFER, data, GL.DYNAMIC_DRAW)
  }

  /** The outer surface with the value of the element of each boundary triangle, once for each mesh and color. */
  private updateMeshSurface(gpu: GpuSlice, mesh: GeneratedMesh, colorBy: SliceSettings['colorBy']) {
    const triangles = mesh.indices.length / 3
    const { faces, aspectRatios } = meshSliceData(mesh)
    if (gpu.mesh !== mesh) {
      const positions = new Float32Array(triangles * 9)
      const normals = new Float32Array(triangles * 9)
      const faceIds = new Uint32Array(triangles * 3)
      for (let i = 0; i < mesh.indices.length; i++) {
        const vertex = mesh.indices[i]! * 3
        positions.set(mesh.positions.subarray(vertex, vertex + 3), i * 3)
        normals.set(mesh.normals.subarray(vertex, vertex + 3), i * 3)
        faceIds[i] = mesh.boundaryFaceIds[Math.floor(i / 3)]!
      }
      this.upload(gpu.buffers[4]!, positions)
      this.upload(gpu.buffers[5]!, normals)
      this.upload(gpu.buffers[6]!, faceIds)
      gpu.zero = new Float32Array(mesh.nodes.length)
      gpu.surfaceCount = triangles * 3
      gpu.mesh = mesh
      gpu.colorBy = undefined
    }
    if (gpu.colorBy === colorBy) return
    gpu.elementValues = elementValues(mesh, colorBy ?? 'type', aspectRatios)
    const scalars = new Float32Array(triangles * 3)
    for (let triangle = 0; triangle < triangles; triangle++)
      scalars.fill(
        gpu.elementValues[faces.boundary[boundaryFace(mesh, triangle)]!] ?? -1,
        triangle * 3,
        triangle * 3 + 3,
      )
    this.upload(gpu.buffers[7]!, scalars)
    gpu.colorBy = colorBy
  }

  /** The cap or the kept faces of the mesh slice, and their outlines. */
  private updateMeshCap() {
    const { settings, mesh, rotation } = this.slice!
    const gpu = this.ensureSliceGpu()
    this.updateMeshSurface(gpu, mesh!, settings.colorBy)
    const { faces } = meshSliceData(mesh!)
    const box = this.sliceBox!
    const axis = axisIndex(settings.axis)
    const origin = box[0].map((value, index) => (value + box[1][index]!) / 2) as Vector3
    origin[axis] = settings.offset
    const partOrigin = usageToPart(origin, rotation)
    const normal: Vector3 = [0, 0, 0]
    normal[axis] = settings.flip ? -1 : 1
    const partNormal = usageToPart(normal, rotation)
    let positions: Float32Array
    let normals: Float32Array
    let values: Float32Array
    let lines: Float32Array
    if (settings.whole) {
      const kept = keptFaces(mesh!.nodes, mesh!, faces, gpu.elementValues, partOrigin, partNormal)
      ;({ positions, normals, values } = kept)
      lines = kept.edges
    } else {
      const cap = sliceCap(
        mesh!.nodes,
        mesh!.tets,
        [],
        gpu.zero,
        partOrigin,
        partNormal,
        0,
        mesh!.prisms,
        [],
        [],
        mesh!.pyramids,
        gpu.elementValues,
      )
      ;({ positions, values } = cap)
      normals = new Float32Array(positions.length)
      for (let i = 0; i < normals.length; i += 3) normals.set(partNormal, i)
      lines = sectionOutline(mesh!.nodes, mesh!, faces, partOrigin, partNormal)
    }
    this.upload(gpu.buffers[1]!, positions)
    this.upload(gpu.buffers[2]!, normals)
    this.upload(gpu.buffers[3]!, values)
    this.upload(gpu.buffers[8]!, lines)
    gpu.capCount = values.length
    gpu.lineCount = lines.length / 3
  }

  /** Draws the colored elements of the mesh slice. False when there is no mesh slice. */
  protected drawMeshSlice(u: Record<string, WebGLUniformLocation>) {
    const gpu = this.sliceGpu
    if (!this.slice?.mesh || !gpu) return false
    const gl = this.gl
    gl.uniform1i(u.uResult!, 1)
    gl.uniform1i(u.uElements!, this.slice.settings.colorBy === 'aspect' ? 2 : 1)
    gl.uniform3fv(u['uElementColors[0]']!, ELEMENT_RGB)
    gl.uniform1f(u.uMax!, 1)
    gl.uniform1f(u.uDeformation!, 0)
    if (!this.slice.settings.whole) {
      this.clipUniforms(u, true)
      gl.bindVertexArray(gpu.surfaceVao)
      gl.drawArrays(GL.TRIANGLES, 0, gpu.surfaceCount)
    }
    gl.uniform1i(u.uCap!, 1)
    this.layerUniforms(u, false)
    this.clipUniforms(u, false)
    gl.enable(GL.POLYGON_OFFSET_FILL)
    gl.polygonOffset(1, 1)
    gl.bindVertexArray(gpu.capVao)
    gl.drawArrays(GL.TRIANGLES, 0, gpu.capCount)
    gl.disable(GL.POLYGON_OFFSET_FILL)
    gl.uniform1i(u.uCap!, 0)
    gl.uniform1i(u.uElements!, 0)
    return true
  }

  /** Draws the element outlines of the mesh slice with the line program. */
  protected drawMeshSliceLines() {
    const gpu = this.sliceGpu
    if (!this.slice?.mesh || !gpu?.lineCount) return
    this.gl.bindVertexArray(gpu.lineVao)
    this.gl.drawArrays(GL.LINES, 0, gpu.lineCount)
  }

  protected clipUniforms(u: Record<string, WebGLUniformLocation>, on: boolean) {
    this.gl.uniform4fv(u.uClip!, this.clip)
    this.gl.uniform1i(u.uClipOn!, on ? 1 : 0)
  }
}
