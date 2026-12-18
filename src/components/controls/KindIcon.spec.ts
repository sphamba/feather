import { afterEach, expect, it } from 'vitest'
import { createApp, type App } from 'vue'
import KindIcon from './KindIcon.vue'

const apps: App[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  apps.length = 0
})

const render = (kind: 'fixed' | 'rests' | 'lift') => {
  const host = document.createElement('div')
  const app = createApp(KindIcon, { kind })
  apps.push(app)
  app.mount(host)
  const svg = host.querySelector('svg')!
  const lines = [...svg.querySelectorAll('path')].flatMap((path) =>
    path
      .getAttribute('d')!
      .split(/(?=M)/)
      .map((sub) =>
        [...sub.matchAll(/[MLA]([^MLAZ]+)/g)].map((match) => {
          const values = match[1]!
            .trim()
            .split(/[\s,]+/)
            .map(Number)
          return values.slice(-2) as [number, number]
        }),
      ),
  )
  const points = [
    ...lines.flat(),
    ...[...svg.querySelectorAll('circle')].flatMap((circle) => {
      const [x, y, r] = ['cx', 'cy', 'r'].map((name) => Number(circle.getAttribute(name)))
      return [
        [x! - r!, y! - r!],
        [x! + r!, y! + r!],
      ] as [number, number][]
    }),
  ]
  return { lines, points }
}

it('draws each support icon at a similar size in the centre of the box', () => {
  for (const kind of ['fixed', 'rests', 'lift'] as const) {
    const { points } = render(kind)
    const xs = points.map(([x]) => x)
    const ys = points.map(([, y]) => y)
    const [left, right, top, bottom] = [
      Math.min(...xs),
      Math.max(...xs),
      Math.min(...ys),
      Math.max(...ys),
    ]
    expect(Math.max(right - left, bottom - top)).toBeGreaterThanOrEqual(18)
    expect(Math.max(right - left, bottom - top)).toBeLessThanOrEqual(20)
    expect(Math.abs((left + right) / 2 - 12)).toBeLessThanOrEqual(0.5)
    expect(Math.abs((top + bottom) / 2 - 12)).toBeLessThanOrEqual(0.5)
  }
})

it('keeps the Fixed diagonals in the base width', () => {
  const { lines } = render('fixed')
  const [triangle, ...diagonals] = lines
  const xs = triangle!.map(([x]) => x)
  expect(diagonals).toHaveLength(3)
  for (const diagonal of diagonals)
    for (const [x] of diagonal) {
      expect(x).toBeGreaterThanOrEqual(Math.min(...xs))
      expect(x).toBeLessThanOrEqual(Math.max(...xs))
    }
})

it('draws Can lift as a bumper with its apex on the face, a floor and 3 diagonals', () => {
  const { lines, points } = render('lift')
  const top = Math.min(...points.map(([, y]) => y))
  const [bumper, ...diagonals] = lines
  expect(bumper!.filter(([, y]) => y === top)).toHaveLength(1)
  expect(bumper!.find(([, y]) => y === top)![0]).toBe(12)
  expect(diagonals).toHaveLength(3)
  const floor = bumper![0]![1]
  for (const [start, end] of diagonals) {
    expect(start![1]).toBe(floor)
    expect(end![1]).toBeGreaterThan(floor)
  }
})
