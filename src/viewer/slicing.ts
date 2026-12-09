import { bounds } from '@/mesh'
import { usageBounds, usageToPart, type Rotation, type Vector3 } from '@/orientation'
import { UNITS } from '@/stores/project'
import { stressValues, type Result } from './result'
import { dot } from './scene'
import { sliceCap } from './slice'
import { ViewerGlyphs } from './glyphs'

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
}

export interface ActiveSlice {
  settings: SliceSettings
  result: Result
  rotation: Rotation
}

export interface GpuSlice {
  planeVao: WebGLVertexArrayObject
  capVao: WebGLVertexArrayObject
  buffers: WebGLBuffer[]
  capCount: number
}

export abstract class ViewerSlicing extends ViewerGlyphs {
  protected slice?: ActiveSlice
  protected sliceGpu?: GpuSlice
  protected sliceStale = false
  private sliceBox?: [Vector3, Vector3]
  protected clip = new Float32Array(4)
  protected layerStep = 0
  private layerDirection: Vector3 = [0, 0, 1]
  private layerPitch = 0.4
  private layerOrigin = 0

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

  protected updateClip() {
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
    const order = [0, 1, 2, 0, 2, 3, 0, 1, 1, 2, 2, 3, 3, 0]
    const positions = new Float32Array(order.flatMap((index) => corners[index]!))
    const gl = this.gl
    const gpu = this.ensureSliceGpu()
    gl.bindBuffer(GL.ARRAY_BUFFER, gpu.buffers[0]!)
    gl.bufferData(GL.ARRAY_BUFFER, positions, GL.DYNAMIC_DRAW)
  }

  protected updateCap() {
    this.capStale = false
    if (!this.slice) return
    if (this.modeShape) {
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

  protected clipUniforms(u: Record<string, WebGLUniformLocation>, on: boolean) {
    this.gl.uniform4fv(u.uClip!, this.clip)
    this.gl.uniform1i(u.uClipOn!, on ? 1 : 0)
  }
}
