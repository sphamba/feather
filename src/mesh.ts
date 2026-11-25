import type { Part } from '@wasm'

export interface PartMesh {
  positions: Float32Array
  normals: Float32Array
  indices: Uint32Array
  faceIds: Uint32Array
  edgePositions: Float32Array
  edgeIds: Uint32Array
  triangleFace: Uint32Array
  faceCount: number
  edgeCount: number
}

export function toMesh(part: Part): PartMesh {
  try {
    const { positions, normals, indices, faceIds, edgePositions, edgeIds, triangleFace } = part
    const { faceCount, edgeCount } = part
    return {
      positions,
      normals,
      indices,
      faceIds,
      edgePositions,
      edgeIds,
      triangleFace,
      faceCount,
      edgeCount,
    }
  } finally {
    part.free()
  }
}

export function bounds(positions: Float32Array): [number[], number[]] {
  const lo = [Infinity, Infinity, Infinity]
  const hi = [-Infinity, -Infinity, -Infinity]
  positions.forEach((v, i) => {
    lo[i % 3] = Math.min(lo[i % 3]!, v)
    hi[i % 3] = Math.max(hi[i % 3]!, v)
  })
  return [lo, hi]
}
