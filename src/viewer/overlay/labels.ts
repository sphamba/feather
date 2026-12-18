export interface Rect {
  x: number
  y: number
  w: number
  h: number
}

export interface LabelInput {
  anchor: { x: number; y: number }
  w: number
  h: number
  state?: LabelState
}

/** Center position and velocity in screen pixels. */
export interface LabelState {
  x: number
  y: number
  vx: number
  vy: number
}

const OFFSET = 40
const MARGIN = 6
const EDGE = 8
const SPRING = 0.2
const PUSH = 1
const DAMPING = 0.4
const REST_SPEED = 0.1

function rest({ anchor, w, h }: LabelInput, center: { x: number; y: number }) {
  const sx = anchor.x < center.x ? -1 : 1
  const sy = anchor.y > center.y ? 1 : -1
  return { x: anchor.x + sx * (OFFSET + w / 2), y: anchor.y + sy * (OFFSET / 2 + h / 2) }
}

function push(a: Rect, b: Rect, tie: number) {
  const ox = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x) + MARGIN
  const oy = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y) + MARGIN
  if (ox <= 0 || oy <= 0) return [0, 0]
  const side = (d: number) => Math.sign(d) || tie
  return ox < oy
    ? [side(a.x + a.w / 2 - b.x - b.w / 2) * ox * PUSH, 0]
    : [0, side(a.y + a.h / 2 - b.y - b.h / 2) * oy * PUSH]
}

function outside(
  x: number,
  y: number,
  { w, h }: LabelInput,
  o: Rect,
  bounds: { w: number; h: number },
): [number, number] {
  const [dx, dy] = [w / 2 + MARGIN, h / 2 + MARGIN]
  if (x <= o.x - dx || x >= o.x + o.w + dx || y <= o.y - dy || y >= o.y + o.h + dy) return [x, y]
  let best: [number, number] = [x, y]
  let nearest = Infinity
  for (const [cx, cy] of [
    [o.x - dx, y],
    [o.x + o.w + dx, y],
    [x, o.y - dy],
    [x, o.y + o.h + dy],
  ] as const) {
    const distance = Math.hypot(cx - x, cy - y)
    const fits =
      cx >= w / 2 + EDGE &&
      cx <= bounds.w - w / 2 - EDGE &&
      cy >= h / 2 + EDGE &&
      cy <= bounds.h - h / 2 - EDGE
    if (fits && distance < nearest) [best, nearest] = [[cx, cy], distance]
  }
  return best
}

/** One step of the damped spring layout (spec section 3.1). New labels start at rest. */
export function layoutLabels(
  labels: readonly LabelInput[],
  obstacles: readonly Rect[],
  bounds: { w: number; h: number },
  center: { x: number; y: number },
  passes = 1,
): { states: LabelState[]; moving: boolean } {
  let states = labels.map((label) => label.state ?? { ...rest(label, center), vx: 0, vy: 0 })
  let moving = false
  for (let pass = 0; pass < passes; pass++) {
    const rects = states.map(({ x, y }, i) => {
      const { w, h } = labels[i]!
      return { x: x - w / 2, y: y - h / 2, w, h }
    })
    moving = false
    states = states.map((state, i) => {
      const label = labels[i]!
      const target = rest(label, center)
      let fx = SPRING * (target.x - state.x)
      let fy = SPRING * (target.y - state.y)
      rects.forEach((other, j) => {
        if (j === i) return
        const [px, py] = push(rects[i]!, other, i < j ? -1 : 1)
        fx += px!
        fy += py!
      })
      let vx = (state.vx + fx) * DAMPING
      let vy = (state.vy + fy) * DAMPING
      let x = Math.max(label.w / 2 + EDGE, Math.min(bounds.w - label.w / 2 - EDGE, state.x + vx))
      let y = Math.max(label.h / 2 + EDGE, Math.min(bounds.h - label.h / 2 - EDGE, state.y + vy))
      for (const obstacle of obstacles) [x, y] = outside(x, y, label, obstacle, bounds)
      vx = x - state.x
      vy = y - state.y
      if (Math.max(Math.hypot(vx, vy), Math.hypot(state.vx, state.vy)) >= REST_SPEED) moving = true
      return { x, y, vx, vy }
    })
  }
  return { states, moving }
}
