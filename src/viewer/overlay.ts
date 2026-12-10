export interface GizmoAxis {
  x: number
  y: number
  labelX: number
  labelY: number
}

export interface BoxDimension {
  x: number
  y: number
  anchor: 'start' | 'middle' | 'end'
  opacity: number
}

export interface ViewerOverlay {
  box: BoxDimension[] | null
  gizmo: GizmoAxis[]
}

/** An edge of the box parallel to the axis (bit 0: high side of the next axis, bit 1: of the axis after) and the bit of the offset axis. */
export interface DimensionChoice {
  edge: number
  along: 0 | 1
  /** Screen pixels for each world unit of offset, normal to the edge on screen. */
  gain: number
}

type Box = readonly (readonly number[])[]
type Project = (point: number[]) => { x: number; y: number }

export const DIMENSION_GAP = 28
const EXTENSION_OVERSHOOT = 0.3
const KEEP_GAIN = 0.8
const KEEP_ANGLE = Math.sin((3 * Math.PI) / 180)

function edgeEnds([lo, hi]: Box, axis: number, edge: number) {
  return [lo, hi].map((end) =>
    [0, 1, 2].map((index) => {
      if (index === axis) return end![axis]!
      const bit = (index - axis + 2) % 3
      return ((edge >> bit) & 1 ? hi : lo)![index]!
    }),
  )
}

function offsetDirection(axis: number, { edge, along }: Pick<DimensionChoice, 'edge' | 'along'>) {
  const direction = [0, 0, 0]
  direction[(axis + 1 + along) % 3] = (edge >> along) & 1 ? 1 : -1
  return direction
}

/** The edge of the box outline and the outward offset axis with the largest screen gain. The previous choice stays while it is near the best one. */
export function chooseDimension(
  box: Box,
  axis: number,
  eye: readonly number[],
  project: Project,
  previous?: DimensionChoice,
): DimensionChoice {
  const [lo, hi] = box
  const size = Math.hypot(...hi!.map((value, index) => value - lo![index]!))
  const range = Math.hypot(...eye.map((value, index) => value - (lo![index]! + hi![index]!) / 2))
  const outline = (edge: number, tolerance: number) =>
    [1, 2]
      .map((step, bit) => {
        const index = (axis + step) % 3
        const away = (edge >> bit) & 1 ? eye[index]! - hi![index]! : lo![index]! - eye[index]!
        return Math.abs(away) <= tolerance ? 0 : Math.sign(away)
      })
      .reduce((a, b) => a * b) <= 0
  const gain = (choice: Pick<DimensionChoice, 'edge' | 'along'>): DimensionChoice => {
    const ends = edgeEnds(box, axis, choice.edge)
    const [from, to] = ends.map(project)
    const step = 1e-3 * size
    const direction = offsetDirection(axis, choice)
    const middle = ends[0]!.map((value, index) => (value + ends[1]![index]!) / 2)
    const [m, n] = [middle, middle.map((value, index) => value + direction[index]! * step)].map(
      project,
    )
    const [tx, ty] = [to!.x - from!.x, to!.y - from!.y]
    const cross = Math.abs(tx * (n!.y - m!.y) - ty * (n!.x - m!.x))
    return { ...choice, gain: cross / (Math.hypot(tx, ty) || 1) / step }
  }
  const all = [0, 1, 2, 3].flatMap((edge) => ([0, 1] as const).map((along) => ({ edge, along })))
  const candidates = all.filter(({ edge }) => outline(edge, 0))
  const best = (candidates.length ? candidates : all)
    .map(gain)
    .reduce((a, b) => (b.gain > a.gain ? b : a))
  if (previous && outline(previous.edge, KEEP_ANGLE * range)) {
    const kept = gain(previous)
    if (kept.gain >= KEEP_GAIN * best.gain) return kept
  }
  return best
}

/** The 6 points of a dimension: the 2 box edge ends, the 2 arrow ends and the 2 extension line ends. */
export function dimensionPoints(box: Box, axis: number, choice: DimensionChoice, offset: number) {
  const direction = offsetDirection(axis, choice)
  const ends = edgeEnds(box, axis, choice.edge)
  const at = (k: number) =>
    ends.map((end) => end.map((value, index) => value + direction[index]! * offset * k))
  return [...ends, ...at(1), ...at(1 + EXTENSION_OVERSHOOT)]
}

/** 1 when the axis is 20° or more from the view direction, 0 at 10° or less. */
export function dimensionFade(back: readonly number[], axis: number) {
  const angle =
    (Math.acos(Math.min(1, Math.abs(back[axis]!) / Math.hypot(...back))) * 180) / Math.PI
  return Math.min(1, Math.max(0, (angle - 10) / 10))
}

/** The label 12 px from the arrow middle, on the screen side away from the box edge. */
export function dimensionLabel(
  [edge0, edge1, arrow0, arrow1]: { x: number; y: number }[],
  opacity: number,
): BoxDimension {
  const [x, y] = [(arrow0!.x + arrow1!.x) / 2, (arrow0!.y + arrow1!.y) / 2]
  const [ex, ey] = [x - (edge0!.x + edge1!.x) / 2, y - (edge0!.y + edge1!.y) / 2]
  const length = Math.hypot(arrow1!.x - arrow0!.x, arrow1!.y - arrow0!.y) || 1
  let [nx, ny] = [(arrow0!.y - arrow1!.y) / length, (arrow1!.x - arrow0!.x) / length]
  if (nx * ex + ny * ey < 0) [nx, ny] = [-nx, -ny]
  return {
    x: x + 12 * nx,
    y: y + 12 * ny,
    anchor: nx > 0.5 ? 'start' : nx < -0.5 ? 'end' : 'middle',
    opacity,
  }
}

export function gizmoAxes(view: ArrayLike<number>): GizmoAxis[] {
  return [0, 1, 2].map((axis) => {
    const x = view[axis * 4]!
    const y = -view[axis * 4 + 1]!
    return { x: 40 + 24 * x, y: 40 + 24 * y, labelX: 40 + 32 * x, labelY: 40 + 32 * y }
  })
}
