import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { useProjectStore } from '@/stores/project'
import SolveStep from './SolveStep.vue'

const apps: App[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  apps.length = 0
  vi.restoreAllMocks()
})

function solveSwitch(host: HTMLElement, label: string) {
  return Array.from(host.querySelectorAll<HTMLInputElement>('input[role="switch"]')).find(
    (input) => input.parentElement!.textContent!.trim() === label,
  )!
}

it('includes large rotations in large strain and disables the rotation switch', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  const host = document.createElement('div')
  const app = createApp(SolveStep)
  apps.push(app)
  app.use(pinia)
  app.mount(host)

  const rotations = solveSwitch(host, 'Large rotations')
  const strain = solveSwitch(host, 'Large strain')
  const plasticity = solveSwitch(host, 'Plasticity')
  expect(rotations.checked).toBe(false)
  expect(strain.checked).toBe(false)
  expect(plasticity.checked).toBe(false)

  p.largeStrain = true
  await nextTick()

  expect(rotations.checked).toBe(true)
  expect(rotations.disabled).toBe(true)
  expect(rotations.parentElement!.nextElementSibling!.textContent).toBe(
    'Large strain includes large rotations.',
  )
  expect(plasticity.checked).toBe(false)
  expect(plasticity.disabled).toBe(false)

  const setSolveMode = vi.spyOn(p, 'setSolveMode')
  strain.click()
  expect(setSolveMode).toHaveBeenCalledWith('largeStrain', false)
  plasticity.click()
  expect(setSolveMode).toHaveBeenCalledWith('plasticity', true)
})
