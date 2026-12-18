import type { PartMesh } from './mesh'
import { identityRotation, partToUsage, type Rotation } from './orientation'
import { localizedLoadRegion, surfaceNormal } from '@/viewer/overlay/load-region'

export type Vector3 = [number, number, number]

export interface RigidMesh {
  positions: ArrayLike<number>
  normals: ArrayLike<number>
  faceIds: ArrayLike<number>
  edgePositions: ArrayLike<number>
  edgeIds: ArrayLike<number>
  vertexPositions: ArrayLike<number>
  indices?: ArrayLike<number>
  triangleFace?: ArrayLike<number>
}

export interface RigidSupport {
  kind: 'fixed' | 'rests' | 'lift' | 'contact'
  target: { type: 'face' | 'edge' | 'vertex'; ids: number[] }
  radius?: number
  /** The held directions of a fixed support, all 3 axes if not set. */
  directions?: Vector3[]
}

export interface RigidBodyResult {
  held: boolean
  eigenvalues: number[]
  eigenvectors: number[][]
  /** Point that the rotation part of each eigenvector turns around. */
  center: Vector3
  message: string
}

const DIRECTIONS: Vector3[] = [
  [1, 0, 0],
  [0, 1, 0],
  [0, 0, 1],
]

function point(values: ArrayLike<number>, offset: number): Vector3 | null {
  const p = [values[offset], values[offset + 1], values[offset + 2]]
  return p.every(Number.isFinite) ? (p as Vector3) : null
}

const regionCache = new WeakMap<object, Map<string, number[]>>()

/** Points and normals (6 values each) of the surface that a support on edges or points holds. */
function regionPoints(mesh: RigidMesh, { kind, target, radius = 0 }: RigidSupport) {
  if (!mesh.indices || target.type === 'face' || (kind === 'fixed' && !(radius > 0))) return null
  const part = mesh as PartMesh
  const located =
    target.type === 'vertex'
      ? target.ids.flatMap((id) => point(mesh.vertexPositions, id * 3) ?? [])
      : []
  let cache = regionCache.get(mesh.indices)
  if (!cache) regionCache.set(mesh.indices, (cache = new Map()))
  const key = `${kind === 'fixed'}:${target.type}:${target.ids}:${radius}:${located}`
  const cached = cache.get(key)
  if (cached) return cached
  const values: number[] = []
  if (radius > 0) {
    const { mask } = localizedLoadRegion(part, {
      type: target.type,
      ids: target.ids,
      radius,
      clip: kind !== 'fixed',
    })
    const corners = new Set<number>()
    mask.forEach((inside, triangle) => {
      if (inside)
        for (let local = 0; local < 3; local++) corners.add(part.indices[triangle * 3 + local]!)
    })
    for (const index of corners) {
      const p = point(part.positions, index * 3)
      const normal = point(part.normals, index * 3)
      if (p && normal) values.push(...p, ...normal)
    }
  }
  if (!values.length && kind !== 'fixed')
    for (let offset = 0; offset + 2 < located.length; offset += 3) {
      const p = located.slice(offset, offset + 3)
      values.push(...p, ...surfaceNormal(part, p))
    }
  cache.set(key, values)
  return values
}

function addRow(rows: number[][], p: Vector3, direction: Vector3, center: Vector3, scale: number) {
  const length = Math.hypot(...direction)
  if (!Number.isFinite(length) || length === 0) return
  const d = direction.map((value) => value / length)
  const r = p.map((value, axis) => value - center[axis]!)
  const moment = [
    r[1]! * d[2]! - r[2]! * d[1]!,
    r[2]! * d[0]! - r[0]! * d[2]!,
    r[0]! * d[1]! - r[1]! * d[0]!,
  ]
  rows.push([...d, ...moment].map((value) => value / scale))
}

// Cyclic Jacobi rotations, as described in docs/design/0003-fem-linear.md section 4.
function symmetricEigen(matrix: number[]) {
  const a = [...matrix]
  const vectors: number[] = Array.from({ length: 36 }, (_, i) =>
    Math.floor(i / 6) === i % 6 ? 1 : 0,
  )

  for (let sweep = 0; sweep < 100; sweep++) {
    const size = Math.max(...[0, 1, 2, 3, 4, 5].map((i) => Math.abs(a[i * 7]!)))
    let largestOffDiagonal = 0
    for (let p = 0; p < 5; p++) {
      for (let q = p + 1; q < 6; q++) {
        const pq = a[p * 6 + q]!
        largestOffDiagonal = Math.max(largestOffDiagonal, Math.abs(pq))
        if (size === 0 || Math.abs(pq) <= size * 1e-15) continue

        const pp = a[p * 7]!
        const qq = a[q * 7]!
        const tau = (qq - pp) / (2 * pq)
        const t = Math.sign(tau || 1) / (Math.abs(tau) + Math.hypot(1, tau))
        const c = 1 / Math.hypot(1, t)
        const s = t * c
        a[p * 7] = pp - t * pq
        a[q * 7] = qq + t * pq
        a[p * 6 + q] = 0
        a[q * 6 + p] = 0
        for (let k = 0; k < 6; k++) {
          if (k !== p && k !== q) {
            const kp = a[k * 6 + p]!
            const kq = a[k * 6 + q]!
            a[k * 6 + p] = a[p * 6 + k] = c * kp - s * kq
            a[k * 6 + q] = a[q * 6 + k] = s * kp + c * kq
          }
          const vkp = vectors[k * 6 + p]!
          const vkq = vectors[k * 6 + q]!
          vectors[k * 6 + p] = c * vkp - s * vkq
          vectors[k * 6 + q] = s * vkp + c * vkq
        }
      }
    }
    if (size === 0 || largestOffDiagonal <= size * 1e-15) break
  }

  const order = [0, 1, 2, 3, 4, 5].sort((i, j) => a[i * 7]! - a[j * 7]!)
  return {
    values: order.map((i) => a[i * 7]!),
    vectors: order.map((column) => [0, 1, 2, 3, 4, 5].map((row) => vectors[row * 6 + column]!)),
  }
}

function freeMotion(mode: number[], rotation: Rotation) {
  let component = 0
  for (let i = 1; i < 6; i++) if (Math.abs(mode[i]!) > Math.abs(mode[component]!)) component = i
  const start = component < 3 ? 0 : 3
  const direction = partToUsage([mode[start]!, mode[start + 1]!, mode[start + 2]!], rotation)
  let axis = 0
  for (let i = 1; i < 3; i++) if (Math.abs(direction[i]!) > Math.abs(direction[axis]!)) axis = i
  return `The part can ${component < 3 ? 'slide along' : 'turn around'} ${'XYZ'[axis]}.`
}

export function checkRigidBody(
  mesh: RigidMesh,
  supports: RigidSupport[],
  rotation: Rotation = identityRotation(),
): RigidBodyResult {
  const lo: Vector3 = [Infinity, Infinity, Infinity]
  const hi: Vector3 = [-Infinity, -Infinity, -Infinity]
  for (let offset = 0; offset + 2 < mesh.positions.length; offset += 3) {
    const p = point(mesh.positions, offset)
    if (!p) continue
    for (let axis = 0; axis < 3; axis++) {
      lo[axis] = Math.min(lo[axis]!, p[axis]!)
      hi[axis] = Math.max(hi[axis]!, p[axis]!)
    }
  }
  const center = lo.map((value, axis) =>
    Number.isFinite(value) ? (value + hi[axis]!) / 2 : 0,
  ) as Vector3
  const diagonal = Math.hypot(...hi.map((value, axis) => value - lo[axis]!))
  const scale = Number.isFinite(diagonal) && diagonal > 0 ? diagonal : 1
  const rows: number[][] = []

  for (const support of supports) {
    const { kind, target, directions = DIRECTIONS } = support
    if (kind === 'contact') continue
    const region = regionPoints(mesh, support)
    if (region?.length) {
      for (let offset = 0; offset + 5 < region.length; offset += 6) {
        const p = point(region, offset)
        if (!p) continue
        if (kind === 'fixed') for (const d of directions) addRow(rows, p, d, center, scale)
        else addRow(rows, p, point(region, offset + 3) ?? [0, 0, 0], center, scale)
      }
      continue
    }
    const ids = new Set(target.ids)
    if (target.type === 'vertex') {
      if (kind !== 'fixed') continue
      for (const id of ids) {
        const p = point(mesh.vertexPositions, id * 3)
        if (p) for (const d of directions) addRow(rows, p, d, center, scale)
      }
      continue
    }

    const positions = target.type === 'face' ? mesh.positions : mesh.edgePositions
    const entityIds = target.type === 'face' ? mesh.faceIds : mesh.edgeIds
    for (let offset = 0; offset + 2 < positions.length; offset += 3) {
      if (!ids.has(entityIds[offset / 3]!)) continue
      const p = point(positions, offset)
      if (!p) continue
      if (kind === 'fixed') {
        for (const d of directions) addRow(rows, p, d, center, scale)
      } else if (target.type === 'face') {
        const normal = point(mesh.normals, offset)
        if (normal) addRow(rows, p, normal, center, scale)
      }
    }
  }

  const matrix = Array<number>(36).fill(0)
  for (const row of rows)
    for (let i = 0; i < 6; i++) for (let j = 0; j < 6; j++) matrix[i * 6 + j]! += row[i]! * row[j]!

  const { values, vectors } = symmetricEigen(matrix)
  const largest = values[5] ?? 0
  const ratio = largest > 0 ? (values[0] ?? 0) / largest : 0
  const held = Number.isFinite(ratio) && ratio > 1e-10
  return {
    held,
    eigenvalues: values,
    eigenvectors: vectors,
    center,
    message: held
      ? 'The supports prevent all rigid-body motions.'
      : freeMotion(vectors[0] ?? [1, 0, 0, 0, 0, 0], rotation),
  }
}
