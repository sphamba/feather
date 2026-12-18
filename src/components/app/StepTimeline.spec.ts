import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { useProjectStore } from '@/stores/project'
import StepTimeline from './StepTimeline.vue'

const mounted: { app: App; host: HTMLElement }[] = []

afterEach(() => {
  for (const { app, host } of mounted) {
    app.unmount()
    host.remove()
  }
  mounted.length = 0
  vi.restoreAllMocks()
})

function mountTimeline(setup?: (p: ReturnType<typeof useProjectStore>) => void, peek = false) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  setup?.(p)
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp(StepTimeline, { peek })
  mounted.push({ app, host })
  app.use(pinia)
  app.mount(host)
  return { p, host }
}

function steps(host: HTMLElement) {
  return Array.from(host.querySelectorAll<HTMLElement>('.timeline > li'))
}

function stepButtons(host: HTMLElement) {
  return Array.from(host.querySelectorAll<HTMLButtonElement>('.timeline button'))
}

function overrideSupportChecks(
  p: ReturnType<typeof useProjectStore>,
  checks: { ok: boolean; text: string }[],
) {
  Object.defineProperty(p, 'supportChecks', { configurable: true, value: checks })
}

function setPart(p: ReturnType<typeof useProjectStore>) {
  p.part = {
    name: 'Part',
    triangles: 0,
    size: [1, 1, 1],
    bytes: new Uint8Array(),
    mesh: {
      positions: new Float32Array(),
      normals: new Float32Array(),
      indices: new Uint32Array(),
      faceIds: new Uint32Array(),
      edgePositions: new Float32Array(),
      edgeIds: new Uint32Array(),
      triangleFace: new Uint32Array(),
      vertexPositions: new Float32Array(),
      faceCount: 0,
      edgeCount: 0,
    },
  }
}

it('renders five navigation buttons with short labels, current state, and no popover', () => {
  const { host } = mountTimeline((p) => {
    p.step = 1
  })
  const items = steps(host)
  const buttons = stepButtons(host)

  expect(buttons).toHaveLength(5)
  expect(Array.from(host.querySelectorAll('.short-label'), (label) => label.textContent)).toEqual([
    'Part',
    'Material',
    'Loads',
    'Solve',
    'Results',
  ])
  expect(items[1]!.classList).toContain('current')
  expect(items[1]!.getAttribute('aria-current')).toBeNull()
  expect(buttons[1]!.getAttribute('aria-current')).toBe('step')
  expect(host.querySelectorAll('[aria-current="step"]')).toHaveLength(1)
  expect(items[0]!.querySelector('.badge.done')!.textContent).toBe('✓')
  expect(host.querySelector('.pop')).toBeNull()
  expect(host.querySelector('dl')).toBeNull()
})

it('shows failed and running badges with accessible state text', async () => {
  const { p, host } = mountTimeline((project) => {
    project.step = 2
    project.addSupport('fixed', { type: 'face', ids: [] })
  })
  expect(steps(host)[2]!.querySelector('.badge.failed')!.textContent).toBe('×')

  p.step = 3
  p.solve.error = 'The solve failed.'
  await nextTick()
  expect(steps(host)[3]!.querySelector('.badge.failed')!.textContent).toBe('×')

  p.supports = []
  p.solve.error = ''
  p.solve.running = true
  await nextTick()
  expect(steps(host)[3]!.querySelector('.badge.spinner')).not.toBeNull()
  expect(stepButtons(host)[3]!.getAttribute('aria-label')).toContain('In progress')
})

it('disables Material without a part and supplies the tooltip and accessible reason', () => {
  const { host } = mountTimeline()
  const material = steps(host)[1]!

  expect(stepButtons(host)[1]!.disabled).toBe(true)
  expect(material.dataset.tip).toBe('Import a part first.')
  expect(stepButtons(host)[1]!.getAttribute('aria-label')).toBe(
    'Material & print, step 2 of 5, Not done. Import a part first.',
  )
})

it('uses a failed support check as the disabled Solve reason', () => {
  const { host } = mountTimeline((p) => {
    setPart(p)
    overrideSupportChecks(p, [
      { ok: true, text: 'At least one support is set.' },
      { ok: true, text: 'At least one load is set.' },
      { ok: false, text: 'The part can turn around Z.' },
      { ok: true, text: 'No load is on a fixed face.' },
    ])
    vi.spyOn(p, 'canGo').mockReturnValue(false)
  })

  expect(stepButtons(host)[3]!.disabled).toBe(true)
  expect(steps(host)[3]!.dataset.tip).toBe('The part can turn around Z.')
  expect(stepButtons(host)[3]!.getAttribute('aria-label')).toContain('The part can turn around Z.')
})

it('disables Results without a result and supplies a reason after valid support checks', () => {
  const { host } = mountTimeline((p) => {
    setPart(p)
    overrideSupportChecks(p, [{ ok: true, text: 'The setup is valid.' }])
    vi.spyOn(p, 'canGo').mockReturnValue(false)
  })

  expect(stepButtons(host)[4]!.disabled).toBe(true)
  expect(steps(host)[4]!.dataset.tip).toBe('Run a simulation first.')
  expect(stepButtons(host)[4]!.getAttribute('aria-label')).toContain('Run a simulation first.')
})

it('shows solve and buckling progress only in the mobile peek', async () => {
  const { p, host } = mountTimeline((project) => {
    project.solve.running = true
    project.solve.progress = 0.2
    project.bucklingCheck.running = true
    project.bucklingCheck.progress = 0.65
  }, true)

  let bar = host.querySelector<HTMLElement>('.peek-progress')!
  expect(bar.getAttribute('aria-valuenow')).toBe('65')
  expect(bar.getAttribute('aria-label')).toBe('Buckling progress')
  expect(bar.querySelector('i')!.style.width).toBe('65%')

  p.bucklingCheck.running = false
  await nextTick()
  bar = host.querySelector<HTMLElement>('.peek-progress')!
  expect(bar.getAttribute('aria-valuenow')).toBe('20')
  expect(bar.getAttribute('aria-label')).toBe('Solve progress')
  expect(bar.querySelector('i')!.style.width).toBe('20%')

  const full = mountTimeline((project) => {
    project.solve.running = true
  })
  expect(full.host.querySelector('.peek-progress')).toBeNull()
})

it('calls goTo for a reachable step', () => {
  const { p, host } = mountTimeline((project) => {
    vi.spyOn(project, 'canGo').mockReturnValue(true)
  })
  const goTo = vi.spyOn(p, 'goTo').mockResolvedValue()

  stepButtons(host)[1]!.click()
  expect(goTo).toHaveBeenCalledWith(1)
})

it('shows the spinner on the current step while a large mesh uploads', async () => {
  const { p, host } = mountTimeline(setPart)
  p.step = 1
  p.uploadingMesh = true
  await nextTick()
  expect(steps(host).map((step) => !!step.querySelector('.badge.spinner'))).toEqual([
    false,
    true,
    false,
    false,
    false,
  ])

  p.uploadingMesh = false
  await nextTick()
  expect(host.querySelector('.badge.spinner')).toBeNull()
})
