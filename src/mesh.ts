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

const faceSampleCache = new WeakMap<PartMesh, FaceSample[]>()

export function faceSamples(mesh: PartMesh): FaceSample[] {
  const cached = faceSampleCache.get(mesh)
  if (cached) return cached

  const [lo, hi] = bounds(mesh.positions)
  const radius = Math.hypot(...hi.map((v, axis) => v - lo[axis]!)) / 2
  const spacing = radius * 0.05
  const faces = new Map<
    number,
    {
      area: number
      triangles: {
        a: number
        b: number
        c: number
        normal: [number, number, number]
        cumulative: number
      }[]
    }
  >()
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
    const faceId = mesh.triangleFace[i / 3]!
    let face = faces.get(faceId)
    if (!face) {
      face = { area: 0, triangles: [] }
      faces.set(faceId, face)
    }
    const area = twiceArea / 2
    face.area += area
    face.triangles.push({
      a,
      b,
      c,
      normal: cross.map((n) => n / twiceArea) as [number, number, number],
      cumulative: face.area,
    })
  }

  const sampled: FaceSample[] = []
  for (const [faceId, face] of faces) {
    const count = Math.min(16, Math.max(4, Math.round((4 * face.area) / spacing ** 2)))
    const kept: FaceSample[] = []
    let triangleIndex = 0
    for (let k = 0; k < count; k++) {
      const target = ((k + 0.5) / count) * face.area
      while (
        triangleIndex + 1 < face.triangles.length &&
        target > face.triangles[triangleIndex]!.cumulative
      )
        triangleIndex++
      const { a, b, c, normal } = face.triangles[triangleIndex]!
      let u = (0.5 + k * 0.7548776662466927) % 1
      let v = (0.5 + k * 0.5698402909980532) % 1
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
      if (
        kept.length < 4 ||
        kept.every(
          (sample) =>
            Math.hypot(...position.map((value, axis) => value - sample.position[axis]!)) >= spacing,
        )
      )
        kept.push({ faceId, position, normal })
    }
    sampled.push(...kept)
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
  tets: Uint32Array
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

export function placeOnPlate(mesh: PartMesh, direction: [number, number, number]): PartMesh {
  const d = direction.map((value) => value / Math.hypot(...direction))
  const sine = Math.hypot(d[0]!, d[1]!)
  const cosine = d[2]!
  const axis = sine ? [d[1]! / sine, -d[0]! / sine, 0] : [1, 0, 0]
  const rotate = (data: Float32Array) => {
    const result = new Float32Array(data.length)
    for (let i = 0; i < data.length; i += 3) {
      const [x, y, z] = [data[i]!, data[i + 1]!, data[i + 2]!]
      if (!sine) {
        result[i] = x
        result[i + 1] = cosine > 0 ? y : -y
        result[i + 2] = cosine > 0 ? z : -z
        continue
      }
      const dot = axis[0]! * x + axis[1]! * y
      result[i] = x * cosine + axis[1]! * z * sine + axis[0]! * dot * (1 - cosine)
      result[i + 1] = y * cosine - axis[0]! * z * sine + axis[1]! * dot * (1 - cosine)
      result[i + 2] = z * cosine + (axis[0]! * y - axis[1]! * x) * sine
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
