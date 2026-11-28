import type { Vector3 } from '@/orientation'

export interface ScreenPoint {
  x: number
  y: number
  visible: boolean
}

export interface GizmoAxis {
  x: number
  y: number
  labelX: number
  labelY: number
}

export interface BoxDimension {
  from: ScreenPoint
  to: ScreenPoint
  middle: ScreenPoint
}

export interface ViewerOverlay {
  box: BoxDimension[] | null
  gizmo: GizmoAxis[]
}

export function boxDimensions(lo: readonly number[], hi: readonly number[]) {
  const d = 0.05 * Math.max(...hi.map((value, axis) => value - lo[axis]!))
  return [0, 1, 2].map((axis) => {
    const from = lo.map((value, other) => value - (other === axis ? 0 : d)) as Vector3
    const to = [...from] as Vector3
    to[axis] = hi[axis]!
    const middle = from.map((value, index) => (value + to[index]!) / 2) as Vector3
    return { from, to, middle }
  })
}

export function gizmoAxes(view: ArrayLike<number>): GizmoAxis[] {
  return [0, 1, 2].map((axis) => {
    const x = view[axis * 4]!
    const y = -view[axis * 4 + 1]!
    return { x: 40 + 24 * x, y: 40 + 24 * y, labelX: 40 + 32 * x, labelY: 40 + 32 * y }
  })
}
