import type { PartMesh } from '@/model/mesh'
import { usageBounds } from '@/model/orientation'
import { viewOf } from '@/viewer/camera'
import type { Load, Support, Unit } from '@/stores/project'
import { ViewerDeformation } from '@/viewer/render/deformation'
import { joinBoxes } from '@/viewer/scene'
import type { SymbolRequest, SymbolResult } from './symbols.worker'

const GL = WebGL2RenderingContext
const FIT_DISTANCE_PER_RADIUS = Math.sqrt(1 + 1 / Math.tan((35 * Math.PI) / 360) ** 2)
const SYMBOL_ZOOM_DELAY = 200

export abstract class ViewerGlyphs extends ViewerDeformation {
  protected supports: Support[] = []
  protected loads: Load[] = []
  protected unit: Unit = 'mm'
  protected arrows?: { vao: WebGLVertexArrayObject; buffer: WebGLBuffer; count: number }
  /** The load arrows, then the reaction arrows of the result. */
  protected forces?: { vao: WebGLVertexArrayObject; buffer: WebGLBuffer; counts: number[] }
  protected forceLabels: { id: number; point: number[]; at: number[] }[] = []
  protected glyphs?: {
    vao: WebGLVertexArrayObject
    buffer: WebGLBuffer
    /** The instance counts of the fixed, the other, the displacement arrow, the mark and the ghost line glyphs. */
    counts: number[]
  }
  /** The displacement ghost: face triangles, then vertex points. */
  protected ghost?: {
    vao: WebGLVertexArrayObject
    buffer: WebGLBuffer
    fill: number
    points: number
  }
  protected symbolBuildDistance = 0
  protected symbolTimer = 0
  protected symbolWorker?: Worker
  private symbolMesh?: PartMesh
  private symbolGeneration = 0
  private symbolBusy = false
  private symbolQueued = false
  private zoomBuild = false
  private refit = false

  /** Builds the symbols after the zoom stops, and drops a zoom-caused build that is not complete. */
  protected zoomed() {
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

  /**
   * Builds the symbols in a worker. The current symbols stay until the newest build is complete.
   * With `refit`, the view fits the part and the new symbols when the build is complete.
   */
  protected updateArrows(zoom = false, refit = false) {
    this.symbolBuildDistance = this.camera.dist
    this.symbolsStale = false
    this.zoomBuild = zoom
    this.refit ||= refit
    this.symbolGeneration++
    this.symbolQueued = false
    if (!this.partMesh) {
      this.refit = false
      this.freeArrows()
      this.freeGlyphs()
      this.glyphBox = undefined
      this.setClip()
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
      glyphRadius:
        (this.camera.dist * this.camera.radius) /
        (FIT_DISTANCE_PER_RADIUS * this.camera.frameRadius),
    }
    this.symbolWorker.postMessage(request, [])
    this.symbolMesh = mesh
    this.symbolBusy = true
    this.symbolQueued = false
  }

  private uploadSymbols(result: SymbolResult) {
    const {
      arrows: data,
      fixed,
      other,
      displacement,
      marks,
      ghostFill,
      ghostLines,
      ghostPoints,
    } = result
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
    const groups = [fixed, other, displacement, marks, ghostLines]
    if (groups.some((group) => group.length)) {
      const glyphs = new Float32Array(groups.reduce((sum, group) => sum + group.length, 0))
      groups.reduce((offset, group) => (glyphs.set(group, offset), offset + group.length), 0)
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
      this.glyphs = { vao, buffer, counts: groups.map((group) => group.length / 6) }
    }
    if (ghostFill.length || ghostPoints.length) {
      const gl = this.gl
      const vao = gl.createVertexArray()
      const buffer = gl.createBuffer()
      gl.bindVertexArray(vao)
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
      const ghost = new Float32Array(ghostFill.length + ghostPoints.length)
      ghost.set(ghostFill)
      ghost.set(ghostPoints, ghostFill.length)
      gl.bufferData(GL.ARRAY_BUFFER, ghost, GL.STATIC_DRAW)
      gl.enableVertexAttribArray(0)
      this.ghost = { vao, buffer, fill: ghostFill.length / 3, points: ghostPoints.length / 3 }
    }
    this.glyphBox = [data, ...groups, ghostFill, ghostPoints]
      .filter((group) => group.length)
      .map((group) => usageBounds(group, this.rotation) as [number[], number[]])
      .reduce<[number[], number[]] | undefined>(joinBoxes, undefined)
    const tween = this.turn?.view
    if (this.refit) {
      this.refit = false
      this.fit(true)
      if (tween) this.turn!.view = [tween[0], viewOf(this.camera)]
    } else this.setClip()
    this.request()
  }

  protected freeGlyphs() {
    if (this.ghost) {
      this.gl.deleteVertexArray(this.ghost.vao)
      this.gl.deleteBuffer(this.ghost.buffer)
      this.ghost = undefined
    }
    if (this.glyphs) {
      this.gl.deleteVertexArray(this.glyphs.vao)
      this.gl.deleteBuffer(this.glyphs.buffer)
      this.glyphs = undefined
    }
  }

  /**
   * Shows the load arrows and the reaction arrows of the result, 6 part coordinates per arrow. Each
   * label has a point and the part surface point `at` for the test of the hidden labels.
   */
  setForces(
    loads: Float32Array,
    reactions: Float32Array,
    labels: { id: number; point: number[]; at: number[] }[],
  ) {
    const gl = this.gl
    if (this.forces) {
      gl.deleteVertexArray(this.forces.vao)
      gl.deleteBuffer(this.forces.buffer)
      this.forces = undefined
    }
    const data = new Float32Array(loads.length + reactions.length)
    data.set(loads)
    data.set(reactions, loads.length)
    if (data.length) {
      const vao = gl.createVertexArray()
      const buffer = gl.createBuffer()
      gl.bindVertexArray(vao)
      gl.bindBuffer(GL.ARRAY_BUFFER, buffer)
      gl.bufferData(GL.ARRAY_BUFFER, data, GL.STATIC_DRAW)
      for (const location of [0, 1]) {
        gl.enableVertexAttribArray(location)
        gl.vertexAttribDivisor(location, 1)
      }
      gl.vertexAttribI4ui(2, 0, 0, 0, 0)
      this.forces = { vao, buffer, counts: [loads.length / 6, reactions.length / 6] }
    }
    this.forceBox = data.length
      ? (usageBounds(data, this.rotation) as [number[], number[]])
      : undefined
    this.forceLabels = labels
    this.labelAnchors = undefined
    this.hiddenAt = -Infinity
    this.setClip()
    this.request()
  }

  protected freeArrows() {
    if (this.arrows) {
      this.gl.deleteVertexArray(this.arrows.vao)
      this.gl.deleteBuffer(this.arrows.buffer)
      this.arrows = undefined
    }
  }
}
