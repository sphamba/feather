import { partToUsage, usageToPart, type Vector3 } from '@/model/orientation'
import { ViewerInteraction } from '@/viewer/input/interaction'
import { nearestSurfacePoint, rayHit } from '@/viewer/overlay/load-region'
import {
  chooseDimension,
  DIMENSION_GAP,
  dimensionFade,
  dimensionLabel,
  dimensionPoints,
  gizmoAxes,
  type DimensionChoice,
} from '@/viewer/overlay/overlay'
import { entityPoints, highlightCenter } from '@/viewer/input/picking'
import { dot, modelView, stacked, type Program } from '@/viewer/scene'
import { circleOf, circleSegments, drawSizeCircle } from '@/viewer/overlay/size-circle'

const GL = WebGL2RenderingContext
const FORCE_ARROW_LINE_WIDTH = 8
const REACTION_ARROW_LINE_WIDTH = 14
const LOAD_COLOR: [number, number, number] = [0.153, 0.278, 0.847]
const SLICE_COLOR: [number, number, number] = [0.2, 0.65, 0.95]
const PURPLE: [number, number, number] = [0.553, 0.247, 0.82]
/** The colors of the glyph groups: fixed, other, displacement arrow, mark and ghost line. */
const GLYPH_COLORS: [number, number, number][] = [
  [0.118, 0.62, 0.416],
  [0.89, 0.659, 0.106],
  PURPLE,
  PURPLE,
  PURPLE,
]
const ARROW_HEAD = 2.5
/** The displacement head is at most this fraction of the arrow, so that a short arrow keeps its true length. */
const DISPLACEMENT_HEAD_FRACTION = 0.3
const DISPLACEMENT_ARROWS = 2
const DIMENSION_COLOR = [24 / 255, 33 / 255, 43 / 255]
const DIMENSION_SLIDE_MS = 250
const DIMENSION_FADE_MS = 150
/** Premultiplied purple. The part hides the displacement symbols, so the hidden parts show faintly. */
const ghostColor = (alpha: number) => [...PURPLE.map((value) => value * alpha), alpha]
/** Label id of the first labeled result marker. The next markers go down from it. */
export const MARKER_LABEL = -2

export abstract class ViewerRender extends ViewerInteraction {
  private showMeshLines = true
  private showEdges = true
  private boxLines?: { vao: WebGLVertexArrayObject; buffer: WebGLBuffer }
  private infillEdges?: { vao: WebGLVertexArrayObject; buffer: WebGLBuffer; count: number }
  private dimensions: {
    choice: DimensionChoice
    points: number[][]
    slide?: { from: number[][]; start: number }
    fade?: { from: number[][]; start: number }
  }[] = []
  private dimensionsShown: { points: number[][]; opacity: number }[] | null = null
  private sizeCircle: number | null = null

  /** Shows a circle with the diameter `mm` at the middle of the part, or no circle for null. */
  setSizeCircle(mm: number | null) {
    this.sizeCircle = mm
    this.request()
  }

  setShowEdges(show: boolean) {
    if (this.showEdges === show) return
    this.showEdges = show
    this.request()
  }

  /** X-ray lines over the part, 6 values (2 end points) per segment. */
  setInfillEdges(positions: Float32Array) {
    const gl = this.gl
    if (!this.infillEdges) {
      const vao = gl.createVertexArray()
      const buffer = gl.createBuffer()
      gl.bindVertexArray(vao)
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
      for (const location of [0, 1]) {
        gl.enableVertexAttribArray(location)
        gl.vertexAttribPointer(location, 3, GL.FLOAT, false, 24, location * 12)
        gl.vertexAttribDivisor(location, 1)
      }
      gl.bindVertexArray(null)
      this.infillEdges = { vao, buffer, count: 0 }
    }
    gl.bindBuffer(GL.ARRAY_BUFFER, this.infillEdges.buffer)
    gl.bufferData(GL.ARRAY_BUFFER, positions, GL.STATIC_DRAW)
    this.infillEdges.count = positions.length / 6
    this.request()
  }

  setShowMeshLines(show: boolean) {
    if (this.showMeshLines === show) return
    this.showMeshLines = show
    this.request()
  }

  private projectToCanvas = (point: number[]) =>
    this.camera.project(point, this.canvas.clientWidth, this.canvas.clientHeight)

  private drawBoxLines(view: Float32Array, proj: Float32Array) {
    this.dimensionsShown = null
    if (this.options.plate || this.layerStep !== 0 || !this.partBox) return
    const gl = this.gl
    if (!this.boxLines) {
      const vao = gl.createVertexArray()
      const buffer = gl.createBuffer()
      gl.bindVertexArray(vao)
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
      for (const location of [0, 1]) {
        gl.enableVertexAttribArray(location)
        gl.vertexAttribDivisor(location, 1)
      }
      gl.vertexAttribI4ui(2, 0, 0, 0, 0)
      this.boxLines = { vao, buffer }
    }
    const { vao, buffer } = this.boxLines
    const box = this.partBox
    const { origin, back } = this.eye()
    const now = performance.now()
    const age = (start: number, ms: number) =>
      this.reducedMotion.matches ? Infinity : (now - start) / ms
    const shown = [0, 1, 2].map((axis) => {
      const last = this.dimensions[axis]
      const choice = chooseDimension(box, axis, origin, this.projectToCanvas, last?.choice)
      const target = dimensionPoints(box, axis, choice, DIMENSION_GAP / choice.gain)
      const moved = last && last.choice.edge !== choice.edge
      let fade = last?.fade
      if (moved) {
        const f = fade ? Math.min(2, age(fade.start, DIMENSION_FADE_MS)) : 2
        if (f >= 1) fade = { from: last.points, start: now - (2 - f) * DIMENSION_FADE_MS }
      }
      const turned = !moved && last && last.choice.along !== choice.along
      const slide = turned ? { from: last.points, start: now } : moved ? undefined : last?.slide
      const t = slide ? Math.min(1, age(slide.start, DIMENSION_SLIDE_MS)) : 1
      const k = t * t * (3 - 2 * t)
      const points =
        k < 1
          ? slide!.from.map((point, i) => point.map((v, j) => v + (target[i]![j]! - v) * k))
          : target
      const f = fade ? Math.min(2, age(fade.start, DIMENSION_FADE_MS)) : 2
      if (k < 1 || f < 2) this.request()
      this.dimensions[axis] = {
        choice,
        points,
        slide: k < 1 ? slide : undefined,
        fade: f < 2 ? fade : undefined,
      }
      return {
        points: f < 1 ? fade!.from : points,
        opacity: Math.abs(1 - f) * dimensionFade(back, axis),
      }
    })
    this.dimensionsShown = shown
    const positions = new Float32Array(
      shown.flatMap(({ points: [edge0, edge1, arrow0, arrow1, end0, end1] }) =>
        [arrow0!, arrow1!, edge0!, end0!, edge1!, end1!].flat(),
      ),
    )
    gl.bindVertexArray(vao)
    gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
    gl.bufferData(GL.ARRAY_BUFFER, positions, GL.DYNAMIC_DRAW)
    const program = this.programs.arrow
    const u = program.u
    gl.useProgram(program.program)
    gl.uniformMatrix4fv(u.uView!, false, view)
    gl.uniformMatrix4fv(u.uProj!, false, proj)
    gl.uniform2f(u.uViewport!, this.canvas.width, this.canvas.height)
    gl.uniform1f(u.uHeadFraction!, 0.5)
    gl.enable(GL.BLEND)
    gl.blendFunc(GL.ONE, GL.ONE_MINUS_SRC_ALPHA)
    gl.disable(GL.DEPTH_TEST)
    shown.forEach(({ opacity }, axis) => {
      if (!opacity) return
      gl.uniform4f(
        u.uColor!,
        ...(DIMENSION_COLOR.map((value) => value * opacity) as Vector3),
        opacity,
      )
      for (const [first, count, width, head] of [
        [0, 1, FORCE_ARROW_LINE_WIDTH, ARROW_HEAD],
        [1, 2, FORCE_ARROW_LINE_WIDTH / 2, 0],
      ] as const) {
        for (const location of [0, 1])
          gl.vertexAttribPointer(
            location,
            3,
            GL.FLOAT,
            false,
            24,
            (axis * 3 + first) * 24 + location * 12,
          )
        gl.uniform1f(u.uWidth!, width * devicePixelRatio)
        gl.uniform1f(u.uHeadSize!, head)
        gl.uniform1i(u.uDouble!, head ? 1 : 0)
        gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, count)
      }
    })
    gl.uniform1i(u.uDouble!, 0)
    gl.enable(GL.DEPTH_TEST)
    gl.disable(GL.BLEND)
  }

  protected draw() {
    const { gl, targets, mesh, volumeMesh, programs: p } = this
    if (!targets) return
    const { width: w, height: h } = this.canvas
    const s = this.options.plate ? 0 : 1
    const [hw, hh] = [Math.max(1, w >> s), Math.max(1, h >> s)]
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
    const drawSurface = () => {
      if (this.drawMeshSlice(u)) return
      gl.drawElements(GL.TRIANGLES, indexCount, GL.UNSIGNED_INT, 0)
      drawCap()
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
    gl.uniform1f(u.uMax!, this.fieldMax / Math.max(this.load, 1e-3))
    gl.uniform1i(u.uBands!, this.bands)
    this.loadRegionUniforms(u, !surface && this.loadSegmentCount > 0)
    gl.bindVertexArray(surface?.vaos[0] ?? mesh.vaos[0]!)
    gl.bindFramebuffer(GL.FRAMEBUFFER, main!)
    gl.drawBuffers([GL.NONE, GL.COLOR_ATTACHMENT1])
    gl.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT)
    drawSurface()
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
    drawSurface()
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
      const meshSlice = this.slice?.mesh
      const result = surface?.resultBuffers.length === 2 && !meshSlice
      if (result || meshSlice) gl.uniform4f(u.uColor!, 0.02, 0.02, 0.03, 1)
      else gl.uniform4f(u.uColor!, 0.3, 0.34, 0.38, 1)
      gl.uniform1f(u.uDeformation!, result ? deformation : 0)
      this.clipUniforms(u, !!this.slice)
      if (!meshSlice || !this.slice!.settings.whole) {
        gl.bindVertexArray(volumeMesh.vaos[1]!)
        gl.drawElements(GL.LINES, volumeMesh.lineCount, GL.UNSIGNED_INT, 0)
      }
      gl.uniform1f(u.uDeformation!, 0)
      this.clipUniforms(u, false)
      this.drawMeshSliceLines()
      gl.disable(GL.BLEND)
      gl.depthFunc(GL.LESS)
    }
    if (this.infillEdges?.count) {
      gl.disable(GL.DEPTH_TEST)
      gl.enable(GL.BLEND)
      gl.blendFunc(GL.ONE, GL.ONE_MINUS_SRC_ALPHA)
      u = use(p.edge, { uEntityState: this.entityTexture! })
      gl.uniform1i(u.uXray!, 0)
      gl.uniform4f(u.uFlatColor!, 0.3, 0.34, 0.38, 0.2)
      gl.uniformMatrix4fv(u.uView!, false, partView)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
      gl.uniform2f(u.uViewport!, w, h)
      gl.uniform1f(u.uWidth!, lineWidth / 2)
      gl.vertexAttribI4ui(2, 0, 0, 0, 0)
      gl.bindVertexArray(this.infillEdges.vao)
      gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, this.infillEdges.count)
      gl.uniform4f(u.uFlatColor!, 0, 0, 0, 0)
      gl.disable(GL.BLEND)
      gl.enable(GL.DEPTH_TEST)
    }
    this.drawBoxLines(view, proj)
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
        if (!marker || this.modeShape) continue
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
      if (this.ghost) {
        const { vao, buffer, fill, points } = this.ghost
        gl.bindVertexArray(vao)
        gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
        if (fill) {
          u = use(p.line, {})
          gl.uniformMatrix4fv(u.uView!, false, partView)
          gl.uniformMatrix4fv(u.uProj!, false, proj)
          gl.uniform1f(u.uDeformation!, 0)
          this.clipUniforms(u, false)
          gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, 0)
          gl.vertexAttribDivisor(0, 0)
          gl.enable(GL.POLYGON_OFFSET_FILL)
          gl.polygonOffset(-1, -1)
          for (const [func, alpha] of [
            [GL.GREATER, 0.08],
            [GL.LEQUAL, 0.25],
          ] as const) {
            gl.depthFunc(func)
            gl.uniform4fv(u.uColor!, ghostColor(alpha))
            gl.drawArrays(GL.TRIANGLES, 0, fill)
          }
          gl.disable(GL.POLYGON_OFFSET_FILL)
        }
        if (points) {
          u = use(p.vertex, { uEntityState: this.entityTexture! })
          gl.uniformMatrix4fv(u.uView!, false, partView)
          gl.uniformMatrix4fv(u.uProj!, false, proj)
          gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
          gl.uniform2f(u.uViewport!, w, h)
          gl.uniform1f(u.uWidth!, 12 * devicePixelRatio)
          gl.uniform1i(u.uSizeByState!, 0)
          gl.uniform1i(u.uXray!, 0)
          gl.uniform1i(u.uMarker!, 1)
          gl.uniform3fv(u.uMarkerColor!, PURPLE)
          gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, fill * 12)
          gl.vertexAttribDivisor(0, 1)
          gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, points)
          gl.uniform1i(u.uMarker!, 0)
        }
      }
      if (this.arrows?.count) {
        u = use(p.arrow, {})
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.uniform2f(u.uViewport!, w, h)
        gl.uniform1f(u.uWidth!, FORCE_ARROW_LINE_WIDTH * devicePixelRatio)
        gl.uniform1f(u.uHeadSize!, ARROW_HEAD)
        gl.uniform1f(u.uHeadFraction!, 1)
        gl.uniform4f(u.uColor!, ...LOAD_COLOR, 1)
        gl.bindVertexArray(this.arrows.vao)
        gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, this.arrows.count)
      }
      if (this.forces) {
        u = use(p.arrow, {})
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.uniform2f(u.uViewport!, w, h)
        gl.uniform1f(u.uHeadSize!, ARROW_HEAD)
        gl.uniform1f(u.uHeadFraction!, 1)
        gl.bindVertexArray(this.forces.vao)
        gl.bindBuffer(GL.ARRAY_BUFFER, this.forces.buffer)
        const [loads = 0, reactions = 0] = this.forces.counts
        for (const [first, count, width, rgb] of [
          [0, loads, FORCE_ARROW_LINE_WIDTH, LOAD_COLOR],
          [loads, reactions, REACTION_ARROW_LINE_WIDTH, GLYPH_COLORS[0]!],
        ] as const) {
          if (!count) continue
          for (const location of [0, 1])
            gl.vertexAttribPointer(location, 3, GL.FLOAT, false, 24, first * 24 + location * 12)
          gl.uniform1f(u.uWidth!, width * devicePixelRatio)
          gl.uniform4f(u.uColor!, ...rgb, 1)
          gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, count)
        }
      }
      if (this.glyphs) {
        u = use(p.arrow, {})
        gl.uniformMatrix4fv(u.uView!, false, partView)
        gl.uniformMatrix4fv(u.uProj!, false, proj)
        gl.uniform2f(u.uViewport!, w, h)
        gl.uniform1f(u.uWidth!, FORCE_ARROW_LINE_WIDTH * devicePixelRatio)
        gl.bindVertexArray(this.glyphs.vao)
        gl.bindBuffer(GL.ARRAY_BUFFER, this.glyphs.buffer)
        gl.uniform1f(u.uHeadFraction!, DISPLACEMENT_HEAD_FRACTION)
        let first = 0
        for (const [group, count] of this.glyphs.counts.entries()) {
          if (count) {
            for (const location of [0, 1])
              gl.vertexAttribPointer(location, 3, GL.FLOAT, false, 24, first * 24 + location * 12)
            gl.uniform1f(u.uHeadSize!, group === DISPLACEMENT_ARROWS ? ARROW_HEAD : 0)
            if (group >= DISPLACEMENT_ARROWS) {
              gl.depthFunc(GL.GREATER)
              gl.uniform4fv(u.uColor!, ghostColor(0.3))
              gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, count)
              gl.depthFunc(GL.LEQUAL)
            }
            gl.uniform4f(u.uColor!, ...GLYPH_COLORS[group]!, 1)
            gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, count)
          }
          first += count
        }
      }
      if (this.sizeCircle && this.partBox) {
        const { center, radius } = circleOf(this.partBox, this.sizeCircle, this.unit)
        const { right, up } = this.eye()
        drawSizeCircle(gl, p.arrow, circleSegments(center, radius, right, up), view, proj)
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
    const planes = [
      ...(this.slice && this.sliceGpu
        ? [[this.sliceGpu.planeVao, view, SLICE_COLOR, GL.SRC_ALPHA] as const]
        : []),
      ...(this.guidePlane?.shown
        ? [[this.guidePlane.vao, partView, LOAD_COLOR, GL.ONE] as const]
        : []),
    ]
    for (const [vao, planeView, rgb, alphaSource] of planes) {
      gl.enable(GL.DEPTH_TEST)
      gl.enable(GL.BLEND)
      gl.blendFuncSeparate(
        GL.SRC_ALPHA,
        GL.ONE_MINUS_SRC_ALPHA,
        alphaSource,
        GL.ONE_MINUS_SRC_ALPHA,
      )
      gl.depthFunc(GL.LESS)
      gl.lineWidth(2 * devicePixelRatio)
      u = use(p.line, {})
      gl.uniformMatrix4fv(u.uView!, false, planeView)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.bindVertexArray(vao)
      gl.uniform4f(u.uColor!, ...rgb, 0.15)
      gl.enable(GL.POLYGON_OFFSET_FILL)
      gl.polygonOffset(2, 2)
      gl.drawArrays(GL.TRIANGLES, 0, 6)
      gl.disable(GL.POLYGON_OFFSET_FILL)
      gl.depthFunc(GL.LEQUAL)
      gl.uniform4f(u.uColor!, ...rgb, 0.9)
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
    this.options.onOverlay?.({
      box:
        this.dimensionsShown?.map(({ points, opacity }) =>
          dimensionLabel(points.slice(0, 4).map(this.projectToCanvas), opacity),
        ) ?? null,
      gizmo: gizmoAxes(view),
    })
    if ((this.modeShape?.animate || this.motion) && !this.reducedMotion.matches) this.request()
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
      ...(this.modeShape ? [] : this.resultMarkers).flatMap(({ position }, index) => {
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
      ...this.forceLabels.map(({ id, point, at }) => ({ id, point, ends: [{ point, at }] })),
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
}
