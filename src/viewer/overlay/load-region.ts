import type { PartMesh } from '@/model/mesh'
import type { SupportTarget } from '@/stores/project'

type LocalizedTarget = SupportTarget & { type: 'edge' | 'vertex'; radius: number; clip?: boolean }
type Vector = number[]

const adjacencyCache = new WeakMap<PartMesh, number[][]>()

const pointKey = (positions: Float32Array, offset: number) =>
  `${positions[offset]},${positions[offset + 1]},${positions[offset + 2]}`
const sub = (a: Vector, b: Vector) => a.map((value, axis) => value - b[axis]!)
const dot = (a: Vector, b: Vector) => a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!
const lerp = (a: Vector, b: Vector, t: number) =>
  a.map((value, axis) => value + t * (b[axis]! - value))
const cross = (a: Vector, b: Vector) => [
  a[1]! * b[2]! - a[2]! * b[1]!,
  a[2]! * b[0]! - a[0]! * b[2]!,
  a[0]! * b[1]! - a[1]! * b[0]!,
]

function adjacency(mesh: PartMesh): number[][] {
  const cached = adjacencyCache.get(mesh)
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
  const result = Array.from({ length: mesh.indices.length / 3 }, () => [] as number[])
  for (const incident of edges.values())
    for (const a of incident) for (const b of incident) if (a !== b) result[a]!.push(b)
  adjacencyCache.set(mesh, result)
  return result
}

function corners(mesh: PartMesh, triangle: number): Vector[] {
  return [0, 1, 2].map((local) => {
    const offset = mesh.indices[triangle * 3 + local]! * 3
    return [mesh.positions[offset]!, mesh.positions[offset + 1]!, mesh.positions[offset + 2]!]
  })
}

function distanceSquared(point: Vector, a: Vector, b: Vector) {
  const [dx, dy, dz] = [b[0]! - a[0]!, b[1]! - a[1]!, b[2]! - a[2]!]
  const [ox, oy, oz] = [point[0]! - a[0]!, point[1]! - a[1]!, point[2]! - a[2]!]
  const lengthSquared = dx * dx + dy * dy + dz * dz
  const t = lengthSquared
    ? Math.max(0, Math.min(1, (dx * ox + dy * oy + dz * oz) / lengthSquared))
    : 0
  return (ox - t * dx) ** 2 + (oy - t * dy) ** 2 + (oz - t * dz) ** 2
}

/** Closest point on a triangle (Ericson, Real-Time Collision Detection, section 5.1.5). */
function closestOnTriangle(p: Vector, a: Vector, b: Vector, c: Vector): Vector {
  const ab = sub(b, a)
  const ac = sub(c, a)
  const ap = sub(p, a)
  const d1 = dot(ab, ap)
  const d2 = dot(ac, ap)
  if (d1 <= 0 && d2 <= 0) return a
  const bp = sub(p, b)
  const d3 = dot(ab, bp)
  const d4 = dot(ac, bp)
  if (d3 >= 0 && d4 <= d3) return b
  const vc = d1 * d4 - d3 * d2
  if (vc <= 0 && d1 >= 0 && d3 <= 0) return lerp(a, b, d1 / (d1 - d3))
  const cp = sub(p, c)
  const d5 = dot(ab, cp)
  const d6 = dot(ac, cp)
  if (d6 >= 0 && d5 <= d6) return c
  const vb = d5 * d2 - d1 * d6
  if (vb <= 0 && d2 >= 0 && d6 <= 0) return lerp(a, c, d2 / (d2 - d6))
  const va = d3 * d6 - d5 * d4
  if (va <= 0 && d4 - d3 >= 0 && d5 - d6 >= 0) return lerp(b, c, (d4 - d3) / (d4 - d3 + (d5 - d6)))
  const total = va + vb + vc
  if (!total) return a
  return a.map((value, axis) => value + (ab[axis]! * vb + ac[axis]! * vc) / total)
}

/** Closest distance of two segments (Ericson, Real-Time Collision Detection, section 5.1.9). */
function segmentsDistanceSquared(p1: Vector, q1: Vector, p2: Vector, q2: Vector) {
  const d1 = sub(q1, p1)
  const d2 = sub(q2, p2)
  const r = sub(p1, p2)
  const [a, e, f] = [dot(d1, d1), dot(d2, d2), dot(d2, r)]
  const clamp = (value: number) => Math.max(0, Math.min(1, value))
  let s = 0
  let t = 0
  if (a && e) {
    const [b, c] = [dot(d1, d2), dot(d1, r)]
    const denominator = a * e - b * b
    s = denominator ? clamp((b * f - c * e) / denominator) : 0
    t = (b * s + f) / e
    if (t < 0 || t > 1) {
      t = clamp(t)
      s = clamp((t * b - c) / a)
    }
  } else if (a) s = clamp(-dot(d1, r) / a)
  else if (e) t = clamp(f / e)
  const offset = sub(lerp(p1, q1, s), lerp(p2, q2, t))
  return dot(offset, offset)
}

/** Exact for segments that do not pierce the triangle, which surface targets cannot do. */
function triangleDistanceSquared(points: Vector[], a: Vector, b: Vector) {
  const [p, q, r] = points as [Vector, Vector, Vector]
  return Math.min(
    ...[a, b].map((end) => {
      const offset = sub(end, closestOnTriangle(end, p, q, r))
      return dot(offset, offset)
    }),
    segmentsDistanceSquared(a, b, p, q),
    segmentsDistanceSquared(a, b, q, r),
    segmentsDistanceSquared(a, b, r, p),
  )
}

function segmentPairs(segments: ArrayLike<number>): [Vector, Vector][] {
  const pairs: [Vector, Vector][] = []
  for (let offset = 0; offset + 5 < segments.length; offset += 6)
    pairs.push([
      [segments[offset]!, segments[offset + 1]!, segments[offset + 2]!],
      [segments[offset + 3]!, segments[offset + 4]!, segments[offset + 5]!],
    ])
  return pairs
}

type Region = { mask: Uint8Array; segments: Float32Array }
const regionCache = new WeakMap<PartMesh, Map<string, Region>>()

/** Cached per mesh. Callers must not change the returned arrays. */
export function localizedLoadRegion(mesh: PartMesh, target: LocalizedTarget): Region {
  let cache = regionCache.get(mesh)
  if (!cache) regionCache.set(mesh, (cache = new Map()))
  const key = `${target.type}:${target.ids.join(',')}:${target.radius}:${!!target.clip}`
  let region = cache.get(key)
  if (!region) cache.set(key, (region = computeRegion(mesh, target)))
  return region
}

function computeRegion(mesh: PartMesh, target: LocalizedTarget): Region {
  const triangleCount = mesh.indices.length / 3
  const mask = new Uint8Array(triangleCount)
  if (target.type === 'vertex' && target.ids.length > 1) {
    const segments: number[] = []
    for (const id of target.ids) {
      const region = localizedLoadRegion(mesh, { ...target, ids: [id] })
      region.mask.forEach((value, triangle) => (mask[triangle] ||= value))
      segments.push(...region.segments)
    }
    return { mask, segments: new Float32Array(segments) }
  }
  const targetIds = new Set(target.ids)
  const segments: number[] = []
  if (target.type === 'edge') {
    for (let offset = 0; offset + 5 < mesh.edgePositions.length; offset += 6)
      if (targetIds.has(mesh.edgeIds[offset / 3]!))
        segments.push(...mesh.edgePositions.subarray(offset, offset + 6))
  } else {
    for (const id of targetIds) {
      const point = mesh.vertexPositions.subarray(id * 3, id * 3 + 3)
      if (point.length === 3) segments.push(...point, ...point)
    }
  }
  if (!segments.length || !(target.radius > 0)) return { mask, segments: new Float32Array() }

  const pairs = segmentPairs(segments)
  const radiusSquared = target.radius * target.radius
  const tolerance =
    1e-5 * (1 + segments.reduce((peak, value) => Math.max(peak, Math.abs(value)), 0))
  const near = (points: Vector[], limit: number) => {
    const center = [0, 1, 2].map(
      (axis) => (points[0]![axis]! + points[1]![axis]! + points[2]![axis]!) / 3,
    )
    const reach = Math.sqrt(
      Math.max(...points.map((point) => distanceSquared(point, center, center))),
    )
    return pairs.some(
      ([a, b]) =>
        Math.sqrt(distanceSquared(center, a, b)) <= Math.sqrt(limit) + reach &&
        triangleDistanceSquared(points, a, b) <= limit,
    )
  }
  const eligible = new Uint8Array(triangleCount)
  let queue: number[] = []
  for (let triangle = 0; triangle < triangleCount; triangle++) {
    const points = corners(mesh, triangle)
    if (near(points, tolerance * tolerance)) {
      mask[triangle] = 1
      queue.push(triangle)
    } else if (near(points, radiusSquared)) eligible[triangle] = 1
  }
  if (target.clip && queue.length) {
    const face = mesh.triangleFace[queue[0]!]
    for (let triangle = 0; triangle < triangleCount; triangle++)
      if (mesh.triangleFace[triangle] !== face) mask[triangle] = eligible[triangle] = 0
    queue = queue.filter((triangle) => mask[triangle])
  }

  const neighbours = adjacency(mesh)
  for (let head = 0; head < queue.length; head++)
    for (const next of neighbours[queue[head]!]!)
      if (!mask[next] && eligible[next]) {
        mask[next] = 1
        queue.push(next)
      }
  return { mask, segments: new Float32Array(segments) }
}

/**
 * Spreads at most `cap` points over the triangles, at least `spacing` apart: the triangles are
 * bisected on their longest edge to small leaves, then farthest-point sampling picks the leaves.
 */
export function regionSamples(
  mesh: PartMesh,
  triangles: Iterable<number>,
  spacing: number,
  cap: number,
  region?: { segments: Float32Array; radius: number },
): { samples: { position: Vector; normal: Vector }[]; area: number; normal: Vector } {
  const pairs = region ? segmentPairs(region.segments) : []
  const radius = region?.radius ?? Infinity
  const distance = (point: Vector) => {
    let nearest = Infinity
    for (const [a, b] of pairs) nearest = Math.min(nearest, distanceSquared(point, a, b))
    return region ? Math.sqrt(nearest) : 0
  }
  const positions: number[] = []
  const leaves: { normal: Vector; area: number }[] = []
  const split = (a: Vector, b: Vector, c: Vector, normal: Vector, area: number, depth: number) => {
    const center = [0, 1, 2].map((axis) => (a[axis]! + b[axis]! + c[axis]!) / 3)
    const lengths = [sub(b, a), sub(c, b), sub(a, c)].map((edge) => Math.sqrt(dot(edge, edge)))
    const longest = lengths.indexOf(Math.max(...lengths))
    const near = distance(center)
    if (near > radius + lengths[longest]!) return
    if (lengths[longest]! <= size || depth > 40) {
      if (near <= radius) {
        positions.push(...center)
        leaves.push({ normal, area })
      }
      return
    }
    const [p, q, r] = longest === 0 ? [a, b, c] : longest === 1 ? [b, c, a] : [c, a, b]
    const middle = lerp(p, q, 0.5)
    split(p, middle, r, normal, area / 2, depth + 1)
    split(middle, q, r, normal, area / 2, depth + 1)
  }
  const faces = [...triangles].flatMap((triangle) => {
    const [a, b, c] = corners(mesh, triangle)
    const normal = cross(sub(b!, a!), sub(c!, a!))
    const twiceArea = Math.sqrt(dot(normal, normal))
    return twiceArea > 0
      ? [{ a: a!, b: b!, c: c!, normal: normal.map((value) => value / twiceArea), twiceArea }]
      : []
  })
  const total = Math.min(
    faces.reduce((sum, { twiceArea }) => sum + twiceArea / 2, 0),
    Math.PI * radius ** 2,
  )
  // Leaves of 1/8 of the gap between `cap` samples place the samples well enough, and keep the leaf
  // count bounded when the spacing goes to zero.
  const size = Math.min(radius, Math.max(spacing, Math.sqrt(total / cap) / 8))
  for (const { a, b, c, normal, twiceArea } of faces) split(a, b, c, normal, twiceArea / 2, 0)
  const area = leaves.reduce((sum, leaf) => sum + leaf.area, 0)
  const normal = [0, 1, 2].map((axis) =>
    leaves.reduce((sum, leaf) => sum + leaf.area * leaf.normal[axis]!, 0),
  ) as Vector
  if (!leaves.length || !(area > 0)) return { samples: [], area: 0, normal }

  const centroid = [0, 1, 2].map(
    (axis) =>
      leaves.reduce((sum, leaf, index) => sum + leaf.area * positions[index * 3 + axis]!, 0) / area,
  )
  const gap = (index: number, point: ArrayLike<number>) =>
    (positions[index * 3]! - point[0]!) ** 2 +
    (positions[index * 3 + 1]! - point[1]!) ** 2 +
    (positions[index * 3 + 2]! - point[2]!) ** 2
  let next = 0
  for (let index = 1; index < leaves.length; index++)
    if (gap(index, centroid) < gap(next, centroid)) next = index
  const nearest = new Float64Array(leaves.length).fill(Infinity)
  const samples: { position: Vector; normal: Vector }[] = []
  while (samples.length < cap) {
    const position = positions.slice(next * 3, next * 3 + 3)
    samples.push({ position, normal: leaves[next]!.normal })
    let farthest = 0
    for (let index = 0; index < leaves.length; index++) {
      nearest[index] = Math.min(nearest[index]!, gap(index, position))
      if (nearest[index]! > nearest[farthest]!) farthest = index
    }
    if (nearest[farthest]! < spacing * spacing) break
    next = farthest
  }
  return { samples, area, normal }
}

/** Returns the nearest point where the ray hits a triangle, by the Moller-Trumbore test. */
export function rayHit(
  positions: ArrayLike<number>,
  indices: ArrayLike<number>,
  origin: number[],
  direction: number[],
): number[] | null {
  const cross = (a: number[], b: number[]) => [
    a[1]! * b[2]! - a[2]! * b[1]!,
    a[2]! * b[0]! - a[0]! * b[2]!,
    a[0]! * b[1]! - a[1]! * b[0]!,
  ]
  const dot = (a: number[], b: number[]) => a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!
  const corner = (index: number) => [0, 1, 2].map((axis) => positions[index * 3 + axis]!)
  let nearest = Infinity
  for (let triangle = 0; triangle + 2 < indices.length; triangle += 3) {
    const a = corner(indices[triangle]!)
    const ab = corner(indices[triangle + 1]!).map((value, axis) => value - a[axis]!)
    const ac = corner(indices[triangle + 2]!).map((value, axis) => value - a[axis]!)
    const p = cross(direction, ac)
    const determinant = dot(ab, p)
    if (Math.abs(determinant) < 1e-20) continue
    const offset = origin.map((value, axis) => value - a[axis]!)
    const u = dot(offset, p) / determinant
    if (u < 0 || u > 1) continue
    const q = cross(offset, ab)
    const v = dot(direction, q) / determinant
    if (v < 0 || u + v > 1) continue
    const t = dot(ac, q) / determinant
    if (t > 0 && t < nearest) nearest = t
  }
  return Number.isFinite(nearest)
    ? origin.map((value, axis) => value + nearest * direction[axis]!)
    : null
}

export function surfaceNormal(mesh: PartMesh, position: Vector): Vector {
  const corner = (data: Float32Array, index: number) =>
    [0, 1, 2].map((axis) => data[index * 3 + axis]!)
  let normal = [0, 0, 1]
  let nearest = Infinity
  for (let triangle = 0; triangle + 2 < mesh.indices.length; triangle += 3) {
    const ids = [0, 1, 2].map((local) => mesh.indices[triangle + local]!)
    const [a, b, c] = ids.map((id) => corner(mesh.positions, id)) as [Vector, Vector, Vector]
    const ab = sub(b, a)
    const ac = sub(c, a)
    const ap = sub(position, a)
    const n = cross(ab, ac)
    const area = dot(n, n)
    if (area === 0) continue
    const u = dot(cross(ap, ac), n) / area
    const v = dot(cross(ab, ap), n) / area
    const distance = Math.abs(dot(ap, n)) / Math.sqrt(area)
    if (u < -1e-6 || v < -1e-6 || u + v > 1 + 1e-6 || distance >= nearest) continue
    nearest = distance
    const weights = [1 - u - v, u, v]
    normal = [0, 1, 2].map((axis) =>
      ids.reduce((sum, id, local) => sum + weights[local]! * mesh.normals[id * 3 + axis]!, 0),
    )
  }
  const length = Math.hypot(...normal)
  return length > 0 ? normal.map((value) => value / length) : [0, 0, 1]
}

export function nearestSurfacePoint(mesh: PartMesh, position: Vector): Vector {
  const corner = (index: number) => [0, 1, 2].map((axis) => mesh.positions[index * 3 + axis]!)
  let best = position
  let nearest = Infinity
  for (let triangle = 0; triangle + 2 < mesh.indices.length; triangle += 3) {
    const [a, b, c] = [0, 1, 2].map((local) => corner(mesh.indices[triangle + local]!))
    const q = closestOnTriangle(position, a!, b!, c!)
    const distance = dot(sub(q, position), sub(q, position))
    if (distance < nearest) [nearest, best] = [distance, q]
  }
  return best
}
