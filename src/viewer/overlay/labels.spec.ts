import { describe, expect, it } from 'vitest'
import { layoutLabels, type LabelInput, type Rect } from './labels'

const bounds = { w: 800, h: 600 }
const center = { x: 400, y: 300 }

function settle(labels: LabelInput[], obstacles: Rect[] = []) {
  let result = layoutLabels(labels, obstacles, bounds, center)
  for (let frame = 0; frame < 500 && result.moving; frame++)
    result = layoutLabels(
      labels.map((label, i) => ({ ...label, state: result.states[i] })),
      obstacles,
      bounds,
      center,
    )
  return result
}

const rect = (x: number, y: number, label: LabelInput): Rect => ({
  x: x - label.w / 2,
  y: y - label.h / 2,
  w: label.w,
  h: label.h,
})
const overlap = (a: Rect, b: Rect) =>
  a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h

describe('layoutLabels', () => {
  it('places a new label at rest, away from the part center', () => {
    const { states, moving } = layoutLabels(
      [{ anchor: { x: 600, y: 200 }, w: 60, h: 20 }],
      [],
      bounds,
      center,
    )
    expect(moving).toBe(false)
    expect(states[0]!.x).toBeGreaterThan(600)
    expect(states[0]!.y).toBeLessThan(200)
    const left = layoutLabels([{ anchor: { x: 200, y: 400 }, w: 60, h: 20 }], [], bounds, center)
    expect(left.states[0]!.x).toBeLessThan(200)
    expect(left.states[0]!.y).toBeGreaterThan(400)
  })

  it('springs back to rest and stops', () => {
    const label = { anchor: { x: 600, y: 200 }, w: 60, h: 20 }
    const start = layoutLabels([label], [], bounds, center).states[0]!
    const result = settle([{ ...label, state: { ...start, x: start.x + 100, vx: 0 } }])
    expect(result.moving).toBe(false)
    expect(Math.abs(result.states[0]!.x - start.x)).toBeLessThan(1)
  })

  it('separates labels that share an anchor', () => {
    const labels = [0, 1, 2].map(() => ({ anchor: { x: 600, y: 200 }, w: 60, h: 20 }))
    const { states, moving } = settle(labels)
    expect(moving).toBe(false)
    const rects = states.map(({ x, y }, i) => rect(x, y, labels[i]!))
    for (let i = 0; i < 3; i++)
      for (let j = i + 1; j < 3; j++) expect(overlap(rects[i]!, rects[j]!)).toBe(false)
  })

  it('moves away from an obstacle and stays inside the bounds', () => {
    const label = { anchor: { x: 780, y: 10 }, w: 60, h: 20 }
    const dialog = { x: 600, y: 0, w: 200, h: 120 }
    const { states } = settle([label], [dialog])
    const box = rect(states[0]!.x, states[0]!.y, label)
    expect(overlap(box, dialog)).toBe(false)
    expect(box.x).toBeGreaterThanOrEqual(8)
    expect(box.y).toBeGreaterThanOrEqual(8)
    expect(box.x + box.w).toBeLessThanOrEqual(bounds.w - 8)
    expect(box.y + box.h).toBeLessThanOrEqual(bounds.h - 8)
  })

  it('runs many passes at once for reduced motion', () => {
    const labels = [0, 1].map(() => ({ anchor: { x: 600, y: 200 }, w: 60, h: 20 }))
    const { states } = layoutLabels(labels, [], bounds, center, 30)
    const [a, b] = states.map(({ x, y }, i) => rect(x, y, labels[i]!))
    expect(overlap(a!, b!)).toBe(false)
  })
})
