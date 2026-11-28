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

export interface ViewerOverlay {
  box: { from: ScreenPoint; to: ScreenPoint; middle: ScreenPoint }[] | null
  gizmo: GizmoAxis[]
}

export function gizmoAxes(view: ArrayLike<number>): GizmoAxis[] {
  return [0, 1, 2].map((axis) => {
    const x = view[axis]!
    const y = -view[4 + axis]!
    return { x: 40 + 24 * x, y: 40 + 24 * y, labelX: 40 + 32 * x, labelY: 40 + 32 * y }
  })
}
