import type { PartMesh } from '@/mesh'
import type { Rotation } from '@/orientation'
import type { Load, Support, Unit } from '@/stores/project'
import { loadArrows, supportGlyphs } from './symbols'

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
  const result: SymbolResult = {
    generation: data.generation,
    arrows: loadArrows(data.loads, mesh, data.rotation, data.unit, data.arrowRadius),
    fixed: glyphs(true),
    other: glyphs(false),
  }
  self.postMessage(result, {
    transfer: [result.arrows.buffer, result.fixed.buffer, result.other.buffer],
  })
})
