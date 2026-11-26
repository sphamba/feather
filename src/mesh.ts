import type { Part, VolumeMesh } from '@wasm'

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

export interface GeneratedSurface {
  positions: Float32Array
  normals: Float32Array
  indices: Uint32Array
  lineIndices: Uint32Array
}

export interface GeneratedMesh extends GeneratedSurface {
  warnings: string[]
  passes: number
  nodeCount: number
  tetCount: number
}

export function toMesh(part: Part, free = true): PartMesh {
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
    if (free) part.free()
  }
}

export function toVolumeMesh(mesh: VolumeMesh): GeneratedMesh {
  try {
    const positions = mesh.positions
    const indices = mesh.boundaryTriangles
    const normals = new Float32Array(positions.length)
    for (let i = 0; i < indices.length; i += 3) {
      const a = indices[i]! * 3
      const b = indices[i + 1]! * 3
      const c = indices[i + 2]! * 3
      const ux = positions[b]! - positions[a]!
      const uy = positions[b + 1]! - positions[a + 1]!
      const uz = positions[b + 2]! - positions[a + 2]!
      const vx = positions[c]! - positions[a]!
      const vy = positions[c + 1]! - positions[a + 1]!
      const vz = positions[c + 2]! - positions[a + 2]!
      const nx = uy * vz - uz * vy
      const ny = uz * vx - ux * vz
      const nz = ux * vy - uy * vx
      for (const offset of [a, b, c]) {
        normals[offset]! += nx
        normals[offset + 1]! += ny
        normals[offset + 2]! += nz
      }
    }
    for (let i = 0; i < normals.length; i += 3) {
      const length = Math.hypot(normals[i]!, normals[i + 1]!, normals[i + 2]!)
      if (!length) continue
      normals[i]! /= length
      normals[i + 1]! /= length
      normals[i + 2]! /= length
    }
    return {
      positions,
      normals,
      indices,
      lineIndices: mesh.boundaryEdges,
      warnings: mesh.warnings,
      passes: mesh.passes,
      nodeCount: mesh.nodeCount,
      tetCount: mesh.tetCount,
    }
  } finally {
    mesh.free()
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
