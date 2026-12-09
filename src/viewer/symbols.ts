import { faceAreas, type PartMesh } from '@/mesh'
import { usageToPart, type Rotation } from '@/orientation'
import type { Load, Support, SupportTarget, Unit } from '@/stores/project'
import { localizedLoadRegion, rayHit, regionSamples, surfaceNormal } from './load-region'

export const UNITS = { mm: 1, cm: 10, m: 1000, inch: 25.4 }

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

export function loadArrows(
  loads: Load[],
  mesh: PartMesh,
  rotation: Rotation,
  unit: Unit,
  radius: number,
): Float32Array {
  const raw: {
    sample: { position: number[]; normal: number[] }
    direction: Vector
    magnitude: number
    inward: boolean
  }[] = []
  for (const load of loads) {
    if (load.kind === 'displacement') continue
    const {
      samples: selected,
      area,
      normal,
    } = targetSamples(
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
      const inward = direction.reduce((dot, n, axis) => dot + n * normal[axis]!, 0) <= area * 0.1
      for (const sample of selected)
        raw.push({ sample, direction, magnitude: magnitude / area, inward })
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

  const max = raw.reduce(
    (peak, arrow) => (Number.isFinite(arrow.magnitude) ? Math.max(peak, arrow.magnitude) : peak),
    0,
  )
  if (max === 0) return new Float32Array()
  const arrows: number[] = []
  for (const { sample, direction, magnitude, inward } of raw) {
    if (!Number.isFinite(magnitude) || magnitude <= 0) continue
    const full = (radius * 0.4 * magnitude) / max
    const surface = sample.position.map((value, axis) => value + sample.normal[axis]! * full * 0.01)
    const free = direction.map((n) => (inward ? -n : n))
    const hit = rayHit(mesh.positions, mesh.indices, surface, free)
    const length = Math.min(
      full,
      hit ? Math.hypot(...hit.map((value, axis) => value - surface[axis]!)) * 0.9 : full,
    )
    if (length < full * 0.05) continue
    const tail = inward ? surface.map((value, axis) => value - direction[axis]! * length) : surface
    arrows.push(...tail, ...tail.map((value, axis) => value + direction[axis]! * length))
  }
  return new Float32Array(arrows)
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

/** An open double head marks a set displacement. A square at the tail marks fixed other directions. */
export function displacementGlyphs(
  loads: Load[],
  mesh: PartMesh,
  rotation: Rotation,
  radius: number,
): Float32Array {
  const segments: number[] = []
  const length = radius * 0.2
  for (const load of loads) {
    if (load.kind !== 'displacement' || !load.vector.some((value) => value !== 0)) continue
    const direction = unit(usageToPart(load.vector, rotation))
    const reference: Vector = Math.abs(direction[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]
    const projection = reference.reduce((sum, value, axis) => sum + value * direction[axis]!, 0)
    const side = unit(
      reference.map((value, axis) => value - projection * direction[axis]!) as Vector,
    )
    const target = [{ target: load.target, radius: load.radius, clip: false, tag: 0 }]
    for (const { position, normal } of glyphSamples(target, mesh, radius)) {
      const outward = direction.reduce((dot, value, axis) => dot + value * normal[axis]!, 0) >= 0
      const point = (along: number, across: number): Vector =>
        position.map(
          (value, axis) =>
            value +
            direction[axis]! * (along - (outward ? 0 : 1)) * length +
            side[axis]! * across * length,
        ) as Vector
      const line = (a: Vector, b: Vector) => segments.push(...a, ...b)
      line(point(0, 0), point(1, 0))
      for (const at of [1, 0.8]) {
        line(point(at - 0.15, 0.12), point(at, 0))
        line(point(at - 0.15, -0.12), point(at, 0))
      }
      if (load.others === 'fixed') {
        line(point(0, -0.1), point(0, 0.1))
        line(point(0, 0.1), point(0.2, 0.1))
        line(point(0.2, 0.1), point(0.2, -0.1))
        line(point(0.2, -0.1), point(0, -0.1))
      }
    }
  }
  return new Float32Array(segments)
}
