import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { useProjectStore } from '@/stores/project'
import SolveStep from './SolveStep.vue'

const askConfirm = vi.hoisted(() => vi.fn<(options: unknown) => Promise<boolean>>())
vi.mock('@/dialog', () => ({ askConfirm }))

const mounted: { app: App; host: HTMLElement }[] = []

afterEach(() => {
  for (const { app, host } of mounted) {
    app.unmount()
    host.remove()
  }
  mounted.length = 0
  askConfirm.mockReset()
  vi.restoreAllMocks()
})

function mountSolveStep() {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp(SolveStep)
  mounted.push({ app, host })
  app.use(pinia)
  app.mount(host)
  return { p, host }
}

function solveSwitch(host: HTMLElement, label: string) {
  return Array.from(host.querySelectorAll<HTMLInputElement>('input[role="switch"]')).find(
    (input) => input.parentElement!.textContent!.trim() === label,
  )!
}

function button(host: HTMLElement, label: string) {
  return Array.from(host.querySelectorAll<HTMLButtonElement>('button')).find(
    (item) => item.textContent!.trim() === label,
  )!
}

const switches = [
  { label: 'Large rotations', mode: 'largeRotation', state: 'largeRotation' },
  { label: 'Large strain', mode: 'largeStrain', state: 'largeStrain' },
  { label: 'Plasticity', mode: 'plasticity', state: 'plasticity' },
  { label: 'Buckling', mode: 'buckling', state: 'bucklingEnabled' },
] as const

it.each(switches)(
  'turns $label on and off with real input clicks',
  async ({ label, mode, state }) => {
    const { p, host } = mountSolveStep()
    const input = solveSwitch(host, label)
    const setSolveMode = vi.spyOn(p, 'setSolveMode')

    expect(input.checked).toBe(false)
    input.click()
    expect(input.checked).toBe(true)
    expect(setSolveMode).toHaveBeenLastCalledWith(mode, true)
    await nextTick()
    expect(p[state]).toBe(true)

    input.click()
    expect(input.checked).toBe(false)
    expect(setSolveMode).toHaveBeenLastCalledWith(mode, false)
    await nextTick()
    expect(p[state]).toBe(false)
  },
)

it.each(switches)(
  'restores $label in the DOM when study deletion is cancelled',
  async ({ label, state }) => {
    const { p, host } = mountSolveStep()
    const entry = {
      tets: 1,
      nodes: 10,
      stress: 1,
      safetyFactor: 2,
      at: [0, 0, 0] as [number, number, number],
    }
    p.study = [entry, { ...entry, tets: 2 }]
    askConfirm.mockResolvedValueOnce(false)
    const input = solveSwitch(host, label)

    input.click()
    expect(input.checked).toBe(true)
    expect(askConfirm).toHaveBeenCalledOnce()
    await vi.waitFor(() => expect(input.checked).toBe(false))
    expect(p[state]).toBe(false)
  },
)

it('includes large rotations in large strain and disables the rotation switch', async () => {
  const { p, host } = mountSolveStep()
  const rotations = solveSwitch(host, 'Large rotations')

  p.largeStrain = true
  await nextTick()

  expect(rotations.checked).toBe(true)
  expect(rotations.disabled).toBe(true)
  expect(rotations.parentElement!.nextElementSibling!.textContent).toBe(
    'Large strain includes large rotations.',
  )
})

it('hands off from static solve progress to buckling progress and Stop', async () => {
  const { p, host } = mountSolveStep()
  const stopSolve = vi.spyOn(p, 'stopSolve').mockImplementation(() => {})
  const stopBuckling = vi.spyOn(p, 'stopBuckling').mockImplementation(() => {})
  p.solve.running = true
  p.solve.progress = 0.2
  p.solve.stage = 'Solving'
  p.bucklingCheck.running = true
  p.bucklingCheck.progress = 0.65
  p.bucklingCheck.stage = 'Buckling modes'
  p.bucklingCheck.error = 'Buckling failed.'
  await nextTick()

  let bars = host.querySelectorAll<HTMLElement>('[role="progressbar"]')
  expect(bars).toHaveLength(1)
  expect(bars[0]!.getAttribute('aria-valuenow')).toBe('65')
  expect(bars[0]!.querySelector('i')!.style.width).toBe('65%')
  expect(host.textContent).toContain('Buckling modes')
  expect(host.querySelector('[role="alert"]')!.textContent).toBe('Buckling failed.')
  expect(button(host, 'Run simulation').disabled).toBe(true)
  button(host, 'Stop').click()
  expect(stopBuckling).toHaveBeenCalledOnce()
  expect(stopSolve).not.toHaveBeenCalled()

  p.bucklingCheck.running = false
  await nextTick()
  bars = host.querySelectorAll<HTMLElement>('[role="progressbar"]')
  expect(bars).toHaveLength(1)
  expect(bars[0]!.getAttribute('aria-valuenow')).toBe('20')
  expect(host.textContent).toContain('Solving')
  button(host, 'Stop').click()
  expect(stopSolve).toHaveBeenCalledOnce()
})
