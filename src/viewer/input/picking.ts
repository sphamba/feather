import type { PartMesh } from '@/model/mesh'
import type { Marker } from '@/viewer/render/deformation'
import { localizedLoadRegion, rayHit } from '@/viewer/overlay/load-region'
import {
  modelView,
  stacked,
  type EntityHighlight,
  type EntitySelection,
  type EntityTarget,
  type EntityType,
} from '@/viewer/scene'
import { ViewerSlicing } from '@/viewer/slice/slicing'

const GL = WebGL2RenderingContext
/**
 * Leader lines per panel or label, one per target entity. Each line end of a label has its own ray
 * test on the whole part mesh, so this bounds the cost of a label with many entities.
 */
export const MAX_LEADERS = 8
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
export function entityPoints(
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

export abstract class ViewerPicking extends ViewerSlicing {
  protected hoverPoint?: Marker
  protected hoverFrame = 0
  protected hoverAt: [number, number] = [0, 0]
  protected picking = false
  private facesOnly = false
  protected hover: EntityTarget | null = null
  protected highlight: EntityHighlight[] = []
  protected highlightText = ''
  protected selected: EntitySelection = { type: 'face', ids: [] }
  protected entityState = new Uint8Array()
  protected stateCount: Record<EntityType, number> = { face: 0, edge: 0, vertex: 0 }
  protected stateOffset: Record<EntityType, number> = { face: 0, edge: 0, vertex: 0 }
  protected entityTextureSize: [number, number] = [1, 1]
  protected entityTexture?: WebGLTexture
  protected loadMaskTexture?: WebGLTexture
  private loadMaskSize: [number, number] = [1, 1]
  protected loadSegmentsTexture?: WebGLTexture
  private loadSegmentsSize: [number, number] = [1, 1]
  protected loadSegmentCount = 0
  private zoneRadius = 0
  private zoneClip = false
  protected appliedZones?: { mesh: PartMesh; mask: Uint8Array; segments: number[] }

  protected surfacePoint(x: number, y: number) {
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
  protected updateLoadRegion() {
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
            { fixed: 2, force: 8, displacement: 16 }[item.kind as string] ?? 4,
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

  protected loadRegionUniforms(u: Record<string, WebGLUniformLocation>, on: boolean) {
    this.gl.uniform1i(u.uLoadRegionOn!, on ? 1 : 0)
    this.gl.uniform1i(u.uLoadSegmentCount!, this.loadSegmentCount)
  }

  protected updateEntityState() {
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

  protected pick(x: number, y: number): EntityTarget | null {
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

  protected setHover(target: EntityTarget | null, point: number[] | null = null) {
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
}
