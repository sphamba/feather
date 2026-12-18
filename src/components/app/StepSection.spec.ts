import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { useProjectStore, type Result } from '@/stores/project'
import StepSection from './StepSection.vue'

vi.mock('@/components/steps/PartStep.vue', () => ({
  default: { template: '<div data-panel="part" />' },
}))
vi.mock('@/components/steps/MaterialStep.vue', () => ({
  default: { template: '<div data-panel="material" />' },
}))
vi.mock('@/components/steps/SupportsStep.vue', () => ({
  default: { template: '<div data-panel="supports" />' },
}))
vi.mock('@/components/steps/SolveStep.vue', () => ({
  default: { template: '<div data-panel="solve" />' },
}))
vi.mock('@/components/steps/ResultsStep.vue', () => ({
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

function mountSection(setup: (p: ReturnType<typeof useProjectStore>) => void) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  setup(p)
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp(StepSection, { picking: false })
  mounted.push({ app, host })
  app.use(pinia)
  app.mount(host)
  return host
}

it('shows the full step title, existing help, and only the current panel', () => {
  const host = mountSection((p) => {
    p.step = 1
  })

  expect(host.querySelector('h2')!.textContent).toBe('Material & print')
  expect(host.querySelector('.lead')!.textContent).toBe(
    'Filament and slicer settings. Interfaces between layers are weak.',
  )
  expect(host.querySelector('h2')!.closest('.step-scroll')).toBeNull()
  expect(host.querySelector('.lead')!.closest('.step-scroll')).not.toBeNull()
  expect(host.querySelectorAll('[data-panel]')).toHaveLength(1)
  expect(host.querySelector('[data-panel="material"]')).not.toBeNull()
})

it('resets scroll on a step change and shows the separator only below the top', async () => {
  const host = mountSection((p) => {
    p.step = 0
  })
  const p = useProjectStore()
  const scroll = host.querySelector<HTMLDivElement>('.step-scroll')!

  scroll.scrollTop = 20
  scroll.dispatchEvent(new Event('scroll'))
  await nextTick()
  expect(scroll.classList).toContain('scrolled')

  p.step = 1
  await nextTick()
  expect(scroll.scrollTop).toBe(0)
  expect(scroll.classList).not.toContain('scrolled')

  scroll.scrollTop = 10
  scroll.dispatchEvent(new Event('scroll'))
  await nextTick()
  expect(scroll.classList).toContain('scrolled')

  scroll.scrollTop = 0
  scroll.dispatchEvent(new Event('scroll'))
  await nextTick()
  expect(scroll.classList).not.toContain('scrolled')
})

it('shows the solve percentage status', () => {
  const host = mountSection((p) => {
    p.step = 3
    p.solve.running = true
    p.solve.progress = 0.426
  })

  expect(host.querySelector('[role="status"]')!.textContent).toBe('Solving, 43 %')
  expect(host.querySelector('[role="status"]')!.closest('.step-scroll')).not.toBeNull()
})

it('shows the outdated status on Solve and Results and the restore button on all steps', () => {
  for (const step of [1, 3, 4]) {
    const host = mountSection((p) => {
      p.step = step
      p.result = {} as Result
      p.solvedSetup = '{}'
    })

    expect(host.querySelector('[role="status"]')?.textContent).toBe(
      step < 3
        ? undefined
        : 'Outdated: the settings changed after the last simulation. Run it again, or restore the solved settings.',
    )
    expect(host.querySelector('.step-heading button')!.textContent!.trim()).toBe(
      'Restore solved settings',
    )
  }
})

it('shows the Results outdated status while a new simulation runs', () => {
  const host = mountSection((p) => {
    p.step = 4
    p.result = {} as Result
    p.solvedSetup = '{}'
    p.solve.running = true
  })

  expect(host.querySelector('[role="status"]')!.textContent).toBe(
    'Outdated: a new simulation is in progress.',
  )
  expect(host.querySelector<HTMLButtonElement>('.step-heading button')!.disabled).toBe(true)
})
