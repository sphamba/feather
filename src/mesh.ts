import type { Part, VolumeMesh } from '@wasm'
import type { Rotation } from '@/orientation'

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

export function surfaceVolume(mesh: PartMesh): number {
  let volume = 0
  for (let i = 0; i < mesh.indices.length; i += 3) {
    const a = mesh.indices[i]! * 3
    const b = mesh.indices[i + 1]! * 3
    const c = mesh.indices[i + 2]! * 3
    volume +=
      mesh.positions[a]! *
        (mesh.positions[b + 1]! * mesh.positions[c + 2]! -
          mesh.positions[b + 2]! * mesh.positions[c + 1]!) +
      mesh.positions[a + 1]! *
        (mesh.positions[b + 2]! * mesh.positions[c]! -
          mesh.positions[b]! * mesh.positions[c + 2]!) +
      mesh.positions[a + 2]! *
        (mesh.positions[b]! * mesh.positions[c + 1]! - mesh.positions[b + 1]! * mesh.positions[c]!)
  }
  return volume / 6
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

export function meanNormal(
  mesh: PartMesh,
  face: number,
): { normal: [number, number, number]; flat: boolean } {
  const { area, vector } = faceAreas(mesh)[face] ?? { area: 0, vector: [0, 0, 0] }
  const length = Math.hypot(...vector)
  return {
    normal: (length ? vector.map((value) => value / length) : [0, 0, 0]) as [
      number,
      number,
      number,
    ],
    flat: area > 0 && length >= 0.5 * area,
  }
}

export interface FaceSample {
  faceId: number
  position: [number, number, number]
  normal: [number, number, number]
}

const faceSampleCache = new WeakMap<PartMesh, Map<string, FaceSample[]>>()

function mulberry32(seed: number): () => number {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0
    let value = seed
    value = Math.imul(value ^ (value >>> 15), value | 1)
    value ^= value + Math.imul(value ^ (value >>> 7), value | 61)
    return ((value ^ (value >>> 14)) >>> 0) / 4294967296
  }
}

const distanceSquared = (a: readonly number[], b: readonly number[]): number =>
  (a[0]! - b[0]!) ** 2 + (a[1]! - b[1]!) ** 2 + (a[2]! - b[2]!) ** 2

function jointFaceSamples(mesh: PartMesh, ids: number[]): FaceSample[] {
  const [lo, hi] = bounds(mesh.positions)
  const radius = Math.hypot(...hi.map((v, axis) => v - lo[axis]!)) / 2
  const spacing = radius * 0.05
  const areas = faceAreas(mesh)
  const anchorCount = ids.reduce((total, id) => {
    const area = areas[id]?.area ?? 0
    return area > 0
      ? total + Math.min(16, Math.max(4, Math.round((4 * area) / spacing ** 2)))
      : total
  }, 0)

  const selected = new Set(ids)
  const triangles: {
    faceId: number
    a: number
    b: number
    c: number
    normal: [number, number, number]
    cumulative: number
  }[] = []
  let totalArea = 0
  for (let i = 0; i < mesh.indices.length; i += 3) {
    const faceId = mesh.triangleFace[i / 3]!
    if (!selected.has(faceId)) continue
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
    totalArea += twiceArea / 2
    triangles.push({
      faceId,
      a,
      b,
      c,
      normal: cross.map((n) => n / twiceArea) as [number, number, number],
      cumulative: totalArea,
    })
  }
  if (anchorCount === 0 || totalArea === 0) return []

  let seed = 0x811c9dc5
  for (const id of ids) seed = Math.imul(seed ^ id, 0x01000193)
  const random = mulberry32(seed >>> 0)
  const candidates: FaceSample[] = []
  for (let k = 0; k < 30 * anchorCount; k++) {
    const target = random() * totalArea
    let low = 0
    let high = triangles.length - 1
    while (low < high) {
      const middle = (low + high) >>> 1
      if (target > triangles[middle]!.cumulative) low = middle + 1
      else high = middle
    }
    const { faceId, a, b, c, normal } = triangles[low]!
    let u = random()
    let v = random()
    if (u + v > 1) {
      u = 1 - u
      v = 1 - v
    }
    const position = [0, 1, 2].map(
      (axis) =>
        mesh.positions[a + axis]! +
        u * (mesh.positions[b + axis]! - mesh.positions[a + axis]!) +
        v * (mesh.positions[c + axis]! - mesh.positions[a + axis]!),
    ) as [number, number, number]
    candidates.push({ faceId, position, normal })
  }

  const centroid: [number, number, number] = [0, 0, 0]
  for (const candidate of candidates)
    for (let axis = 0; axis < 3; axis++)
      centroid[axis] = centroid[axis]! + candidate.position[axis]!
  for (let axis = 0; axis < 3; axis++) centroid[axis] = centroid[axis]! / candidates.length

  let next = 0
  let nearestCentroid = Infinity
  for (const [i, candidate] of candidates.entries()) {
    const distance = distanceSquared(candidate.position, centroid)
    if (distance < nearestCentroid) {
      nearestCentroid = distance
      next = i
    }
  }
  const nearest = Array.from({ length: candidates.length }, () => Infinity)
  const sampled: FaceSample[] = []
  for (let k = 0; k < anchorCount; k++) {
    const sample = candidates[next]!
    sampled.push(sample)
    let farthest = 0
    let farthestDistance = -1
    for (const [i, candidate] of candidates.entries()) {
      nearest[i] = Math.min(nearest[i]!, distanceSquared(candidate.position, sample.position))
      if (nearest[i]! > farthestDistance) {
        farthestDistance = nearest[i]!
        farthest = i
      }
    }
    next = farthest
  }
  return sampled
}

export function faceSamples(mesh: PartMesh, faceIds?: readonly number[]): FaceSample[] {
  let cache = faceSampleCache.get(mesh)
  if (!cache) {
    cache = new Map()
    faceSampleCache.set(mesh, cache)
  }
  if (!faceIds) {
    const cached = cache.get('per-face')
    if (cached) return cached
    const sampled = Array.from({ length: mesh.faceCount }, (_, id) => id).flatMap((id) =>
      faceSamples(mesh, [id]),
    )
    cache.set('per-face', sampled)
    return sampled
  }

  const requested = new Set(faceIds)
  const ids = Array.from({ length: mesh.faceCount }, (_, id) => id).filter((id) =>
    requested.has(id),
  )
  const key = `joint:${ids.join(',')}`
  const cached = cache.get(key)
  if (cached) return cached
  const sampled = jointFaceSamples(mesh, ids)
  cache.set(key, sampled)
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
  tets: Uint32Array
  prismCount: number
  prisms: Uint32Array
  pyramidCount: number
  pyramids: Uint32Array
  rawTets: Uint8Array
  wallVolume: number
  coreVolume: number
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
      tets: mesh.tets,
      prismCount: mesh.prismCount,
      prisms: mesh.prisms,
      pyramidCount: mesh.pyramidCount,
      pyramids: mesh.pyramids,
      rawTets: mesh.rawTets,
      wallVolume: mesh.wallVolume,
      coreVolume: mesh.coreVolume,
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

export function plateSize(diagonalMm: number): number {
  const target = Math.max(20, diagonalMm / 10)
  const magnitude = 10 ** Math.floor(Math.log10(target))
  return [1, 2, 5, 10].find((value) => value * magnitude >= target)! * magnitude
}

export function placeOnPlate(mesh: PartMesh, rotation: Rotation): PartMesh {
  const rotate = (data: Float32Array) => {
    const result = new Float32Array(data.length)
    for (let i = 0; i < data.length; i += 3) {
      for (let row = 0; row < 3; row++) {
        result[i + row] =
          rotation[row * 3]! * data[i]! +
          rotation[row * 3 + 1]! * data[i + 1]! +
          rotation[row * 3 + 2]! * data[i + 2]!
      }
    }
    return result
  }
  const rotated = rotate(mesh.positions)
  const [lo, hi] = bounds(rotated)
  const offset = [-(lo[0]! + hi[0]!) / 2, -(lo[1]! + hi[1]!) / 2, -lo[2]!]
  const move = (data: Float32Array) => {
    for (let i = 0; i < data.length; i += 3)
      for (let component = 0; component < 3; component++)
        data[i + component] = data[i + component]! + offset[component]!
    return data
  }
  return {
    ...mesh,
    positions: move(rotated),
    normals: rotate(mesh.normals),
    edgePositions: move(rotate(mesh.edgePositions)),
    vertexPositions: move(rotate(mesh.vertexPositions)),
  }
}
