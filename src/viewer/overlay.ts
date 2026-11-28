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
  extensions: { from: ScreenPoint; to: ScreenPoint }[]
}

export interface ViewerOverlay {
  box: BoxDimension[] | null
  gizmo: GizmoAxis[]
}

export function boxDimensions(
  lines: { from: ScreenPoint; to: ScreenPoint; middle: ScreenPoint }[],
  center: ScreenPoint,
  padding = 16,
): BoxDimension[] {
  return lines.map((line) => {
    const dx = line.to.x - line.from.x
    const dy = line.to.y - line.from.y
    const length = Math.hypot(dx, dy)
    let nx = length ? -dy / length : line.middle.x - center.x
    let ny = length ? dx / length : line.middle.y - center.y
    const normalLength = Math.hypot(nx, ny) || 1
    nx /= normalLength
    ny /= normalLength
    const side = (line.middle.x - center.x) * nx + (line.middle.y - center.y) * ny >= 0 ? 1 : -1
    nx *= side
    ny *= side
    const offset = (point: ScreenPoint, distance: number) => ({
      ...point,
      x: point.x + nx * distance,
      y: point.y + ny * distance,
    })
    const from = offset(line.from, padding)
    const to = offset(line.to, padding)
    return {
      from,
      to,
      middle: offset(line.middle, padding + 12),
      extensions: [
        { from: line.from, to: from },
        { from: line.to, to },
      ],
    }
  })
}

export function gizmoAxes(view: ArrayLike<number>): GizmoAxis[] {
  return [0, 1, 2].map((axis) => {
    const x = view[axis * 4]!
    const y = -view[axis * 4 + 1]!
    return { x: 40 + 24 * x, y: 40 + 24 * y, labelX: 40 + 32 * x, labelY: 40 + 32 * y }
  })
}
