import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { useProjectStore } from '@/stores/project'
import StepActions from './StepActions.vue'

const mounted: { app: App; host: HTMLElement }[] = []

afterEach(() => {
  for (const { app, host } of mounted) {
    app.unmount()
    host.remove()
  }
  mounted.length = 0
  vi.restoreAllMocks()
})

function mountActions(
  step = 0,
  props: Record<string, unknown> = {},
  setup?: (p: ReturnType<typeof useProjectStore>) => void,
) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.step = step
  setup?.(p)
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp(StepActions, props)
  mounted.push({ app, host })
  app.use(pinia)
  app.mount(host)
  return { p, host }
}

function button(host: HTMLElement, label: string) {
  return Array.from(host.querySelectorAll<HTMLButtonElement>('button')).find(
    (candidate) => candidate.textContent?.trim() === label,
  )
}

function enableSolve(p: ReturnType<typeof useProjectStore>) {
  Object.defineProperty(p, 'canSolve', { configurable: true, value: true })
}

it.each([
  { step: 0, labels: ['Back to studies', 'Next'] },
  { step: 1, labels: ['Back', 'Next'] },
  { step: 2, labels: ['Back', 'Next'] },
  { step: 3, labels: ['Back', 'Run simulation'] },
  { step: 4, labels: ['Back', 'Back to studies'] },
])('shows the correct actions for step $step', ({ step, labels }) => {
  const { host } = mountActions(step)

  expect(
    Array.from(host.querySelectorAll('button')).map((item) => item.textContent!.trim()),
  ).toEqual(labels)
})

it.each([false, true])('disables Next when canGo is $enabled', (enabled) => {
  const { host } = mountActions(1, {}, (p) => vi.spyOn(p, 'canGo').mockReturnValue(enabled))

  expect(button(host, 'Next')!.disabled).toBe(!enabled)
})

it('clicks Back, Next, Run simulation, Back to studies, and Done picking', () => {
  const { p, host } = mountActions(1, {}, (project) =>
    vi.spyOn(project, 'canGo').mockReturnValue(true),
  )
  const goTo = vi.spyOn(p, 'goTo').mockResolvedValue()

  button(host, 'Back')!.click()
  button(host, 'Next')!.click()
  expect(goTo).toHaveBeenNthCalledWith(1, 0)
  expect(goTo).toHaveBeenNthCalledWith(2, 2)

  const solve = mountActions(3, {}, enableSolve)
  const runSolve = vi.spyOn(solve.p, 'runSolve').mockResolvedValue()
  button(solve.host, 'Run simulation')!.click()
  expect(runSolve).toHaveBeenCalledOnce()

  const home = vi.fn<() => void>()
  button(mountActions(0, { onHome: home }).host, 'Back to studies')!.click()
  button(mountActions(4, { onHome: home }).host, 'Back to studies')!.click()
  expect(home).toHaveBeenCalledTimes(2)

  const donePicking = vi.fn<() => void>()
  const picking = mountActions(2, { picking: true, onDonePicking: donePicking })
  button(picking.host, 'Done picking')!.click()
  expect(donePicking).toHaveBeenCalledOnce()
})

it('uses the existing Run simulation disabled rule', async () => {
  const { p, host } = mountActions(3, {}, enableSolve)
  const run = button(host, 'Run simulation')!
  expect(run.disabled).toBe(false)

  p.meshing = true
  await nextTick()
  expect(run.disabled).toBe(true)
  p.meshing = false
  p.solve.running = true
  await nextTick()
  expect(run.disabled).toBe(true)
  p.solve.running = false
  p.bucklingCheck.running = true
  await nextTick()
  expect(run.disabled).toBe(true)
  p.bucklingCheck.running = false
  await nextTick()
  expect(run.disabled).toBe(false)
})

it('keeps Back in the full bar while Solve runs', () => {
  const { host } = mountActions(3, {}, (p) => {
    p.solve.running = true
  })

  expect(button(host, 'Back')).toBeDefined()
})

it('shows the vibration progress and stops the vibration check', async () => {
  const { p, host } = mountActions(3)
  const stopModal = vi.spyOn(p, 'stopModal').mockImplementation(() => {})
  const stopBuckling = vi.spyOn(p, 'stopBuckling').mockImplementation(() => {})
  p.solve.running = true
  p.modalCheck.running = true
  p.modalCheck.progress = 0.4
  p.modalCheck.stage = 'Mode 3 of 3'
  await nextTick()

  const bar = host.querySelector<HTMLElement>('[role="progressbar"]')!
  expect(bar.getAttribute('aria-label')).toBe('Vibration progress')
  expect(bar.getAttribute('aria-valuenow')).toBe('40')
  expect(host.querySelector('.run-status')!.textContent).toBe('Mode 3 of 3')
  button(host, 'Stop')!.click()
  expect(stopModal).toHaveBeenCalledOnce()
  expect(stopBuckling).not.toHaveBeenCalled()
})

it('hands off from static solve progress to buckling progress and Stop', async () => {
  const { p, host } = mountActions(3)
  const stopSolve = vi.spyOn(p, 'stopSolve').mockImplementation(() => {})
  const stopBuckling = vi.spyOn(p, 'stopBuckling').mockImplementation(() => {})
  p.solve.running = true
  p.solve.progress = 0.2
  p.solve.stage = 'Solving'
  p.bucklingCheck.running = true
  p.bucklingCheck.progress = 0.65
  p.bucklingCheck.stage = 'Buckling modes'
  await nextTick()

  let bars = host.querySelectorAll<HTMLElement>('[role="progressbar"]')
  expect(bars).toHaveLength(1)
  expect(button(host, 'Back')).toBeDefined()
  expect(bars[0]!.getAttribute('aria-valuenow')).toBe('65')
  expect(bars[0]!.getAttribute('aria-label')).toBe('Buckling progress')
  expect(bars[0]!.querySelector('i')!.style.width).toBe('65%')
  expect(host.querySelector('.run-status')!.textContent).toBe('Buckling modes')
  expect(button(host, 'Run simulation')!.disabled).toBe(true)
  button(host, 'Stop')!.click()
  expect(stopBuckling).toHaveBeenCalledOnce()
  expect(stopSolve).not.toHaveBeenCalled()

  p.bucklingCheck.running = false
  await nextTick()
  bars = host.querySelectorAll<HTMLElement>('[role="progressbar"]')
  expect(bars).toHaveLength(1)
  expect(bars[0]!.getAttribute('aria-valuenow')).toBe('20')
  expect(bars[0]!.getAttribute('aria-label')).toBe('Solve progress')
  expect(host.textContent).toContain('Solving')
  button(host, 'Stop')!.click()
  expect(stopSolve).toHaveBeenCalledOnce()
})

it('shows Stop without a second progress bar while a mesh is made', async () => {
  const { p, host } = mountActions(3)
  const stopSolve = vi.spyOn(p, 'stopSolve').mockImplementation(() => {})
  p.meshing = true
  await nextTick()

  expect(host.querySelector('[role="progressbar"]')).toBeNull()
  button(host, 'Stop')!.click()
  expect(stopSolve).toHaveBeenCalledOnce()
})

it('names the failed checks next to the disabled Next and asks to show them', async () => {
  const showChecks = vi.fn<() => void>()
  const { p, host } = mountActions(2, { onShowChecks: showChecks }, (project) => {
    Object.defineProperty(project, 'part', { configurable: true, value: {} })
    Object.defineProperty(project, 'supportChecks', {
      configurable: true,
      value: [{ ok: false }, { ok: true }],
    })
  })
  const reason = host.querySelector<HTMLButtonElement>('.reason')!
  expect(reason.textContent!.trim()).toBe('1 problem stops Solve ▸')
  expect(button(host, 'Next')!.disabled).toBe(true)
  reason.click()
  expect(showChecks).toHaveBeenCalledOnce()

  Object.defineProperty(p, 'supportChecks', {
    configurable: true,
    value: [{ ok: false }, { ok: false }],
  })
  p.step = 1
  await nextTick()
  expect(host.querySelector('.reason')).toBeNull()
})
