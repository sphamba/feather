import { faceAreas, type PartMesh } from '@/model/mesh'
import { usageToPart, type Rotation } from '@/model/orientation'
import type { Load, Support, SupportTarget, Unit } from '@/stores/project'
import { localizedLoadRegion, rayHit, regionSamples, surfaceNormal } from './load-region'

export const UNITS = { mm: 1, cm: 10, m: 1000, inch: 25.4 }
/** The layer height in mm of the layer lines that the view shows. */
export const LAYER_HEIGHT = 0.2

export function loadResultant(
  load: Load,
  mesh: PartMesh | null,
  rotation: Rotation,
  unit: Unit,
): [number, number, number] {
  if (load.kind === 'force')
    return usageToPart(
      load.vector.map((value) => value * (load.unit === 'kg' ? 9.81 : 1)) as [
        number,
        number,
        number,
      ],
      rotation,
    )

  const vector: [number, number, number] = [0, 0, 0]
  if (mesh && load.kind === 'pressure') {
    const areas = faceAreas(mesh)
    const pressure =
      load.value *
      (load.unit === 'kPa' ? 0.001 : 1) *
      (load.sense === 'push' ? -1 : 1) *
      UNITS[unit] ** 2
    for (const id of load.target.ids) {
      const face = areas[id]
      if (!face) continue
      for (let i = 0; i < 3; i++) vector[i] = vector[i]! + face.vector[i]! * pressure
    }
  }
  return vector
}

const ARROW_CAP = 16
const arrowSampleCache = new WeakMap<PartMesh, Map<string, ReturnType<typeof regionSamples>>>()

function targetSamples(
  { type, ids }: SupportTarget,
  radius: number | undefined,
  clip: boolean,
  mesh: PartMesh,
  spacing: number,
) {
  if (type !== 'face' && !(radius && Number.isFinite(radius)))
    return { samples: [], area: 0, normal: [0, 0, 0] }
  let cache = arrowSampleCache.get(mesh)
  if (!cache) arrowSampleCache.set(mesh, (cache = new Map()))
  const key = `${type}:${ids.join(',')}:${radius}:${clip}:${spacing}`
  const cached = cache.get(key)
  if (cached) return cached
  let triangles: number[]
  let region: { segments: Float32Array; radius: number } | undefined
  if (type === 'face') {
    const targetIds = new Set(ids)
    triangles = [...mesh.triangleFace.keys()].filter((t) => targetIds.has(mesh.triangleFace[t]!))
  } else {
    const { mask, segments } = localizedLoadRegion(mesh, { type, ids, radius: radius!, clip })
    triangles = [...mask.keys()].filter((t) => mask[t])
    region = { segments, radius: radius! }
  }
  const result = regionSamples(mesh, triangles, spacing, ARROW_CAP, region)
  cache.set(key, result)
  return result
}

type Arrow = {
  sample: { position: number[]; normal: number[] }
  direction: Vector
  magnitude: number
  inward: boolean
}

/** Arrow length is proportional to the magnitude, 0.4 × `radius` at `max`. An arrow starts off the surface and, with `clip`, stops before it enters the part. */
function arrowLines(
  raw: Arrow[],
  mesh: PartMesh,
  radius: number,
  max = raw.reduce(
    (peak, arrow) => (Number.isFinite(arrow.magnitude) ? Math.max(peak, arrow.magnitude) : peak),
    0,
  ),
  clip = true,
) {
  const lines: number[] = []
  if (max === 0) return lines
  for (const { sample, direction, magnitude, inward } of raw) {
    if (!Number.isFinite(magnitude) || magnitude <= 0) continue
    const full = (radius * 0.4 * magnitude) / max
    const surface = sample.position.map((value, axis) => value + sample.normal[axis]! * full * 0.01)
    const free = direction.map((n) => (inward ? -n : n))
    const hit = clip && rayHit(mesh.positions, mesh.indices, surface, free)
    const length = Math.min(
      full,
      hit ? Math.hypot(...hit.map((value, axis) => value - surface[axis]!)) * 0.9 : full,
    )
    if (length < full * 0.05) continue
    const tail = inward ? surface.map((value, axis) => value - direction[axis]! * length) : surface
    lines.push(...tail, ...tail.map((value, axis) => value + direction[axis]! * length))
  }
  return lines
}

export function loadArrows(
  loads: Load[],
  mesh: PartMesh,
  rotation: Rotation,
  unit: Unit,
  radius: number,
): Float32Array {
  const raw: Arrow[] = []
  for (const load of loads) {
    if (load.kind === 'displacement') continue
    const { samples: selected, area } = targetSamples(
      load.target,
      load.kind === 'force' && load.target.type !== 'face' ? load.radius : undefined,
      false,
      mesh,
      radius * 0.05,
    )
    if (load.kind === 'force') {
      const resultant = loadResultant(load, null, rotation, unit)
      const magnitude = Math.hypot(...resultant)
      if (!Number.isFinite(magnitude) || magnitude === 0 || area === 0) continue
      const direction = resultant.map((n) => n / magnitude) as Vector
      for (const sample of selected)
        raw.push({
          sample,
          direction,
          magnitude: magnitude / area,
          inward: direction.reduce((dot, n, axis) => dot + n * sample.normal[axis]!, 0) < -0.05,
        })
    } else {
      const pressure = load.value * (load.unit === 'kPa' ? 0.001 : 1) * UNITS[unit] ** 2
      for (const sample of selected)
        raw.push({
          sample,
          direction: sample.normal.map((n) => (load.sense === 'push' ? -n : n)) as Vector,
          magnitude: Math.abs(pressure),
          inward: load.sense === 'push',
        })
    }
  }
  return new Float32Array(arrowLines(raw, mesh, radius))
}

/**
 * One arrow for each reaction of a fixed, resting or displacement item, at the point of its region
 * nearest to the region center. `reactions` are in the usage frame. The reactions and the load
 * totals of `items` have one N scale: the largest gets 0.4 × `radius`.
 */
export function reactionArrows(
  reactions: { id: number; force: number[] }[],
  items: (Support | Load)[],
  mesh: PartMesh,
  rotation: Rotation,
  unit: Unit,
  radius: number,
) {
  const peak = Math.max(
    ...reactions.map(({ force }) => Math.hypot(...force)),
    ...items.map((item) =>
      item.kind === 'force' || item.kind === 'pressure'
        ? Math.hypot(...loadResultant(item, mesh, rotation, unit))
        : 0,
    ),
  )
  const targets = reactions.flatMap((reaction) => {
    const item = items.find(({ id }) => id === reaction.id)
    if (!item || item.kind === 'contact' || item.kind === 'pressure' || item.kind === 'force')
      return []
    const clip = item.kind === 'rests' || item.kind === 'lift'
    return [{ target: item.target, radius: item.radius, clip, tag: reaction }]
  })
  if (!targets.length) return []
  const samples = glyphSamples(targets, mesh, radius)
  return targets.flatMap(({ tag: { id, force } }) => {
    const own = samples.filter(({ tag }) => tag.id === id)
    const center = [0, 1, 2].map(
      (axis) => own.reduce((sum, { position }) => sum + position[axis]!, 0) / own.length,
    )
    const distance = (position: Vector) =>
      Math.hypot(...position.map((value, axis) => value - center[axis]!))
    const sample = own.reduce<(typeof own)[number] | undefined>(
      (best, next) => (best && distance(best.position) <= distance(next.position) ? best : next),
      undefined,
    )
    if (!sample) return []
    const vector = usageToPart(force as Vector, rotation)
    const magnitude = Math.hypot(...vector)
    const direction = vector.map((value) => value / magnitude) as Vector
    const inward = direction.reduce((dot, n, axis) => dot + n * sample.normal[axis]!, 0) < -0.05
    const line = arrowLines([{ sample, direction, magnitude, inward }], mesh, radius, peak, false)
    return [{ id, point: sample.position, force: force as Vector, line }]
  })
}

type Vector = [number, number, number]

const positionAt = (positions: Float32Array, offset: number): Vector => [
  positions[offset]!,
  positions[offset + 1]!,
  positions[offset + 2]!,
]

const unit = (vector: Vector): Vector => {
  const length = Math.hypot(...vector)
  return length > 0 ? (vector.map((value) => value / length) as Vector) : [0, 0, 1]
}

function glyphSamples<T>(
  items: { target: SupportTarget; radius?: number; clip: boolean; tag: T }[],
  mesh: PartMesh,
  radius: number,
) {
  const normals = new Map<string, Vector>()
  for (let offset = 0; offset + 2 < mesh.positions.length; offset += 3) {
    const key = positionAt(mesh.positions, offset).join(',')
    const normal = positionAt(mesh.normals, offset)
    const sum = normals.get(key) ?? [0, 0, 0]
    for (let axis = 0; axis < 3; axis++) sum[axis] = sum[axis]! + normal[axis]!
    normals.set(key, sum)
  }
  const normalAt = (position: Vector): Vector => unit(normals.get(position.join(',')) ?? [0, 0, 1])
  const samples: { position: Vector; normal: Vector; tag: T }[] = []
  for (const support of items) {
    const ids = new Set(support.target.ids)
    const zone =
      support.target.type === 'face' || support.radius! > 0
        ? targetSamples(support.target, support.radius, support.clip, mesh, radius * 0.05).samples
        : []
    if (zone.length) {
      for (const { position, normal } of zone)
        samples.push({ position: position as Vector, normal: normal as Vector, tag: support.tag })
    } else if (support.target.type === 'vertex') {
      for (const id of ids) {
        if ((id + 1) * 3 > mesh.vertexPositions.length) continue
        const position = positionAt(mesh.vertexPositions, id * 3)
        const normal = normals.has(position.join(','))
          ? normalAt(position)
          : (surfaceNormal(mesh, position) as Vector)
        samples.push({ position, normal, tag: support.tag })
      }
    } else {
      for (const id of ids) {
        const edges: { a: Vector; b: Vector; length: number }[] = []
        for (let offset = 0; offset + 5 < mesh.edgePositions.length; offset += 6) {
          if (mesh.edgeIds[offset / 3] !== id) continue
          const a = positionAt(mesh.edgePositions, offset)
          const b = positionAt(mesh.edgePositions, offset + 3)
          const length = Math.hypot(...a.map((value, axis) => b[axis]! - value))
          edges.push({ a, b, length })
        }
        const total = edges.reduce((sum, edge) => sum + edge.length, 0)
        const count = Math.min(ARROW_CAP, Math.max(1, Math.floor(total / (radius * 0.05))))
        for (let k = 0; k < count; k++) {
          let distance = ((k + 0.5) * total) / count
          for (const edge of edges) {
            if (distance > edge.length) {
              distance -= edge.length
              continue
            }
            const fraction = edge.length > 0 ? distance / edge.length : 0
            const position = edge.a.map(
              (value, axis) => value + fraction * (edge.b[axis]! - value),
            ) as Vector
            const normalA = normalAt(edge.a)
            const normalB = normalAt(edge.b)
            const normal = normalA.map((value, axis) => value + normalB[axis]!) as Vector
            samples.push({ position, normal: unit(normal), tag: support.tag })
            break
          }
        }
      }
    }
  }
  return samples
}

export function supportGlyphs(supports: Support[], mesh: PartMesh, radius: number): Float32Array {
  const samples = glyphSamples(
    supports
      .filter((support) => support.kind !== 'contact')
      .map(({ target, radius, kind }) => ({ target, radius, clip: kind !== 'fixed', tag: kind })),
    mesh,
    radius,
  )
  const segments: number[] = []
  const line = (a: Vector, b: Vector) => segments.push(...a, ...b)
  const length = radius * 0.16
  for (const { position, normal, tag: kind } of samples) {
    const reference: Vector = Math.abs(normal[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]
    const projection = reference.reduce((sum, value, axis) => sum + value * normal[axis]!, 0)
    const tangent = unit(
      reference.map((value, axis) => value - projection * normal[axis]!) as Vector,
    )
    const point = (x: number, z: number): Vector =>
      position.map((value, axis) => value + tangent[axis]! * x + normal[axis]! * z) as Vector
    if (kind === 'lift') {
      for (let k = 0; k < 12; k++) {
        const a = (k * Math.PI) / 12
        const b = ((k + 1) * Math.PI) / 12
        line(
          point(0.25 * Math.cos(a) * length, (0.25 - 0.25 * Math.sin(a)) * length),
          point(0.25 * Math.cos(b) * length, (0.25 - 0.25 * Math.sin(b)) * length),
        )
      }
      line(point(-length * 0.25, length * 0.25), point(length * 0.25, length * 0.25))
      for (const x of [-0.15, 0.05, 0.25])
        line(point(x * length, length * 0.25), point((x - 0.1) * length, length * 0.4))
      continue
    }
    const tip = point(0, 0)
    const left = point(-length * 0.2, length * 0.4)
    const right = point(length * 0.2, length * 0.4)
    line(tip, left)
    line(tip, right)
    line(left, right)
    if (kind === 'fixed') {
      for (const x of [-0.1, 0.05, 0.2])
        line(point(x * length, length * 0.4), point((x - 0.1) * length, length * 0.55))
      continue
    }
    for (const center of [-0.1, 0.1]) {
      for (let k = 0; k < 8; k++) {
        const a = (k * Math.PI) / 4
        const b = ((k + 1) * Math.PI) / 4
        line(
          point((center + 0.1 * Math.cos(a)) * length, (0.5 + 0.1 * Math.sin(a)) * length),
          point((center + 0.1 * Math.cos(b)) * length, (0.5 + 0.1 * Math.sin(b)) * length),
        )
      }
    }
  }
  return new Float32Array(segments)
}

const cross = (a: Vector, b: Vector): Vector => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
]

/**
 * One arrow for each sample, from the sample to the sample moved by the set displacement at true
 * scale in the part frame. A square at the tail marks fixed other directions.
 */
export function displacementArrows(
  loads: Load[],
  mesh: PartMesh,
  rotation: Rotation,
  partUnit: Unit,
  radius: number,
): { arrows: Float32Array; marks: Float32Array } {
  const arrows: number[] = []
  const marks: number[] = []
  for (const load of loads) {
    if (load.kind !== 'displacement') continue
    const move = usageToPart(load.vector, rotation).map(
      (value) => value / UNITS[partUnit],
    ) as Vector
    const length = Math.hypot(...move)
    if (!(length > 0 && Number.isFinite(length))) continue
    const direction = unit(move)
    const mark = Math.min(length * 0.2, radius * 0.08)
    const target = [{ target: load.target, radius: load.radius, clip: false, tag: 0 }]
    for (const { position: tail, normal } of glyphSamples(target, mesh, radius)) {
      arrows.push(...tail, ...tail.map((value, axis) => value + move[axis]!))
      if (load.others !== 'fixed') continue
      const across = cross(direction, normal)
      const side = (
        Math.hypot(...across) > 0.1
          ? unit(across)
          : unit(cross(direction, Math.abs(direction[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]))
      ).map((value) => value * mark * 0.5)
      const point = (a: number, s: number) =>
        tail.map((value, axis) => value + direction[axis]! * mark * a + side[axis]! * s)
      const corners = [point(0, -1), point(0, 1), point(1, 1), point(1, -1)]
      corners.forEach((corner, k) => marks.push(...corner, ...corners[(k + 1) % 4]!))
    }
  }
  return { arrows: new Float32Array(arrows), marks: new Float32Array(marks) }
}

/**
 * The target of each displacement item, moved by the set displacement at true scale in the part
 * frame: face triangles with their boundary lines, edge lines and vertex points.
 */
export function displacementGhosts(
  loads: Load[],
  mesh: PartMesh,
  rotation: Rotation,
  partUnit: Unit,
) {
  const fill: number[] = []
  const lines: number[] = []
  const points: number[] = []
  for (const load of loads) {
    if (load.kind !== 'displacement') continue
    const move = usageToPart(load.vector, rotation).map((value) => value / UNITS[partUnit])
    if (!move.some((value) => value !== 0) || !move.every(Number.isFinite)) continue
    const moved = (array: Float32Array, offset: number) =>
      move.map((value, axis) => array[offset + axis]! + value)
    const ids = new Set(load.target.ids)
    if (load.target.type === 'face') {
      const boundary = new Map<string, number[] | null>()
      mesh.triangleFace.forEach((face, triangle) => {
        if (!ids.has(face)) return
        const corners = [0, 1, 2].map((k) =>
          moved(mesh.positions, mesh.indices[triangle * 3 + k]! * 3),
        )
        corners.forEach((a, k) => {
          const b = corners[(k + 1) % 3]!
          fill.push(...a)
          const [from, to] = [a.join(), b.join()]
          const key = from < to ? `${from}|${to}` : `${to}|${from}`
          boundary.set(key, boundary.has(key) ? null : [...a, ...b])
        })
      })
      for (const line of boundary.values()) if (line) lines.push(...line)
    } else if (load.target.type === 'edge') {
      for (let offset = 0; offset + 5 < mesh.edgePositions.length; offset += 6)
        if (ids.has(mesh.edgeIds[offset / 3]!))
          lines.push(...moved(mesh.edgePositions, offset), ...moved(mesh.edgePositions, offset + 3))
    } else
      for (const id of ids)
        if ((id + 1) * 3 <= mesh.vertexPositions.length)
          points.push(...moved(mesh.vertexPositions, id * 3))
  }
  return {
    fill: new Float32Array(fill),
    lines: new Float32Array(lines),
    points: new Float32Array(points),
  }
}
