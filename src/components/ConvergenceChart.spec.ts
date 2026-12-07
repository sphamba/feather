import { afterEach, expect, it } from 'vitest'
import { createApp, type App } from 'vue'
import type { StudyEntry } from '@/stores/project'
import ConvergenceChart, {
  chartTicks,
  convergenceAdvice,
  convergenceVerdict,
  logTicks,
} from './ConvergenceChart.vue'

const apps: App[] = []
const hosts: HTMLElement[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  for (const host of hosts) host.remove()
  apps.length = 0
  hosts.length = 0
})

function entry(elements: number, stress: number, moved = false, nodes = elements * 2): StudyEntry {
  return { elements, nodes, stress, safetyFactor: 100 / stress, at: [0, 0, 0], moved }
}

function render(entries: StudyEntry[]) {
  const host = document.createElement('div')
  document.body.append(host)
  hosts.push(host)
  const app = createApp(ConvergenceChart, { entries })
  apps.push(app)
  app.mount(host)
  return host
}

it('computes logarithmic and rounded chart ticks', () => {
  expect(logTicks(3000, 120000)).toEqual([10000, 100000])
  expect(chartTicks(0, 37)).toEqual([0, 10, 20, 30, 40])
})

it('plots node counts on x and starts the y scale at zero', () => {
  const host = render([
    entry(10, 30, false, 100),
    entry(20, 35, false, 400),
    entry(1000, 37, false, 1600),
  ])
  const circles = [...host.querySelectorAll<SVGCircleElement>('circle')]
  expect(circles.map((circle) => circle.getAttribute('cx'))).toEqual(['58', '204', '350'])
  expect(circles[1]!.querySelector('title')!.textContent).toContain('400 nodes')
  expect(host.querySelector('line')!.getAttribute('y1')).toBe('122')
  expect(host.textContent).toContain('Nodes (log scale)')
})

it('reports a sharp corner for increasing stress and increasing changes', () => {
  const text =
    'The stress increases with each refinement. The weak point is probably a sharp corner. The real value is lower.'
  expect(convergenceVerdict([entry(1000, 10), entry(2000, 12), entry(4000, 15)])).toBe(text)
})

it('gives the fillet advice only for increasing stress, and Plasticity only when it is off', () => {
  const increasing = [entry(1000, 10), entry(2000, 12), entry(4000, 15)]
  const fillet = 'Add a fillet at this corner in the design.'
  expect(convergenceAdvice(increasing, true)).toBe(fillet)
  expect(convergenceAdvice(increasing, false)).toBe(
    `${fillet} Also turn on Plasticity in the Solve step, so that the material can yield at the corner.`,
  )
  expect(convergenceAdvice([entry(1000, 10), entry(2000, 12)], false)).toBe('')
  expect(convergenceAdvice([entry(1000, 10), entry(2000, 10.1), entry(4000, 10.2)], false)).toBe('')
  expect(convergenceAdvice([entry(1000, 10), entry(2000, 15), entry(4000, 17)], false)).toBe('')
  expect(convergenceAdvice([entry(1000, 10), entry(2000, 12, true), entry(4000, 15)], false)).toBe(
    '',
  )
  expect(render(increasing).textContent).toContain(fillet)
})

it('shows moved markers, titles, a summary and an accessible table', () => {
  const host = render([entry(3000, 30), entry(120000, 37, true)])
  const moved = host.querySelector<SVGCircleElement>('circle[data-moved="true"]')!
  expect(moved.getAttribute('fill')).toBe('var(--panel)')
  expect(moved.querySelector('title')!.textContent).toContain('240\u202f000 nodes')
  expect(moved.querySelector('title')!.textContent).toContain('37 MPa')
  expect(host.querySelector('polyline')).not.toBeNull()
  expect(host.querySelector('svg')!.getAttribute('aria-label')).toContain(
    'Change from the previous mesh: +23.3 %.',
  )
  expect(host.textContent).toContain('Change from the previous mesh: +23.3 %.')
  expect(host.textContent).toContain('Nodes (log scale)')
  expect(host.textContent).toContain('Stress at the weak point (MPa)')
  expect(host.querySelector('table')!.classList).toContain('sr-only')
  expect(host.querySelectorAll('tbody tr')).toHaveLength(2)
  expect(host.querySelector('thead')!.textContent).toContain('Elements')
  expect(host.querySelector('tbody tr')!.children[0]!.textContent).toBe('3\u202f000')
  expect(host.querySelector('tbody')!.textContent).toContain('240\u202f000')
  expect(host.querySelector('.verdict')!.textContent).toBe(
    'The weak point moved. Refine again to check the new point.',
  )
})
