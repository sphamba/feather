import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it } from 'vitest'
import { createApp, type App } from 'vue'
import { useProjectStore, type Result } from '@/stores/project'
import ResultsStep from './ResultsStep.vue'

const apps: App[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  apps.length = 0
})

function render(safetyFactor: number, weakestCause: Result['weakestCause'], outdated = false) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.result = {
    minSafetyFactor: safetyFactor,
    weakestCause,
    maxDeformation: 1,
    maxVonMises: 2,
  } as Result
  p.outdated = outdated

  const host = document.createElement('div')
  const app = createApp(ResultsStep)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  return host
}

it.each([
  ['layers', 'Will break: the layers separate.'],
  ['infill', 'Will break: the infill fails.'],
  ['material', 'Will break: the material yields.'],
] as const)('describes future failure below the safety limit for %s', (cause, expected) => {
  const host = render(0.5, cause)
  expect(host.querySelector('.safety p')!.textContent).toBe(expected)
})

it.each([
  ['layers', 2.5, 'Strong enough. At 2.5× the load, the layers separate first.'],
  ['infill', 1.5, 'Near the limit. At 1.5× the load, the infill fails first.'],
  ['material', 3, 'Strong enough. At 3× the load, the material yields first.'],
] as const)('describes the first failure above the safety limit for %s', (cause, sf, expected) => {
  const host = render(sf, cause)
  expect(host.querySelector('.safety p')!.textContent).toBe(expected)
})

it('groups the safety card, outdated note and stats in one field', () => {
  const host = render(2.5, 'material', true)
  const field = host.querySelector('.safety')!.parentElement!
  expect(host.firstElementChild).toBe(field)
  expect(field.classList).toContain('field')
  expect(Array.from(field.children).map((child) => child.tagName)).toEqual(['DIV', 'P', 'DL'])
})
