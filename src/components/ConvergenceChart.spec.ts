import { afterEach, expect, it } from 'vitest'
import { createApp, type App } from 'vue'
import type { StudyEntry } from '@/stores/project'
import ConvergenceChart, { chartTicks, convergenceVerdict, logTicks } from './ConvergenceChart.vue'

const apps: App[] = []
const hosts: HTMLElement[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  for (const host of hosts) host.remove()
  apps.length = 0
  hosts.length = 0
})

function entry(tets: number, stress: number, moved = false): StudyEntry {
  return { tets, nodes: tets * 2, stress, safetyFactor: 100 / stress, at: [0, 0, 0], moved }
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

it('reports a sharp corner for increasing stress and increasing changes', () => {
  const text =
    'The stress increases with each refinement. The weak point is probably a sharp corner. The real value is lower.'
  expect(convergenceVerdict([entry(1000, 10), entry(2000, 12), entry(4000, 15)])).toBe(text)
})

it('shows moved markers, titles, a summary and an accessible table', () => {
  const host = render([entry(3000, 30), entry(120000, 37, true)])
  const moved = host.querySelector<SVGCircleElement>('circle[data-moved="true"]')!
  expect(moved.getAttribute('fill')).toBe('var(--panel)')
  expect(moved.querySelector('title')!.textContent).toContain('120,000 tetrahedra')
  expect(moved.querySelector('title')!.textContent).toContain('37 MPa')
  expect(host.querySelector('polyline')).not.toBeNull()
  expect(host.querySelector('svg')!.getAttribute('aria-label')).toContain(
    'Change from the previous mesh: +23.3 %.',
  )
  expect(host.textContent).toContain('Change from the previous mesh: +23.3 %.')
  expect(host.textContent).toContain('Tetrahedra (log scale)')
  expect(host.textContent).toContain('Stress at the weak point (MPa)')
  expect(host.querySelector('table')!.classList).toContain('sr-only')
  expect(host.querySelectorAll('tbody tr')).toHaveLength(2)
  expect(host.querySelector('tbody')!.textContent).toContain('120000')
  expect(host.querySelector('.verdict')!.textContent).toBe(
    'The weak point moved. Refine again to check the new point.',
  )
})
