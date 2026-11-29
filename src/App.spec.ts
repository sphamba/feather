import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, type App } from 'vue'
import { useProjectStore } from '@/stores/project'
import AppRoot from './App.vue'

vi.mock('./components/ViewPort.vue', () => ({
  default: { template: '<section aria-label="3D view" />' },
}))
vi.mock('./components/steps/PartStep.vue', () => ({
  default: { template: '<div data-panel="part" />' },
}))
vi.mock('./components/steps/MaterialStep.vue', () => ({
  default: { template: '<div data-panel="material" />' },
}))
vi.mock('./components/steps/SupportsStep.vue', () => ({
  default: { template: '<div data-panel="supports" />' },
}))
vi.mock('./components/steps/SolveStep.vue', () => ({
  default: { template: '<div data-panel="solve" />' },
}))
vi.mock('./components/steps/ResultsStep.vue', () => ({
  default: { template: '<div data-panel="results" />' },
}))

const mounted: { app: App; host: HTMLElement }[] = []

afterEach(() => {
  for (const { app, host } of mounted) {
    app.unmount()
    host.remove()
  }
  mounted.length = 0
})

it('renders one logo, one timeline, and one current panel without an app header', () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.step = 1
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp(AppRoot)
  mounted.push({ app, host })
  app.use(pinia)
  app.mount(host)

  expect(host.querySelector(':scope > header')).toBeNull()
  expect(host.querySelectorAll('.brand')).toHaveLength(1)
  expect(host.querySelectorAll('.brand h1')).toHaveLength(1)
  expect(host.querySelector('main.shell')).not.toBeNull()
  expect(host.querySelectorAll('.timeline')).toHaveLength(1)
  expect(host.querySelectorAll('[data-panel]')).toHaveLength(1)
  expect(host.querySelector('[data-panel="material"]')).not.toBeNull()
  expect(host.querySelector('.step-section h2')!.textContent).toBe('2. Material & print')
})
