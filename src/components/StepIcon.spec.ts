import { afterEach, expect, it } from 'vitest'
import { createApp, type App } from 'vue'
import StepIcon from './StepIcon.vue'

const apps: App[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  apps.length = 0
})

it('renders all five icons with the shared SVG attributes and sizing transforms', () => {
  for (const step of [0, 1, 2, 3, 4] as const) {
    const host = document.createElement('div')
    const app = createApp(StepIcon, { step })
    apps.push(app)
    app.mount(host)
    const svg = host.querySelector('svg')!

    expect(svg.getAttribute('viewBox')).toBe('0 0 24 24')
    expect(svg.getAttribute('fill')).toBe('none')
    expect(svg.getAttribute('stroke')).toBe('currentColor')
    expect(svg.getAttribute('stroke-width')).toBe('1.75')
    expect(svg.getAttribute('stroke-linecap')).toBe('round')
    expect(svg.getAttribute('stroke-linejoin')).toBe('round')
    expect(svg.querySelector('g')!.getAttribute('transform')).toBeTruthy()

    const paths = [...svg.querySelectorAll('path')]
    expect(paths).toHaveLength(step === 3 ? 3 : 2)
    for (const path of paths.slice(0, 2)) {
      expect(path.getAttribute('vector-effect')).toBe('non-scaling-stroke')
    }
    const lastPath = paths[paths.length - 1]!
    expect(lastPath.getAttribute('fill')).toBe(step === 3 ? 'currentColor' : null)
    expect(lastPath.getAttribute('stroke')).toBe(step === 3 ? 'none' : null)
  }
})
