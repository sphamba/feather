import type { Part, VolumeMesh } from '@wasm'

export interface PartMesh {
  positions: Float32Array
  normals: Float32Array
  indices: Uint32Array
  faceIds: Uint32Array
  edgePositions: Float32Array
  edgeIds: Uint32Array
  triangleFace: Uint32Array
  vertexPositions: Float32Array
  faceCount: number
  edgeCount: number
}

type FaceArea = { area: number; vector: [number, number, number] }

const faceAreaCache = new WeakMap<PartMesh, FaceArea[]>()

export function faceAreas(mesh: PartMesh): FaceArea[] {
  const cached = faceAreaCache.get(mesh)
  if (cached) return cached

  const areas: FaceArea[] = Array.from({ length: mesh.faceCount }, () => ({
    area: 0,
    vector: [0, 0, 0],
  }))
  for (let i = 0; i < mesh.indices.length; i += 3) {
    const face = areas[mesh.triangleFace[i / 3]!]
    if (!face) continue
    const a = mesh.indices[i]! * 3
    const b = mesh.indices[i + 1]! * 3
    const c = mesh.indices[i + 2]! * 3
    const ux = mesh.positions[b]! - mesh.positions[a]!
    const uy = mesh.positions[b + 1]! - mesh.positions[a + 1]!
    const uz = mesh.positions[b + 2]! - mesh.positions[a + 2]!
    const vx = mesh.positions[c]! - mesh.positions[a]!
    const vy = mesh.positions[c + 1]! - mesh.positions[a + 1]!
    const vz = mesh.positions[c + 2]! - mesh.positions[a + 2]!
    const x = uy * vz - uz * vy
    const y = uz * vx - ux * vz
    const z = ux * vy - uy * vx
    face.area += Math.hypot(x, y, z) / 2
    face.vector[0] += x / 2
    face.vector[1] += y / 2
    face.vector[2] += z / 2
  }
  faceAreaCache.set(mesh, areas)
  return areas
}

export interface FaceSample {
  faceId: number
  position: [number, number, number]
  normal: [number, number, number]
  area: number
}

const faceSampleCache = new WeakMap<PartMesh, FaceSample[]>()

export function faceSamples(mesh: PartMesh): FaceSample[] {
  const cached = faceSampleCache.get(mesh)
  if (cached) return cached

  const samples: FaceSample[] = []
  for (let i = 0; i < mesh.indices.length; i += 3) {
    const a = mesh.indices[i]! * 3
    const b = mesh.indices[i + 1]! * 3
    const c = mesh.indices[i + 2]! * 3
    const ux = mesh.positions[b]! - mesh.positions[a]!
    const uy = mesh.positions[b + 1]! - mesh.positions[a + 1]!
    const uz = mesh.positions[b + 2]! - mesh.positions[a + 2]!
    const vx = mesh.positions[c]! - mesh.positions[a]!
    const vy = mesh.positions[c + 1]! - mesh.positions[a + 1]!
    const vz = mesh.positions[c + 2]! - mesh.positions[a + 2]!
    const cross: [number, number, number] = [
      uy * vz - uz * vy,
      uz * vx - ux * vz,
      ux * vy - uy * vx,
    ]
    const twiceArea = Math.hypot(...cross)
    if (twiceArea === 0) continue
    samples.push({
      faceId: mesh.triangleFace[i / 3]!,
      position: [0, 1, 2].map(
        (axis) =>
          (mesh.positions[a + axis]! + mesh.positions[b + axis]! + mesh.positions[c + axis]!) / 3,
      ) as [number, number, number],
      normal: cross.map((n) => n / twiceArea) as [number, number, number],
      area: twiceArea / 2,
    })
  }
  const faces = new Map<number, FaceSample[]>()
  for (const sample of samples) {
    const face = faces.get(sample.faceId)
    if (face) face.push(sample)
    else faces.set(sample.faceId, [sample])
  }
  const sampled: FaceSample[] = []
  for (const face of faces.values()) {
    const stride = Math.ceil(face.length / 8)
    for (let i = 0; i < face.length; i += stride) sampled.push(face[i]!)
  }
  faceSampleCache.set(mesh, sampled)
  return sampled
}

export interface GeneratedSurface {
  positions: Float32Array
  normals: Float32Array
  indices: Uint32Array
  lineIndices: Uint32Array
}

export interface GeneratedMesh extends GeneratedSurface {
  linePositions: Float32Array
  warnings: string[]
  passes: number
  nodeCount: number
  tetCount: number
  nodeTags: Uint32Array
  boundaryFaceIds: Uint32Array
}

export function toMesh(part: Part, free = true): PartMesh {
  try {
    const { positions, normals, indices, faceIds, edgePositions, edgeIds, triangleFace } = part
    const { vertexPositions, faceCount, edgeCount } = part
    return {
      positions,
      normals,
      indices,
      faceIds,
      edgePositions,
      edgeIds,
      triangleFace,
      vertexPositions,
      faceCount,
      edgeCount,
    }
  } finally {
    if (free) part.free()
  }
}

export function toVolumeMesh(mesh: VolumeMesh): GeneratedMesh {
  try {
    const positions = mesh.surfacePositions
    const normals = mesh.surfaceNormals
    const indices = mesh.surfaceIndices
    return {
      positions,
      normals,
      indices,
      lineIndices: mesh.boundaryEdges,
      linePositions: mesh.positions,
      warnings: mesh.warnings,
      passes: mesh.passes,
      nodeCount: mesh.nodeCount,
      tetCount: mesh.tetCount,
      nodeTags: mesh.nodeTags,
      boundaryFaceIds: mesh.boundaryFaceIds,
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
