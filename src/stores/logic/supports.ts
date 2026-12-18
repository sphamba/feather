import type { MeshConstraints, PartMesh } from '@/engine/core'
import { localizedLoadRegion } from '@/viewer/overlay/load-region'
import { fmt, plural } from '@/ui/format'

export const SUPPORT_KINDS = {
  fixed: 'Fixed',
  rests: 'Resting',
  lift: 'Resting (can lift)',
  contact: 'Contact',
}
export const LOAD_KINDS = {
  force: { label: 'Force', unit: 'N', value: 10 },
  pressure: { label: 'Pressure', unit: 'kPa', value: 100 },
  displacement: { label: 'Displacement', unit: 'mm', value: 1 },
}

export type SupportKind = keyof typeof SUPPORT_KINDS
export type LoadKind = keyof typeof LOAD_KINDS
export interface SupportTarget {
  type: 'face' | 'edge' | 'vertex'
  ids: number[]
}
export interface PickHit {
  point: number[] | null
  screen: [number, number]
}
export interface PickState {
  point: number[] | null
  /** Entity under `point`. */
  pointId?: number
  screen: [number, number] | null
  choice: 'support' | 'load' | 'displacement' | null
  addMore: boolean
  /** Clicks pick the side B faces of the open contact. */
  sideB?: boolean
  /** Clicked face or edge and point. `open` shows the page that chooses one of them as target. */
  clicked?: { target: SupportTarget; point: number[]; open: boolean }
}
export interface Support {
  id: number
  kind: SupportKind
  target: SupportTarget
  radius?: number
  /** Side B faces of a contact pair. */
  bFaces?: number[]
}
export type Load = {
  id: number
  target: SupportTarget
} & (
  | {
      kind: 'pressure'
      value: number
      unit: 'kPa' | 'MPa'
      sense: 'push' | 'pull'
    }
  | {
      kind: 'force'
      unit: 'N' | 'kg'
      vector: [number, number, number]
      radius?: number
    }
  | {
      kind: 'displacement'
      unit: 'mm'
      vector: [number, number, number]
      radius?: number
      /** Free sets only the component along `vector`. Fixed also holds the other 2 at zero. */
      others: 'free' | 'fixed'
    }
)
export type DisplacementItem = Extract<Load, { kind: 'displacement' }>

export function isSupport(item: Support | Load): item is Support {
  return item.kind in SUPPORT_KINDS
}

export const validRadius = (radius: number | undefined) => Number.isFinite(radius) && radius! > 0

export function valueText(item: Support | Load) {
  if (isSupport(item)) return SUPPORT_KINDS[item.kind]
  return `${fmt('vector' in item ? Math.hypot(...item.vector) : item.value)} ${item.unit}`
}

export function targetText(target: SupportTarget, baseVertices = Infinity) {
  if (target.type !== 'vertex') return plural(target.ids.length, target.type)
  const points = target.ids.filter((id) => id >= baseVertices).length
  const own = target.ids.length - points
  if (!points) return plural(own, 'vertex')
  return own ? `${plural(own, 'vertex')}, ${plural(points, 'point')}` : plural(points, 'point')
}

export function validateSupportOrLoad(item: Support | Load, baseVertices = Infinity): string {
  if (isSupport(item)) {
    const { kind, target } = item
    if (target.ids.length === 0) return 'Select at least one entity.'
    if (kind === 'contact') {
      if (target.type === 'vertex' && target.ids.some((id) => id >= baseVertices))
        return 'Contact side A cannot use picked points.'
      if (!item.bFaces?.length) return 'Select at least one face for contact side B.'
      return ''
    }
    if (
      (kind === 'rests' || kind === 'lift') &&
      target.type !== 'face' &&
      !(target.type === 'vertex' && target.ids.every((id) => id >= baseVertices))
    )
      return 'Select one or more faces, or picked points.'
    if (
      target.type !== 'face' &&
      item.radius !== undefined &&
      !(Number.isFinite(item.radius) && item.radius >= 0)
    )
      return 'Enter a radius of zero or more.'
    return ''
  }
  if (item.target.ids.length === 0)
    return item.target.type === 'face' ? 'Select at least one face.' : 'Select at least one entity.'
  if (item.kind === 'pressure') {
    if (item.target.type !== 'face') return 'Pressure can be applied to faces only.'
    if (!Number.isFinite(item.value) || item.value <= 0) return 'Enter a value greater than zero.'
    return ''
  }
  if (!item.vector.every(Number.isFinite) || !item.vector.some((value) => value !== 0))
    return `Set a ${item.kind === 'force' ? 'force vector' : 'displacement'} that is not zero.`
  if (item.kind === 'displacement') {
    if (
      item.target.type !== 'face' &&
      item.radius !== undefined &&
      !(Number.isFinite(item.radius) && item.radius >= 0)
    )
      return 'Enter a radius of zero or more.'
    return ''
  }
  if (item.target.type !== 'face' && !validRadius(item.radius))
    return 'Enter a radius greater than zero.'
  return ''
}

const shares = (a: SupportTarget, b: SupportTarget) =>
  a.type === b.type && a.ids.some((id) => b.ids.includes(id))

/** The conflict of a displacement with a fixed support or with another displacement. */
export function displacementConflict(item: Load, supports: Support[], loads: Load[]): string {
  if (item.kind !== 'displacement') return ''
  if (supports.some((s) => s.kind === 'fixed' && shares(s.target, item.target)))
    return 'An entity is also in a fixed support.'
  if (
    loads.some(
      (l) => l.kind === 'displacement' && l.id !== item.id && shares(l.target, item.target),
    )
  )
    return 'An entity is also in another displacement.'
  return ''
}

export function meshConstraints(
  supports: Support[],
  loads: Load[],
  baseVertices: number,
  points: number[],
  mesh?: PartMesh,
): MeshConstraints {
  const nodes: number[] = []
  const zones: number[] = []
  const items = [
    ...supports.map((s) => ({ ...s, clip: s.kind !== 'fixed' })),
    ...loads.map((l) => ({ ...l, radius: 'radius' in l ? l.radius : 0, clip: false })),
  ]
  const clips = (type: 'edge' | 'vertex', ids: number[], radius: number) => {
    if (!mesh) return 1
    const inside = localizedLoadRegion(mesh, { type, ids, radius, clip: true }).mask
    const free = localizedLoadRegion(mesh, { type, ids, radius, clip: false }).mask
    return +inside.some((value, triangle) => value !== free[triangle])
  }
  for (const { target, radius, clip } of items) {
    const zone = validRadius(radius)
    const flag = (ids: number[]) => +(clip && clips(target.type as 'edge' | 'vertex', ids, radius!))
    if (target.type === 'edge' && zone)
      zones.push(0, flag(target.ids), radius!, target.ids.length, ...target.ids)
    if (target.type !== 'vertex') continue
    for (const id of target.ids) {
      const at = points.slice((id - baseVertices) * 3, (id - baseVertices) * 3 + 3)
      if (id < baseVertices) {
        if (zone) zones.push(1, flag([id]), radius!, 1, id)
      } else if (at.length < 3) continue
      else if (zone) zones.push(2, flag([id]), radius!, 3, ...at)
      else nodes.push(...at)
    }
  }
  const tangent = mesh?.tangentEdges ?? []
  const targets = (type: SupportTarget['type'], id: number) =>
    items.some(({ target }) => target.type === type && target.ids.includes(id))
  const edges: number[] = []
  for (let i = 0; i < tangent.length; i += 5) {
    const [edge, ...ids] = tangent.slice(i, i + 5)
    if (targets('edge', edge!) || ids.some((id, k) => targets(k < 2 ? 'face' : 'vertex', id)))
      edges.push(edge!)
  }
  if (edges.length) zones.push(3, 0, 0, edges.length, ...edges)
  return { points: new Float64Array(nodes), zones: new Float64Array(zones) }
}
