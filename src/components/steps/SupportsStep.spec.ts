import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App, type Component } from 'vue'
import { useProjectStore, type SupportTarget } from '@/stores/project'
import ViewPort from '../ViewPort.vue'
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
    setPicking() {}
    setPoints() {}
    setAnchor() {}
    setSelection() {}
    setSupportsAndLoads() {}
    setOpenFaces() {}
    setResult() {}
    setLayers = vi.fn<(...args: unknown[]) => void>()
    setBuckling() {}
    setDeformation() {}
    setResultMarker() {}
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

it('emits the viewer highlight contract on hover and keeps focus highlighting inside a card', () => {
  const { host } = render((p) => {
    p.addLoad('force', { type: 'edge', ids: [1, 2] })
    p.updateLoad(p.loads[0]!.id, { vector: [0, 3, -4] })
    p.openId = null
  })
  const events: ({
    target: SupportTarget
    text: string
    color: 'support' | 'load'
  } | null)[] = []
  const listener = (event: Event) => events.push((event as CustomEvent<(typeof events)[0]>).detail)
  window.addEventListener('support-highlight', listener)
  cleanups.push(() => window.removeEventListener('support-highlight', listener))
  const card = host.querySelector('.items > li')!
  const head = card.querySelector('.target')!
  const remove = card.querySelector('.x')!

  card.dispatchEvent(new MouseEvent('mouseenter'))
  expect(events[events.length - 1]).toEqual({
    target: { type: 'edge', ids: [1, 2] },
    text: 'Force, 5 N, (0, 0.6, -0.8), 2 edges',
    color: 'load',
  })
  card.dispatchEvent(new MouseEvent('mouseleave'))
  expect(events[events.length - 1]).toBeNull()

  head.dispatchEvent(new FocusEvent('focusin', { bubbles: true }))
  expect(events).toHaveLength(3)
  head.dispatchEvent(new FocusEvent('focusout', { bubbles: true, relatedTarget: remove }))
  expect(events).toHaveLength(3)
  remove.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
  expect(events[events.length - 1]).toBeNull()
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

  ;(host.querySelector('[aria-label="Open Fixed"]') as HTMLElement).click()
  await nextTick()
  expect(p.openId).toBe(p.supports[0]!.id)
  expect(p.pick).toEqual({ point: null, screen: null, choice: 'support', addMore: false })
  expect(p.selection).toEqual({ type: 'face', ids: [2] })
  expect(host.querySelector('.items > li.open [aria-label="Open Fixed"]')).not.toBeNull()

  ;(host.querySelector('[aria-label="Remove Fixed"]') as HTMLElement).click()
  await nextTick()
  expect(p.supports).toEqual([])
  expect(p.pick).toBeNull()
})

it('restores the remaining interaction, refreshes an active target and clears removed cards', async () => {
  const { host, p } = render((project) => {
    project.addSupport('fixed', { type: 'face', ids: [2] })
    project.addLoad('force', { type: 'face', ids: [1] })
  })
  const support = p.supports[0]!
  const load = p.loads[0]!
  const supportCard = host.querySelectorAll('.items')[0]!.firstElementChild!
  const loadCard = host.querySelectorAll('.items')[1]!.firstElementChild!
  const supportHead = supportCard.querySelector('.target')!
  const events: ({
    target: SupportTarget
    text: string
    color: 'support' | 'load'
  } | null)[] = []
  const listener = (event: Event) => events.push((event as CustomEvent<(typeof events)[0]>).detail)
  window.addEventListener('support-highlight', listener)
  cleanups.push(() => window.removeEventListener('support-highlight', listener))

  loadCard.dispatchEvent(new MouseEvent('mouseenter'))
  supportHead.dispatchEvent(new FocusEvent('focusin', { bubbles: true }))
  expect(events[events.length - 1]?.color).toBe('support')
  loadCard.dispatchEvent(new MouseEvent('mouseleave'))
  expect(events[events.length - 1]?.color).toBe('support')
  supportHead.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
  expect(events[events.length - 1]?.color).toBe('load')

  loadCard.dispatchEvent(new MouseEvent('mouseenter'))
  supportHead.dispatchEvent(new FocusEvent('focusin', { bubbles: true }))
  p.closePick()
  expect(p.openId).toBeNull()
  expect(events[events.length - 1]?.color).toBe('support')
  supportHead.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
  expect(events[events.length - 1]?.color).toBe('load')

  ;(loadCard.querySelector('.target') as HTMLElement).click()
  await nextTick()
  p.select({ type: 'edge', id: 4 }, true)
  expect(events[events.length - 1]).toEqual({
    target: { type: 'edge', ids: [4] },
    text: 'Force, 10 N, (0, 0, -1), 1 edge',
    color: 'load',
  })
  p.removeLoad(load.id)
  expect(events[events.length - 1]).toBeNull()

  supportHead.dispatchEvent(new FocusEvent('focusin', { bubbles: true }))
  p.removeSupport(support.id)
  expect(events[events.length - 1]).toBeNull()
})

it('passes live card highlights and viewer selection changes through ViewPort', async () => {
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
  expect(viewer.setHighlight).toHaveBeenLastCalledWith(
    [
      { type: 'face', id: 1, color: 'load' },
      { type: 'face', id: 2, color: 'load' },
    ],
    'Force, 10 N, (0, 0, -1), 2 faces',
  )

  viewer.select()!({ type: 'edge', id: 4 }, false, { point: [1, 2, 3], screen: [40, 50] })
  await nextTick()
  expect(load.target).toEqual({ type: 'face', ids: [1, 2] })
  expect(p.pick).toEqual({ point: [1, 2, 3], screen: [40, 50], choice: null, addMore: false })
  expect(host.querySelector('[role="dialog"]')!.getAttribute('aria-label')).toBe('1 edge')

  ;(host.querySelector('[aria-label="Open Force"]') as HTMLElement).click()
  viewer.select()!({ type: 'edge', id: 4 }, true)
  await nextTick()
  expect(load.target).toEqual({ type: 'edge', ids: [4] })
  expect(viewer.setHighlight).toHaveBeenLastCalledWith(
    [{ type: 'edge', id: 4, color: 'load' }],
    'Force, 10 N, (0, 0, -1), 1 edge',
  )
})
