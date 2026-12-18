import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App, type Component } from 'vue'
import { useProjectStore, type SupportTarget } from '@/stores/project'
import ViewPort from '@/components/view/ViewPort.vue'
import SupportsStep from './SupportsStep.vue'

type SelectCallback = (
  target: { type: SupportTarget['type']; id: number } | null,
  toggle?: boolean,
  hit?: { point: number[] | null; screen: [number, number] },
) => void

const viewer = vi.hoisted(() => {
  let select: SelectCallback | undefined
  const setHighlight = vi.fn<(...args: unknown[]) => void>()
  class Viewer {
    constructor(_canvas: HTMLCanvasElement, onSelect: SelectCallback) {
      select = onSelect
    }
    setHighlight(...args: unknown[]) {
      setHighlight(...args)
    }
    setVolumeMesh() {}
    setShowMeshLines() {}
    setShowEdges() {}
    setPicking() {}
    setPoints() {}
    setInfillEdges() {}
    setForces() {}
    setAnchor() {}
    turnTo() {}
    setSelection() {}
    setGuidePlane() {}
    setSupportsAndLoads() {}
    setResult() {}
    setLayers = vi.fn<(...args: unknown[]) => void>()
    setModeShape() {}
    setDeformation() {}
    setResultMarkers() {}
    setSlice() {}
    dispose() {}
  }
  return { Viewer, setHighlight, select: () => select }
})

vi.mock('@/viewer/viewer', () => ({ Viewer: viewer.Viewer }))

const apps: App[] = []
const hosts: HTMLElement[] = []
const cleanups: (() => void)[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  for (const host of hosts) host.remove()
  for (const cleanup of cleanups) cleanup()
  apps.length = 0
  hosts.length = 0
  cleanups.length = 0
  viewer.setHighlight.mockClear()
  vi.unstubAllGlobals()
})

function render(
  setup?: (p: ReturnType<typeof useProjectStore>) => void,
  component: Component = SupportsStep,
) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.step = 2
  setup?.(p)

  const host = document.createElement('div')
  document.body.append(host)
  hosts.push(host)
  const app = createApp(component)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  return { host, p }
}

it('shares the hovered or focused item with the store and marks it in the list', async () => {
  const { host, p } = render((project) => {
    project.addLoad('force', { type: 'edge', ids: [1, 2] })
    project.closePick()
  })
  const id = p.loads[0]!.id
  const card = host.querySelector('.items > li')!
  const head = card.querySelector('.target')!

  card.dispatchEvent(new MouseEvent('mouseenter'))
  await nextTick()
  expect(p.hoverId).toBe(id)
  expect(card.classList).toContain('hover')
  card.dispatchEvent(new MouseEvent('mouseleave'))
  await nextTick()
  expect(p.hoverId).toBeNull()
  expect(card.classList).not.toContain('hover')

  head.dispatchEvent(new FocusEvent('focusin', { bubbles: true }))
  expect(p.hoverId).toBe(id)
  head.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
  expect(p.hoverId).toBeNull()

  p.hoverId = id
  await nextTick()
  expect(card.classList).toContain('hover')
})

it('lists supports and loads only and opens the pick dialog from a list item', async () => {
  const { host, p } = render()
  expect(host.querySelector('.items')).toBeNull()

  p.addSupport('fixed', { type: 'face', ids: [2] })
  p.addLoad('force', { type: 'face', ids: [1] })
  p.closePick()
  await nextTick()
  expect(host.querySelector('.empty')).toBeNull()
  for (const label of ['Fixed', 'Force', 'Select arbitrary point', 'Edit features'])
    expect(
      Array.from(host.querySelectorAll('button')).map((b) => b.textContent?.trim()),
    ).not.toContain(label)

  const items = [...host.querySelectorAll('.items > li .target')]
  expect(items.map((item) => item.textContent)).toEqual(['Fixed1 face', 'Force10 N · 1 face'])
  expect(items.map((item) => item.querySelector('.ico')!.className)).toEqual([
    'ico fixed',
    'ico load',
  ])
  expect(items.every((item) => item.querySelector('.ico svg'))).toBe(true)

  const shown: number[] = []
  const listener = (event: Event) => shown.push((event as CustomEvent<number>).detail)
  window.addEventListener('show-item', listener)
  cleanups.push(() => window.removeEventListener('show-item', listener))
  ;(host.querySelector('[aria-label="Open Fixed"]') as HTMLElement).click()
  await nextTick()
  expect(shown).toEqual([p.supports[0]!.id])
  expect(p.openId).toBe(p.supports[0]!.id)
  expect(p.pick).toEqual({ point: null, screen: null, choice: 'support', addMore: false })
  expect(p.selection).toEqual({ type: 'face', ids: [2] })
  expect(host.querySelector('.items > li.open [aria-label="Open Fixed"]')).not.toBeNull()

  ;(host.querySelector('[aria-label="Remove Fixed"]') as HTMLElement).click()
  await nextTick()
  expect(p.supports).toEqual([])
  expect(p.pick).toBeNull()
})

it('passes live card highlights and viewer selection changes through ViewPort', async () => {
  vi.stubGlobal('matchMedia', () => ({ matches: false }))
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  )
  const { host, p } = render(
    (project) => {
      project.addLoad('force', { type: 'face', ids: [1, 2] })
    },
    {
      components: { SupportsStep, ViewPort },
      template: '<SupportsStep /><ViewPort />',
    },
  )
  const load = p.loads[0]!
  const card = host.querySelector('.items > li')!

  card.dispatchEvent(new MouseEvent('mouseenter'))
  await nextTick()
  expect(viewer.setHighlight).toHaveBeenLastCalledWith(
    [
      { type: 'face', id: 1, color: 'load' },
      { type: 'face', id: 2, color: 'load' },
    ],
    undefined,
    undefined,
    false,
  )
  card.dispatchEvent(new MouseEvent('mouseleave'))

  viewer.select()!({ type: 'edge', id: 4 }, false, { point: [1, 2, 3], screen: [40, 50] })
  await nextTick()
  expect(load.target).toEqual({ type: 'face', ids: [1, 2] })
  expect(p.pick).toEqual({
    point: [1, 2, 3],
    pointId: 4,
    screen: [40, 50],
    choice: null,
    addMore: false,
    clicked: { target: { type: 'edge', ids: [4] }, point: [1, 2, 3], open: true },
  })
  expect(host.querySelector('[role="dialog"]')!.getAttribute('aria-label')).toBe('1 edge')

  ;(host.querySelector('[aria-label="Open Force"]') as HTMLElement).click()
  viewer.select()!({ type: 'edge', id: 4 }, true)
  await nextTick()
  expect(load.target).toEqual({ type: 'edge', ids: [4] })
  expect(viewer.setHighlight).toHaveBeenLastCalledWith(
    [{ type: 'edge', id: 4, color: 'load' }],
    undefined,
    undefined,
    false,
  )
})

it('marks a failed item in red with its reason and gives the checks an anchor', async () => {
  const { host, p } = render((project) => {
    project.addLoad('pressure', { type: 'face', ids: [1] })
    project.updateLoad(project.loads[0]!.id, { value: 0 })
    project.closePick()
  })
  const item = host.querySelector<HTMLElement>('.items > li')!
  expect(item.classList).toContain('error')
  expect(item.dataset.tip).toBe('Pressure load: Enter a value greater than zero.')

  p.updateLoad(p.loads[0]!.id, { value: 1 })
  await nextTick()
  expect(item.classList).not.toContain('error')
  expect(item.dataset.tip).toBeUndefined()
  expect(host.querySelector('#checks .checks')).not.toBeNull()
})
