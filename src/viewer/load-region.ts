import type { PartMesh } from '@/mesh'
import type { SupportTarget } from '@/stores/project'

type LocalizedTarget = SupportTarget & { type: 'edge' | 'vertex'; radius: number }
type Topology = { adjacency: number[][]; pointKeys: string[] }

const topologyCache = new WeakMap<PartMesh, Topology>()
const SAMPLES = [
  [1 / 6, 1 / 6],
  [2 / 3, 1 / 6],
  [1 / 6, 2 / 3],
] as const

const pointKey = (positions: Float32Array, offset: number) =>
  `${positions[offset]},${positions[offset + 1]},${positions[offset + 2]}`

function topology(mesh: PartMesh): Topology {
  const cached = topologyCache.get(mesh)
  if (cached) return cached
  const pointKeys = Array.from({ length: mesh.positions.length / 3 }, (_, index) =>
    pointKey(mesh.positions, index * 3),
  )
  const edges = new Map<string, number[]>()
  for (let triangle = 0; triangle < mesh.indices.length / 3; triangle++) {
    for (let local = 0; local < 3; local++) {
      const a = pointKeys[mesh.indices[triangle * 3 + local]!]!
      const b = pointKeys[mesh.indices[triangle * 3 + ((local + 1) % 3)]!]!
      const key = a < b ? `${a}|${b}` : `${b}|${a}`
      const incident = edges.get(key)
      if (incident) incident.push(triangle)
      else edges.set(key, [triangle])
    }
  }
  const adjacency = Array.from({ length: mesh.indices.length / 3 }, () => [] as number[])
  for (const incident of edges.values())
    for (const a of incident) for (const b of incident) if (a !== b) adjacency[a]!.push(b)
  const result = { adjacency, pointKeys }
  topologyCache.set(mesh, result)
  return result
}

function distanceSquared(point: number[], a: number[], b: number[]) {
  const direction = b.map((value, axis) => value - a[axis]!)
  const offset = point.map((value, axis) => value - a[axis]!)
  const lengthSquared = direction.reduce((sum, value) => sum + value * value, 0)
  const fraction = lengthSquared
    ? Math.max(
        0,
        Math.min(
          1,
          direction.reduce((sum, value, axis) => sum + value * offset[axis]!, 0) / lengthSquared,
        ),
      )
    : 0
  return offset.reduce((sum, value, axis) => sum + (value - fraction * direction[axis]!) ** 2, 0)
}

export function localizedLoadRegion(
  mesh: PartMesh,
  target: LocalizedTarget,
): { mask: Uint8Array; segments: Float32Array; fallback: boolean } {
  if (target.type === 'vertex' && target.ids.length > 1) {
    const mask = new Uint8Array(mesh.indices.length / 3)
    const segments: number[] = []
    let fallback = false
    for (const id of target.ids) {
      const region = localizedLoadRegion(mesh, { ...target, ids: [id] })
      for (let triangle = 0; triangle < mask.length; triangle++)
        mask[triangle] = Math.max(mask[triangle]!, region.mask[triangle]!)
      segments.push(...region.segments)
      fallback ||= region.fallback
    }
    return { mask, segments: new Float32Array(segments), fallback }
  }
  const targetIds = new Set(target.ids)
  const targetPoints = new Set<string>()
  const segments: number[] = []
  const addSegment = (a: number, b: number) => {
    segments.push(
      ...mesh.edgePositions.subarray(a, a + 3),
      ...mesh.edgePositions.subarray(b, b + 3),
    )
    targetPoints.add(pointKey(mesh.edgePositions, a))
    targetPoints.add(pointKey(mesh.edgePositions, b))
  }
  if (target.type === 'edge') {
    for (let offset = 0; offset + 5 < mesh.edgePositions.length; offset += 6)
      if (targetIds.has(mesh.edgeIds[offset / 3]!)) addSegment(offset, offset + 3)
  } else {
    for (const id of targetIds) {
      const offset = id * 3
      if (offset + 2 >= mesh.vertexPositions.length) continue
      for (let axis = 0; axis < 3; axis++) segments.push(mesh.vertexPositions[offset + axis]!)
      for (let axis = 0; axis < 3; axis++) segments.push(mesh.vertexPositions[offset + axis]!)
      targetPoints.add(pointKey(mesh.vertexPositions, offset))
    }
  }

  const triangleCount = mesh.indices.length / 3
  const mask = new Uint8Array(triangleCount)
  if (!segments.length || !(target.radius > 0))
    return { mask, segments: new Float32Array(), fallback: false }
  const radiusSquared = target.radius * target.radius
  const inside = (point: number[]) => {
    for (let segment = 0; segment < segments.length; segment += 6)
      if (
        distanceSquared(
          point,
          segments.slice(segment, segment + 3),
          segments.slice(segment + 3, segment + 6),
        ) <= radiusSquared
      )
        return true
    return false
  }

  const { adjacency, pointKeys } = topology(mesh)
  const eligible = new Uint8Array(triangleCount)
  const seeds = new Uint8Array(triangleCount)
  for (let triangle = 0; triangle < triangleCount; triangle++) {
    const vertices = [0, 1, 2].map((local) => mesh.indices[triangle * 3 + local]!)
    const offsets = vertices.map((vertex) => vertex * 3)
    if (vertices.some((vertex) => targetPoints.has(pointKeys[vertex]!))) seeds[triangle] = 1
    eligible[triangle] = SAMPLES.some(([u, v]) => {
      const point = [0, 1, 2].map(
        (axis) =>
          mesh.positions[offsets[0]! + axis]! +
          u * (mesh.positions[offsets[1]! + axis]! - mesh.positions[offsets[0]! + axis]!) +
          v * (mesh.positions[offsets[2]! + axis]! - mesh.positions[offsets[0]! + axis]!),
      )
      return inside(point)
    })
      ? 1
      : 0
  }

  const visited = new Uint8Array(triangleCount)
  const queue: number[] = []
  for (let triangle = 0; triangle < triangleCount; triangle++)
    if (seeds[triangle]) {
      visited[triangle] = 1
      queue.push(triangle)
    }
  for (let head = 0; head < queue.length; head++) {
    const triangle = queue[head]!
    if (eligible[triangle]) mask[triangle] = 1
    for (const next of adjacency[triangle]!)
      if (eligible[next] && !visited[next]) {
        visited[next] = 1
        queue.push(next)
      }
  }
  let fallback = true
  for (const active of mask)
    if (active) {
      fallback = false
      break
    }
  if (fallback)
    for (let triangle = 0; triangle < triangleCount; triangle++)
      if (seeds[triangle]) mask[triangle] = 2
  return { mask, segments: new Float32Array(segments), fallback }
}
