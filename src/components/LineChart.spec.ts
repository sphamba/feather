import { afterEach, expect, it, vi } from 'vitest'
import { createApp, type App } from 'vue'
import LineChart, { nearestOnPolylines } from './LineChart.vue'

const apps: App[] = []
const hosts: HTMLElement[] = []
const observe = vi.fn<(target: Element) => void>()
const disconnect = vi.fn<() => void>()

vi.stubGlobal(
  'ResizeObserver',
  class {
    observe = observe
    disconnect = disconnect
  },
)

afterEach(() => {
  for (const app of apps) app.unmount()
  for (const host of hosts) host.remove()
  apps.length = 0
  hosts.length = 0
  observe.mockClear()
  disconnect.mockClear()
})

function render(props: Record<string, unknown> = {}) {
  const host = document.createElement('div')
  document.body.append(host)
  hosts.push(host)
  const app = createApp(LineChart, {
    x: { min: 0, max: 100, ticks: [0, 50, 100], title: 'Strain', format: String },
    y: { min: 0, max: 100, ticks: [0, 50, 100], title: 'Stress', format: String },
    series: [
      {
        color: 'var(--ink)',
        points: [
          { x: 0, y: 0 },
          { x: 100, y: 100 },
        ],
      },
    ],
    ariaLabel: 'Material chart',
    ...props,
  })
  apps.push(app)
  app.mount(host)
  return { host, app }
}

it('renders axes, series, references, markers, a key and an accessible label', () => {
  const { host, app } = render({
    series: [
      {
        label: 'Solver model',
        color: 'var(--ink)',
        points: [
          { x: 0, y: 0 },
          { x: 100, y: 100 },
        ],
      },
      {
        label: 'Linear only',
        color: 'var(--muted)',
        dash: '6 4',
        points: [
          { x: 0, y: 0 },
          { x: 100, y: 150 },
        ],
      },
    ],
    horizontalLines: [
      { value: 40, label: 'Strength XY', color: 'var(--fail)' },
      { value: 60, label: 'Strength Z', color: 'var(--warn)', align: 'end' },
    ],
    markers: [
      {
        x: 50,
        y: 50,
        label: 'Yield',
        title: '0.5 %, 50 MPa',
        attributes: { 'data-probe': 'yield' },
      },
    ],
  })
  const chart = host.querySelector('svg')!

  expect(chart.getAttribute('role')).toBe('img')
  expect(chart.getAttribute('aria-label')).toBe('Material chart')
  expect(chart.getAttribute('viewBox')).toBe('0 0 360 160')
  expect(chart.querySelectorAll('line[stroke="var(--line)"]')).toHaveLength(6)
  expect(
    [...chart.querySelectorAll('text')].filter((text) =>
      ['0', '50', '100'].includes(text.textContent?.trim() ?? ''),
    ),
  ).toHaveLength(6)
  const polylines = chart.querySelectorAll('polyline')
  expect(polylines[0]!.getAttribute('points')).toBe('58,122 350,8')
  expect(polylines[1]!.getAttribute('stroke-dasharray')).toBe('6 4')
  expect(chart.querySelectorAll('line[stroke-dasharray="3 3"]')).toHaveLength(2)
  const xy = [...chart.querySelectorAll('text')].find(
    (text) => text.textContent?.trim() === 'Strength XY',
  )!
  const z = [...chart.querySelectorAll('text')].find(
    (text) => text.textContent?.trim() === 'Strength Z',
  )!
  expect(xy.getAttribute('text-anchor')).toBe('start')
  expect(z.getAttribute('text-anchor')).toBe('end')
  const marker = chart.querySelector('circle')!
  expect(marker.getAttribute('cx')).toBe('204')
  expect(marker.getAttribute('cy')).toBe('65')
  expect(marker.getAttribute('data-probe')).toBe('yield')
  expect(marker.querySelector('title')!.textContent).toBe('0.5 %, 50 MPa')
  expect(chart.textContent).toContain('Yield')
  expect(host.querySelector('.series-key')!.textContent).toContain('Solver model')
  expect(host.querySelector('.series-key')!.textContent).toContain('Linear only')
  expect(host.querySelector('.series-key line[stroke-dasharray="6 4"]')).not.toBeNull()
  expect(polylines[0]!.closest('g[clip-path]')).not.toBeNull()
  expect(marker.closest('g[clip-path]')).toBeNull()
  expect(observe).toHaveBeenCalledTimes(1)

  app.unmount()
  apps.splice(apps.indexOf(app), 1)
  expect(disconnect).toHaveBeenCalledTimes(1)
})

it('uses logarithmic x coordinates and centers a one-value logarithmic domain', () => {
  const { host } = render({
    x: {
      min: 100,
      max: 1600,
      ticks: [100, 1000],
      title: 'Nodes',
      scale: 'log',
      format: String,
    },
    series: [
      {
        color: 'var(--ink)',
        points: [
          { x: 100, y: 0 },
          { x: 400, y: 50 },
          { x: 1600, y: 100 },
        ],
      },
    ],
  })
  expect(host.querySelector('polyline')!.getAttribute('points')).toBe('58,122 204,65 350,8')

  const single = render({
    x: { min: 100, max: 100, ticks: [100], title: 'Nodes', scale: 'log', format: String },
    series: [{ color: 'var(--ink)', points: [{ x: 100, y: 50 }] }],
  })
  expect(single.host.querySelector('polyline')!.getAttribute('points')).toBe('204,65')
})

it('finds the nearest point on polylines as the line and the position along it', () => {
  const lines: [number, number][][] = [
    [
      [0, 0],
      [10, 0],
      [10, 10],
    ],
    [
      [0, 20],
      [20, 20],
    ],
  ]
  expect(nearestOnPolylines(lines, 4, 3)).toMatchObject({ line: 0, position: 0.4, x: 4, y: 0 })
  expect(nearestOnPolylines(lines, 13, 7.5)).toMatchObject({ line: 0, position: 1.75 })
  expect(nearestOnPolylines(lines, 5, 17)).toMatchObject({ line: 1, position: 0.25 })
  expect(nearestOnPolylines(lines, 5, 17, 0)).toMatchObject({ line: 0, position: 2 })
  expect(nearestOnPolylines(lines, -5, -5)).toMatchObject({ line: 0, position: 0 })
  expect(nearestOnPolylines([[[3, 3]]], 0, 0)).toMatchObject({ line: 0, position: 0, x: 3 })
  expect(nearestOnPolylines([], 0, 0).line).toBe(-1)
})

it('keeps the position nearest in time when an unload branch lies on the load branch', () => {
  const loadAndUnload: [number, number][][] = [
    [
      [0, 0],
      [10, 0],
      [20, 1],
      [10, 0.5],
      [0, 0],
    ],
  ]
  expect(nearestOnPolylines(loadAndUnload, 5, 2).position).toBeCloseTo(3.5, 1)
  expect(nearestOnPolylines(loadAndUnload, 5, 2, 0, 0.4).position).toBeCloseTo(0.5, 1)
  expect(nearestOnPolylines(loadAndUnload, 5, 2, 0, 3.4).position).toBeCloseTo(3.5, 1)
  expect(nearestOnPolylines(loadAndUnload, 5, 20, 0, 0.4).position).toBeCloseTo(0.5, 1)
  expect(nearestOnPolylines(loadAndUnload, 5, 2, 0, 0.4, 0).position).toBeCloseTo(3.5, 1)
})

it('emits the nearest position when the pickable plot area gets a pointer', () => {
  const picks: [number, number][] = []
  const { host } = render({
    pickable: true,
    onPick: (line: number, at: number) => picks.push([line, at]),
  })
  const chart = host.querySelector('svg')!
  chart.getBoundingClientRect = () => new DOMRect(0, 0, 360, 160)
  const area = host.querySelector('.pick')!
  area.setPointerCapture = vi.fn<(pointerId: number) => void>()
  area.dispatchEvent(
    new PointerEvent('pointerdown', { bubbles: true, clientX: 204, clientY: 65, pointerId: 1 }),
  )
  expect(picks).toEqual([[0, 0.5]])
  expect(area.setPointerCapture).toHaveBeenCalledWith(1)
  expect(render().host.querySelector('.pick')).toBeNull()
})
