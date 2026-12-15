import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { openStudyId } from '@/storage'
import { useProjectStore } from '@/stores/project'
import AppRoot from './App.vue'

vi.mock('./components/ViewPort.vue', () => ({
  __esModule: true,
  default: { template: '<section aria-label="3D1 view" />' },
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

const media = vi.hoisted(() => ({
  matches: false,
  addEventListener: vi.fn<(type: string, listener: (event: MediaQueryListEvent) => void) => void>(),
  removeEventListener:
    vi.fn<(type: string, listener: (event: MediaQueryListEvent) => void) => void>(),
}))

const mounted: { app: App; host: HTMLElement }[] = []
const cleanups: (() => void)[] = []

beforeEach(async () => {
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      observe() {}
      disconnect() {}
    },
  )
  vi.stubGlobal('matchMedia', (query: string) => {
    return {
      matches: media.matches,
      media: query,
      addEventListener: media.addEventListener,
      removeEventListener: media.removeEventListener,
    } as unknown as MediaQueryList
  })
  // Loads the lazy workbench components once, so that later mounts render them at once.
  const { host } = mountApp(false)
  await vi.dynamicImportSettled()
  await settle()
  mounted.pop()!.app.unmount()
  host.remove()
})

afterEach(() => {
  for (const { app, host } of mounted) {
    app.unmount()
    host.remove()
  }
  for (const cleanup of cleanups) cleanup()
  mounted.length = 0
  cleanups.length = 0
  media.matches = false
  media.addEventListener.mockClear()
  media.removeEventListener.mockClear()
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function mountApp(mobile: boolean, setup?: (p: ReturnType<typeof useProjectStore>) => void) {
  media.matches = mobile
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  Object.defineProperty(p, 'part', { configurable: true, value: { name: 'bracket.stl' } })
  p.studiesLoading = false
  setup?.(p)
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp(AppRoot)
  mounted.push({ app, host })
  app.use(pinia)
  app.mount(host)
  return {
    p,
    host,
    drawer: host.querySelector<HTMLElement>('.drawer')!,
    handle: host.querySelector<HTMLButtonElement>('.drawer-handle')!,
  }
}

async function settle() {
  await nextTick()
  await nextTick()
}

function prepareDrag(drawer: HTMLElement, handle: HTMLButtonElement) {
  Object.defineProperty(drawer, 'offsetHeight', { configurable: true, value: 588 })
  handle.setPointerCapture = vi.fn<(pointerId: number) => void>()
  handle.hasPointerCapture = vi.fn<(pointerId: number) => boolean>(() => true)
  handle.releasePointerCapture = vi.fn<(pointerId: number) => void>()
  let now = 0
  vi.spyOn(performance, 'now').mockImplementation(() => now)
  return (time: number) => {
    now = time
  }
}

function pointer(type: string, clientY: number) {
  const event = new Event(type, { bubbles: true, cancelable: true }) as PointerEvent
  Object.assign(event, { pointerId: 1, isPrimary: true, button: 0, clientY })
  return event
}

it('renders one logo, one timeline, and one current panel without an app header', () => {
  const { host } = mountApp(false, (p) => {
    p.step = 1
  })

  expect(host.querySelector(':scope > header')).toBeNull()
  expect(host.querySelectorAll('.brand')).toHaveLength(1)
  expect(host.querySelectorAll('.brand h1')).toHaveLength(1)
  expect(host.querySelector('.brand h1')!.textContent).toBe('FEAther')
  expect(host.querySelector('main.shell')).not.toBeNull()
  expect(host.querySelectorAll('.timeline')).toHaveLength(1)
  expect(host.querySelectorAll('[data-panel]')).toHaveLength(1)
  expect(host.querySelector('[data-panel="material"]')).not.toBeNull()
  expect(host.querySelector('.step-section h2')!.textContent).toBe('Material & print')
})

it('navigates from the folded timeline without opening the mobile drawer', async () => {
  const { p, host, drawer, handle } = mountApp(true, (project) => {
    vi.spyOn(project, 'canGo').mockReturnValue(true)
  })
  const goTo = vi.spyOn(p, 'goTo').mockResolvedValue()
  const content = host.querySelector<HTMLElement>('#drawer-content')!

  expect(host.querySelectorAll('.timeline-nav .timeline')).toHaveLength(1)
  expect(host.querySelectorAll('.timeline-nav button')).toHaveLength(5)
  expect(host.querySelector('.peek .step-actions')).toBeNull()
  expect(host.querySelector('.peek .btn')).toBeNull()

  host.querySelectorAll<HTMLButtonElement>('.timeline-nav button')[1]!.click()
  await settle()
  expect(goTo).toHaveBeenCalledWith(1)
  expect(drawer.classList).not.toContain('open')
  expect(content.hasAttribute('inert')).toBe(true)

  handle.click()
  await settle()
  expect(host.querySelector('#drawer-content .step-actions')).not.toBeNull()
})

it('opens the closed mobile drawer on a tap on the current step only', async () => {
  const { p, host, drawer, handle } = mountApp(true, (project) => {
    project.step = 1
    vi.spyOn(project, 'canGo').mockReturnValue(true)
  })
  const goTo = vi.spyOn(p, 'goTo').mockResolvedValue()
  const steps = host.querySelectorAll<HTMLButtonElement>('.timeline-nav button')

  steps[2]!.click()
  await settle()
  expect(goTo).toHaveBeenCalledWith(2)
  expect(drawer.classList).not.toContain('open')

  steps[1]!.click()
  await settle()
  expect(drawer.classList).toContain('open')
  expect(document.activeElement).toBe(handle)

  steps[0]!.focus()
  steps[1]!.click()
  await settle()
  expect(drawer.classList).toContain('open')
  expect(document.activeElement).toBe(steps[0])

  steps[2]!.click()
  await settle()
  expect(drawer.classList).toContain('open')
})

it('does not open the drawer on a tap on the current step on desktop', async () => {
  const { host, drawer } = mountApp(false, (project) => {
    project.step = 1
  })

  host.querySelectorAll<HTMLButtonElement>('.timeline-nav button')[1]!.click()
  await settle()
  expect(drawer.classList).not.toContain('open')
})

it('opens by handle, updates modal state, and focuses the handle', async () => {
  const { host, drawer, handle } = mountApp(true)
  const view = host.querySelector<HTMLElement>('.view')!
  const brand = host.querySelector<HTMLElement>('.brand')!
  const content = host.querySelector<HTMLElement>('#drawer-content')!
  expect(handle.getAttribute('aria-expanded')).toBe('false')
  expect(content.hasAttribute('inert')).toBe(true)

  handle.click()
  await settle()

  expect(handle.getAttribute('aria-expanded')).toBe('true')
  expect(document.activeElement).toBe(handle)
  expect(drawer.classList).toContain('open')
  expect(drawer.getAttribute('role')).toBe('dialog')
  expect(drawer.getAttribute('aria-modal')).toBe('true')
  expect(content.hasAttribute('inert')).toBe(false)
  expect(view.hasAttribute('inert')).toBe(true)
  expect(brand.hasAttribute('inert')).toBe(true)
  expect(host.querySelector('.backdrop')).not.toBeNull()
})

it.each(['handle', 'backdrop', 'Escape'])('closes by %s and returns focus', async (method) => {
  const { host, drawer, handle } = mountApp(true)
  handle.click()
  await settle()

  if (method === 'handle') handle.click()
  else if (method === 'backdrop') host.querySelector<HTMLElement>('.backdrop')!.click()
  else
    drawer.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
    )
  await settle()

  expect(drawer.classList).not.toContain('open')
  expect(handle.getAttribute('aria-expanded')).toBe('false')
  expect(document.activeElement).toBe(handle)
  expect(host.querySelector('.backdrop')).toBeNull()
  expect(host.querySelector('.view')!.hasAttribute('inert')).toBe(false)
  expect(host.querySelector('#drawer-content')!.hasAttribute('inert')).toBe(true)
})

it('prevents default and stops propagation when Escape closes the drawer', async () => {
  const { drawer, handle } = mountApp(true)
  handle.click()
  await settle()
  const parentListener = vi.fn<(event: KeyboardEvent) => void>()
  drawer.parentElement!.addEventListener('keydown', parentListener)
  const event = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })

  drawer.dispatchEvent(event)
  await settle()

  expect(event.defaultPrevented).toBe(true)
  expect(parentListener).not.toHaveBeenCalled()
})

it('wraps Tab and Shift+Tab inside the open mobile drawer', async () => {
  const { drawer, handle } = mountApp(true)
  handle.click()
  await settle()
  const items = [
    handle,
    ...drawer.querySelectorAll<HTMLButtonElement>('#drawer-content button:not([disabled])'),
  ]
  for (const item of items)
    Object.defineProperty(item, 'getClientRects', { value: () => ({ length: 1 }) })
  const last = items[items.length - 1]!

  last.focus()
  drawer.dispatchEvent(
    new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }),
  )
  expect(document.activeElement).toBe(handle)

  handle.focus()
  drawer.dispatchEvent(
    new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true, cancelable: true }),
  )
  expect(document.activeElement).toBe(last)
})

it('opens on a long slow swipe up and closes on a long slow swipe down', async () => {
  const { drawer, handle } = mountApp(true)
  const setTime = prepareDrag(drawer, handle)

  handle.dispatchEvent(pointer('pointerdown', 500))
  setTime(500)
  handle.dispatchEvent(pointer('pointermove', 350))
  setTime(1000)
  handle.dispatchEvent(pointer('pointerup', 200))
  await settle()
  expect(drawer.classList).toContain('open')

  setTime(2000)
  handle.dispatchEvent(pointer('pointerdown', 200))
  setTime(2500)
  handle.dispatchEvent(pointer('pointermove', 350))
  setTime(3000)
  handle.dispatchEvent(pointer('pointerup', 500))
  await settle()
  expect(drawer.classList).not.toContain('open')
})

it('opens on a short fast swipe even below the distance threshold', async () => {
  const { drawer, handle } = mountApp(true)
  const setTime = prepareDrag(drawer, handle)

  handle.dispatchEvent(pointer('pointerdown', 300))
  setTime(10)
  handle.dispatchEvent(pointer('pointerup', 280))
  await settle()

  expect(drawer.classList).toContain('open')
})

it('does not toggle again when a drag produces a click', async () => {
  vi.useFakeTimers()
  const { drawer, handle } = mountApp(true)
  const setTime = prepareDrag(drawer, handle)
  handle.dispatchEvent(pointer('pointerdown', 300))
  setTime(100)
  handle.dispatchEvent(pointer('pointerup', 200))
  await settle()
  expect(drawer.classList).toContain('open')

  handle.click()
  await settle()
  expect(drawer.classList).toContain('open')
  vi.runAllTimers()
})

it('replaces the drawer with the pick sheet on mobile and keeps the view usable', async () => {
  const { p, host, drawer, handle } = mountApp(true, (project) => {
    project.step = 2
  })
  expect(host.querySelector('.view')!.hasAttribute('inert')).toBe(false)

  p.select({ type: 'face', id: 0 })
  await settle()
  expect(p.pick).not.toBeNull()
  expect(drawer.style.display).toBe('none')
  expect(host.querySelector('.view')!.hasAttribute('inert')).toBe(false)

  p.closePick()
  await settle()
  expect(drawer.style.display).toBe('')
  handle.click()
  await settle()
  expect(drawer.getAttribute('role')).toBe('dialog')
  p.select({ type: 'face', id: 0 })
  await settle()
  expect(drawer.style.display).toBe('none')
  expect(drawer.getAttribute('role')).toBeNull()
  expect(host.querySelector('.backdrop')).toBeNull()
  expect(host.querySelector('.view')!.hasAttribute('inert')).toBe(false)
})

it('collapses for result picking and sends false when Done picking reopens', async () => {
  const { host, drawer, handle } = mountApp(true, (p) => {
    p.step = 4
  })
  const details: boolean[] = []
  const listener = (event: Event) => details.push((event as CustomEvent<boolean>).detail)
  window.addEventListener('result-pick-mode', listener)
  cleanups.push(() => window.removeEventListener('result-pick-mode', listener))
  handle.click()
  await settle()

  window.dispatchEvent(new CustomEvent('result-pick-mode', { detail: true }))
  await settle()
  expect(drawer.classList).not.toContain('open')
  expect(document.activeElement).toBe(handle)
  expect(host.querySelector('.peek .done-picking')).toBeNull()

  handle.click()
  await settle()
  host.querySelector<HTMLButtonElement>('#drawer-content .done-picking')!.click()
  await settle()
  expect(details).toEqual([true, false])
  expect(drawer.classList).toContain('open')
})

it('shows the mobile status chip in step 2 and opens the drawer at Checks', async () => {
  const scroll = vi.fn<() => void>()
  const { p, host, handle } = mountApp(true, (project) => {
    project.step = 2
    Object.defineProperty(project, 'part', { configurable: true, value: {} })
  })
  const checks = host.appendChild(document.createElement('div'))
  checks.id = 'checks'
  checks.scrollIntoView = scroll
  const chip = host.querySelector<HTMLButtonElement>('.chip')!
  expect(chip.classList).toContain('fail')
  expect(chip.textContent!.trim()).toBe('3 problems stop Solve')

  chip.click()
  await settle()
  expect(handle.getAttribute('aria-expanded')).toBe('true')
  expect(scroll).toHaveBeenCalledOnce()
  expect(host.querySelector('.chip')).toBeNull()

  handle.click()
  Object.defineProperty(p, 'supportChecks', { configurable: true, value: [{ ok: true }] })
  p.loads = [
    { id: 1, kind: 'force', unit: 'N', vector: [0, 0, -206], target: { type: 'face', ids: [0] } },
  ]
  await settle()
  expect(host.querySelector('.chip')!.textContent!.trim()).toBe('✓ Ready · 206 N total')
  p.select({ type: 'face', id: 0 })
  await settle()
  expect(host.querySelector('.chip')).toBeNull()
})

it('shows the save status in the sidebar on desktop, at the top right of the screen on mobile, and no safety factor chip', () => {
  for (const mobile of [false, true]) {
    const { host, drawer } = mountApp(mobile, (project) => {
      Object.defineProperty(project, 'saveStatus', { configurable: true, value: 'saved' })
      project.step = 4
      project.result = { minSafetyFactor: 1.3, warnings: [], fields: {} } as never
    })
    const status = host.querySelectorAll('.save-status')
    expect(status).toHaveLength(1)
    expect(drawer.contains(status[0]!)).toBe(!mobile)
    expect(host.querySelector('.chip')).toBeNull()
  }
})

it('shows the start page when no study is open', () => {
  const { host } = mountApp(false, (p) => {
    Object.defineProperty(p, 'part', { configurable: true, value: null })
  })

  expect(host.querySelector('main.shell')).toBeNull()
  expect(host.querySelector('.hero h1')!.textContent).toBe(
    'Finite Element Analysis in your browser, lightweight and free',
  )
  expect(host.querySelector('.empty strong')!.textContent).toBe('No studies yet')
})

it('goes back to the start page from the brand and keeps the study', async () => {
  const { p, host } = mountApp(false, (p) => {
    p.studies = [
      {
        id: 'a',
        name: 'bracket',
        date: Date.now(),
        thumbnail: '',
        summary: { meta: '', supports: '', loads: '', cause: '', failed: false, safety: null },
      },
    ]
    p.studyId = 'a'
  })
  const deleteStudy = vi.spyOn(p, 'deleteStudy')

  host.querySelector<HTMLAnchorElement>('.brand')!.click()
  await settle()
  expect(host.querySelector('main.shell')).toBeNull()
  expect(host.querySelector('.study .name')!.textContent!.trim()).toBe('bracket')
  expect(openStudyId()).toBeNull()

  host.querySelector<HTMLButtonElement>('.study .name')!.click()
  await vi.waitFor(() => expect(host.querySelector('main.shell')).not.toBeNull())
  expect(openStudyId()).toBe('a')
  expect(deleteStudy).not.toHaveBeenCalled()
})
