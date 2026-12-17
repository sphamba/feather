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
  /** Edge id, its two face ids and its two end vertex ids per tangent edge. */
  tangentEdges?: Uint32Array
  /** Notes about the repairs of the STL file at load. */
  repairs?: string[]
  /** The global element size of a mesh with no set size, in the part unit. */
  defaultMeshSize?: number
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

export interface GeneratedSurface {
  positions: Float32Array
  normals: Float32Array
  indices: Uint32Array
  lineIndices: Uint32Array
}

export interface GeneratedMesh extends GeneratedSurface {
  nodes: Float64Array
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
  rawCells: Uint8Array
  wallVolume: number
  coreVolume: number
  nodeTags: Uint32Array
  boundaryTriangles: Uint32Array
  /** The 8-node boundary quadrilaterals: 4 corner nodes, then 4 mid-edge nodes. */
  boundaryQuads: Uint32Array
  /** The part face id of each display triangle, in the order of `boundaryFace`. */
  boundaryFaceIds: Uint32Array
  surfaceNodes: Uint32Array
}

/** Processed part of a study file. `edgeOffsets`: start of each edge polyline in `edgePoints`. */
export interface StoredPart {
  vertices: Float64Array
  triangles: Uint32Array
  triangleFace: Uint32Array
  edgePoints: Uint32Array
  edgeOffsets: Uint32Array
  corners: Uint32Array
}

/** Volume mesh of a study file, arrays as in `GeneratedMesh`. */
export type StoredMesh = Pick<
  GeneratedMesh,
  | 'tets'
  | 'prisms'
  | 'pyramids'
  | 'rawCells'
  | 'nodeTags'
  | 'boundaryTriangles'
  | 'boundaryQuads'
  | 'wallVolume'
  | 'coreVolume'
  | 'warnings'
  | 'passes'
> & { nodes: Float64Array; faceIds: Uint32Array }

/** The boundary face of a display triangle: 4 triangles for each 6-node face, then 6 for each 8-node face. */
export function boundaryFace(mesh: Pick<GeneratedMesh, 'boundaryTriangles'>, triangle: number) {
  const triangles = mesh.boundaryTriangles.length / 6
  return triangle < 4 * triangles
    ? triangle >> 2
    : triangles + Math.floor((triangle - 4 * triangles) / 6)
}

export const storedMesh = (mesh: GeneratedMesh | StoredMesh): StoredMesh =>
  'faceIds' in mesh
    ? mesh
    : {
        ...mesh,
        faceIds: mesh.boundaryFaceIds.filter(
          (_, i) => boundaryFace(mesh, i) !== boundaryFace(mesh, i - 1),
        ),
      }

export function toMesh(part: Part, free = true): PartMesh {
  try {
    const { positions, normals, indices, faceIds, edgePositions, edgeIds, triangleFace } = part
    const { vertexPositions, faceCount, edgeCount, tangentEdges, repairs, defaultMeshSize } = part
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
      tangentEdges,
      repairs,
      defaultMeshSize,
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
      nodes: mesh.nodes,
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
      rawCells: mesh.rawCells,
      wallVolume: mesh.wallVolume,
      coreVolume: mesh.coreVolume,
      nodeTags: mesh.nodeTags,
      boundaryTriangles: mesh.boundaryTriangles,
      boundaryQuads: mesh.boundaryQuads,
      boundaryFaceIds: mesh.boundaryFaceIds,
      surfaceNodes: mesh.surfaceNodes,
    }
  } finally {
    mesh.free()
  }
}

/** The corner of a vertex that the shape optimization removed. */
export const REMOVED = 0xffffffff

/** The processed part of `mesh`, with the points that have the same position joined. */
export function storedPart(mesh: PartMesh): StoredPart {
  const index = new Map<string, number>()
  const vertices: number[] = []
  const vertex = (positions: Float32Array, at: number) => {
    const point = [...positions.subarray(at * 3, at * 3 + 3)]
    const key = point.join()
    let id = index.get(key)
    if (id === undefined) {
      index.set(key, (id = index.size))
      vertices.push(...point)
    }
    return id
  }
  const triangles = Array.from(mesh.indices, (at) => vertex(mesh.positions, at))
  const edges: number[][] = Array.from({ length: mesh.edgeCount }, () => [])
  for (let segment = 0; segment < mesh.edgeIds.length / 2; segment++) {
    const edge = edges[mesh.edgeIds[segment * 2]!]!
    if (!edge.length) edge.push(vertex(mesh.edgePositions, segment * 2))
    edge.push(vertex(mesh.edgePositions, segment * 2 + 1))
  }
  const corners = Array.from({ length: mesh.vertexPositions.length / 3 }, (_, at) =>
    Number.isNaN(mesh.vertexPositions[at * 3]) ? REMOVED : vertex(mesh.vertexPositions, at),
  )
  let start = 0
  return {
    vertices: Float64Array.from(vertices),
    triangles: Uint32Array.from(triangles),
    triangleFace: mesh.triangleFace.slice(),
    edgePoints: Uint32Array.from(edges.flat()),
    edgeOffsets: Uint32Array.from(edges, (edge) => (start += edge.length) - edge.length),
    corners: Uint32Array.from(corners),
  }
}

export function restorePart(part: Part, stored: StoredPart): PartMesh {
  const { vertices, triangles, triangleFace, edgePoints, edgeOffsets, corners } = stored
  part.setGeometry(vertices, triangles, triangleFace, edgePoints, edgeOffsets, corners)
  return toMesh(part, false)
}

export function restoreMesh(part: Part, stored: StoredMesh): GeneratedMesh {
  return toVolumeMesh(
    part.setMesh(
      stored.nodes,
      stored.tets,
      stored.prisms,
      stored.pyramids,
      stored.rawCells,
      stored.nodeTags,
      stored.boundaryTriangles,
      stored.boundaryQuads,
      stored.faceIds,
      stored.wallVolume,
      stored.coreVolume,
      stored.warnings,
      stored.passes,
    ),
  )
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
