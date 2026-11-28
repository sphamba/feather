import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { useProjectStore, type Result } from '@/stores/project'
import StepTimeline from './StepTimeline.vue'

vi.mock('./steps/MaterialStep.vue', () => ({ default: { template: '<div />' } }))

const apps: App[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  apps.length = 0
})

it('shows timeline states and hides solve progress when not solving', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.step = 3
  const host = document.createElement('div')
  const app = createApp(StepTimeline)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  const steps = () => Array.from(host.querySelectorAll('ol > li'))
  const states = () =>
    steps()
      .slice(2)
      .map((step) => step.className.split(' ')[0])

  expect(states()).toEqual(['not-done', 'not-done', 'not-done'])
  expect(host.querySelector('[role="progressbar"]')).toBeNull()

  p.addSupport('fixed', { type: 'face', ids: [] })
  p.solve.error = 'The solve failed.'
  await nextTick()
  expect(states()).toEqual(['failed', 'failed', 'failed'])

  p.supports = []
  p.solve.error = ''
  p.result = { maxDeformation: 0, maxVonMises: 0 } as Result
  await nextTick()
  expect(states()).toEqual(['not-done', 'done', 'done'])

  p.outdated = true
  await nextTick()
  expect(states()).toEqual(['not-done', 'done', 'failed'])
})
