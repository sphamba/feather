import { readFileSync } from 'node:fs'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App, type Component } from 'vue'
import { useProjectStore, type SupportTarget } from '@/stores/project'
import type { PartMesh } from '@/core'
import ViewPort from '../ViewPort.vue'
import SupportsStep from './SupportsStep.vue'

type SelectCallback = (
  target: { type: SupportTarget['type']; id: number } | null,
  toggle?: boolean,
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
    setPointPicking() {}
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

function button(host: HTMLElement, label: string) {
  const element = Array.from(host.querySelectorAll('button')).find(
    (candidate) => candidate.textContent?.trim() === label,
  )
  expect(element, `Button ${label}`).toBeDefined()
  return element!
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

it('shows the point picking button as pressed while the mode is on', async () => {
  const { host, p } = render()
  const pick = button(host, 'Select arbitrary point')
  expect(pick.getAttribute('aria-pressed')).toBe('false')
  pick.click()
  await nextTick()
  expect(p.pickingPoint).toBe(true)
  expect(pick.getAttribute('aria-pressed')).toBe('true')
  expect(pick.parentElement!.classList).toContain('field')
  expect(readFileSync('src/components/steps/SupportsStep.vue', 'utf8')).toMatch(
    /\.btn\[aria-pressed='true'\] \{\s*border-color: var\(--ink\);\s*background: var\(--ink\);/,
  )
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await nextTick()
  expect(pick.getAttribute('aria-pressed')).toBe('false')
})

it('edits features only when enabled and closes the mode on Escape or another card', async () => {
  const { host, p } = render((project) => {
    project.addLoad('force', { type: 'face', ids: [0] })
    project.addSupport('rests', { type: 'face', ids: [2] })
  })
  const load = p.loads[0]!
  const support = p.supports[0]!

  ;(host.querySelector('[aria-label="Open Force"]') as HTMLElement).click()
  await nextTick()
  expect(p.openId).toBe(load.id)
  expect(p.selection).toEqual({ type: 'face', ids: [] })
  expect(host.querySelector('.settings')).not.toBeNull()
  p.select({ type: 'face', id: 1 }, true)
  expect(load.target).toEqual({ type: 'face', ids: [0] })
  expect(p.selection).toEqual({ type: 'face', ids: [1] })

  let edit = button(host, 'Edit features')
  edit.focus()
  expect(document.activeElement).toBe(edit)
  edit.click()
  await nextTick()
  expect(edit.getAttribute('aria-pressed')).toBe('true')
  expect(p.editingFeatures).toBe(true)
  expect(p.selection).toEqual({ type: 'face', ids: [0] })
  p.select({ type: 'face', id: 1 }, true)
  expect(load.target).toEqual({ type: 'face', ids: [0, 1] })
  p.select({ type: 'edge', id: 4 }, true)
  expect(load.target).toEqual({ type: 'edge', ids: [4] })
  p.select({ type: 'vertex', id: 6 })
  expect(load.target).toEqual({ type: 'vertex', ids: [6] })

  edit = button(host, 'Edit features')
  edit.click()
  expect(p.editingFeatures).toBe(false)
  p.select({ type: 'face', id: 5 })
  expect(load.target).toEqual({ type: 'vertex', ids: [6] })
  button(host, 'Edit features').click()
  expect(p.editingFeatures).toBe(true)

  ;(host.querySelector('[aria-label="Open Resting"]') as HTMLElement).click()
  await nextTick()
  expect(p.openId).toBe(support.id)
  expect(p.editingFeatures).toBe(false)
  expect(host.querySelector('.settings')).toBeNull()
  expect(p.selection).toEqual({ type: 'face', ids: [] })
  button(host, 'Edit features').click()
  p.select({ type: 'face', id: 3 }, true)
  await nextTick()
  expect(support.target).toEqual({ type: 'face', ids: [2, 3] })
  expect(host.querySelector('[role="alert"]')!.textContent).toBe(
    'Select exactly one face or picked points.',
  )

  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await nextTick()
  expect(p.openId).toBeNull()
  expect(p.editingFeatures).toBe(false)
  expect(host.querySelector('[role="alert"]')).toBeNull()
})

it('opens an added load with an empty selection and hides its settings when collapsed', async () => {
  const { host, p } = render((project) => {
    project.selection = { type: 'face', ids: [4] }
  })

  button(host, 'Force').click()
  await nextTick()
  const load = p.loads[0]!
  expect(p.openId).toBe(load.id)
  expect(p.editingFeatures).toBe(false)
  expect(p.selection).toEqual({ type: 'face', ids: [] })
  expect(host.querySelector('.settings')).not.toBeNull()
  expect(host.querySelectorAll('.settings .vectors input')).toHaveLength(3)
  expect(host.querySelector('.card-details')!.textContent).not.toMatch(/usage frame|Resultant/)

  button(host, 'Edit features').click()
  expect(p.selection).toEqual({ type: 'face', ids: [4] })
  ;(host.querySelector('[aria-label="Close Force"]') as HTMLElement).click()
  await nextTick()
  expect(p.openId).toBeNull()
  expect(p.editingFeatures).toBe(false)
  expect(host.querySelector('.settings')).toBeNull()
  expect(host.querySelector('[aria-label="Open Force"]')!.textContent).toContain('10 N, (0, 0, -1)')
  expect(host.querySelector('[aria-label="Open Force"]')!.textContent).toContain('1 face')
})

it('adds consecutive supports from new selections while a card stays open', async () => {
  const { host, p } = render((project) => {
    project.selection = { type: 'face', ids: [0] }
  })
  const highlights: ({ target: SupportTarget } | null)[] = []
  const listener = (event: Event) =>
    highlights.push((event as CustomEvent<(typeof highlights)[0]>).detail)
  window.addEventListener('support-highlight', listener)
  cleanups.push(() => window.removeEventListener('support-highlight', listener))

  button(host, 'Fixed').click()
  await nextTick()
  expect(p.openId).toBe(p.supports[0]!.id)
  expect(p.editingFeatures).toBe(false)
  expect(p.selection).toEqual({ type: 'face', ids: [] })
  expect(highlights[highlights.length - 1]?.target).toEqual({ type: 'face', ids: [0] })

  p.select({ type: 'face', id: 1 })
  await nextTick()
  button(host, 'Fixed').click()
  await nextTick()
  expect(p.supports.map((support) => support.target)).toEqual([
    { type: 'face', ids: [0] },
    { type: 'face', ids: [1] },
  ])
  expect(p.openId).toBe(p.supports[1]!.id)
  expect(p.selection).toEqual({ type: 'face', ids: [] })
  expect(highlights[highlights.length - 1]?.target).toEqual({ type: 'face', ids: [1] })

  ;(host.querySelector('[aria-label="Close Fixed"]') as HTMLElement).click()
  ;(host.querySelectorAll('[aria-label="Open Fixed"]')[0] as HTMLElement).click()
  await nextTick()
  expect(p.openId).toBe(p.supports[0]!.id)
  expect(highlights[highlights.length - 1]?.target).toEqual({ type: 'face', ids: [0] })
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
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(p.openId).toBeNull()
  expect(events[events.length - 1]?.color).toBe('support')
  supportHead.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
  expect(events[events.length - 1]?.color).toBe('load')

  ;(loadCard.querySelector('.target') as HTMLElement).click()
  await nextTick()
  button(loadCard as HTMLElement, 'Edit features').click()
  p.select({ type: 'edge', id: 4 })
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

it.each(['edge', 'vertex'] as const)(
  'maps the %s force radius with t squared in the part file unit',
  async (targetType) => {
    const { host, p } = render((project) => {
      project.part = {
        name: 'part.stl',
        triangles: 0,
        size: [3, 4, 12],
        mesh: {
          positions: new Float32Array([0, 0, 0, 3, 4, 12]),
          vertexPositions: new Float32Array(),
        } as PartMesh,
        bytes: new Uint8Array(),
      }
      project.unit = 'cm'
      project.addLoad('force', { type: targetType, ids: [0] })
    })
    const load = p.loads[0]!
    if (load.kind !== 'force') throw new Error('Expected a force load')
    const slider = host.querySelector<HTMLInputElement>('input[type="range"]')!
    const label = host.querySelector(`label[for="load-radius-${load.id}"]`)!
    const output = host.querySelector(`output[for="load-radius-${load.id}"]`)!

    expect(label.textContent?.trim()).toBe('Radius')
    expect(slider.min).toBe('0.01')
    expect(slider.max).toBe('1')
    expect(slider.step).toBe('0.01')
    expect(slider.getAttribute('aria-label')).toBe('Load radius')

    for (const [t, radius] of [
      [0.5, 3.25],
      [0.01, 0.0013],
      [1, 13],
    ] as const) {
      slider.value = String(t)
      slider.dispatchEvent(new Event('input'))
      await nextTick()
      const actualRadius = load.radius
      expect(actualRadius).toBeDefined()
      if (actualRadius === undefined) throw new Error('Expected a defined radius')
      expect(actualRadius).toBeCloseTo(radius)
      expect(output.textContent).toContain('cm')
    }
    expect(output.textContent?.trim()).toBe('13 cm')
  },
)

it('offers resting kinds on picked points and a radius on a fixed edge', async () => {
  const { host, p } = render((project) => {
    project.part = {
      name: 'part.stl',
      triangles: 0,
      size: [3, 4, 12],
      mesh: {
        positions: new Float32Array(),
        vertexPositions: new Float32Array(3),
        edgePositions: new Float32Array(),
        edgeIds: new Uint32Array(),
      } as PartMesh,
      bytes: new Uint8Array(),
    }
    project.points = [1, 2, 3]
    project.selection = { type: 'vertex', ids: [1] }
  })
  for (const kind of ['Resting', 'Resting (can lift)'])
    expect(button(host, kind).disabled).toBe(false)
  p.selection = { type: 'vertex', ids: [0, 1] }
  await nextTick()
  expect(button(host, 'Resting').disabled).toBe(true)

  p.addSupport('fixed', { type: 'edge', ids: [0] })
  await nextTick()
  const slider = host.querySelector<HTMLInputElement>('input[aria-label="Support radius"]')!
  slider.value = '0.5'
  slider.dispatchEvent(new Event('input'))
  expect(p.supports[0]!.radius).toBeCloseTo(3.25)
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

  viewer.select()!({ type: 'edge', id: 4 }, true)
  await nextTick()
  expect(load.target).toEqual({ type: 'face', ids: [1, 2] })
  expect(viewer.setHighlight).toHaveBeenCalledTimes(1)

  button(host, 'Edit features').click()
  viewer.select()!({ type: 'edge', id: 4 }, true)
  await nextTick()
  expect(load.target).toEqual({ type: 'edge', ids: [4] })
  expect(viewer.setHighlight).toHaveBeenLastCalledWith(
    [{ type: 'edge', id: 4, color: 'load' }],
    'Force, 10 N, (0, 0, -1), 1 edge',
  )
})
