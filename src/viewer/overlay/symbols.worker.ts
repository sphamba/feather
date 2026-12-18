import type { PartMesh } from '@/model/mesh'
import type { Rotation } from '@/model/orientation'
import type { Load, Support, Unit } from '@/stores/project'
import { displacementArrows, displacementGhosts, loadArrows, supportGlyphs } from './symbols'

export interface SymbolRequest {
  generation: number
  /** Sent only when the part changes. */
  mesh?: PartMesh
  loads: Load[]
  supports: Support[]
  rotation: Rotation
  unit: Unit
  arrowRadius: number
  glyphRadius: number
}

export interface SymbolResult {
  generation: number
  arrows: Float32Array
  fixed: Float32Array
  other: Float32Array
  displacement: Float32Array
  marks: Float32Array
  ghostFill: Float32Array
  ghostLines: Float32Array
  ghostPoints: Float32Array
}

let mesh: PartMesh

self.addEventListener('message', ({ data }: MessageEvent<SymbolRequest>) => {
  mesh = data.mesh ?? mesh
  const glyphs = (fixed: boolean) =>
    supportGlyphs(
      data.supports.filter((support) => (support.kind === 'fixed') === fixed),
      mesh,
      data.glyphRadius,
    )
  const { arrows: displacement, marks } = displacementArrows(
    data.loads,
    mesh,
    data.rotation,
    data.unit,
    data.arrowRadius,
  )
  const ghost = displacementGhosts(data.loads, mesh, data.rotation, data.unit)
  const result: SymbolResult = {
    generation: data.generation,
    arrows: loadArrows(data.loads, mesh, data.rotation, data.unit, data.arrowRadius),
    fixed: glyphs(true),
    other: glyphs(false),
    displacement,
    marks,
    ghostFill: ghost.fill,
    ghostLines: ghost.lines,
    ghostPoints: ghost.points,
  }
  self.postMessage(result, {
    transfer: Object.values(result).flatMap((value) =>
      value instanceof Float32Array ? [value.buffer] : [],
    ),
  })
})
