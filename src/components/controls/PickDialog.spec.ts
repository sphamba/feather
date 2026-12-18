import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import type { PartMesh } from '@/engine/core'
import { useProjectStore, type SupportTarget } from '@/stores/project'
import PickDialog from './PickDialog.vue'

const apps: App[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  apps.length = 0
  document.body.replaceChildren()
})

function render(
  target: { type: SupportTarget['type']; id: number },
  point: number[] | null = null,
) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.part = {
    name: 'part.stl',
    triangles: 1,
    size: [3, 4, 12],
    mesh: {
      positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 1]),
      indices: new Uint32Array([0, 1, 2]),
      triangleFace: new Uint32Array([0]),
      faceCount: 1,
      vertexPositions: new Float32Array(3),
      edgePositions: new Float32Array([0, 0, 0, 1, 0, 0]),
      edgeIds: new Uint32Array([0, 0]),
      faceIds: new Uint32Array([0, 0, 0]),
      normals: new Float32Array([0, -1, 1, 0, -1, 1, 0, -1, 1]),
    } as PartMesh,
    bytes: new Uint8Array(),
  }
  p.step = 2
  p.select(target, false, { point, screen: [10, 10] })
  const host = document.createElement('div')
  document.body.append(host)
  const app = createApp(PickDialog)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  const button = (text: string) => {
    const found = Array.from(host.querySelectorAll('button')).find((element) =>
      element.textContent?.trim().startsWith(text),
    )
    expect(found, `Button ${text}`).toBeDefined()
    return found!
  }
  return { host, p, button }
}

it('asks Support or Load first, creates live and closes with Done, Cancel, Delete or Esc', async () => {
  const { host, p, button } = render({ type: 'face', id: 0 })
  expect(host.querySelector('[role="dialog"]')!.getAttribute('aria-label')).toBe('1 face')
  expect(document.activeElement).toBe(button('Support'))

  button('Support').click()
  await nextTick()
  expect(host.querySelector('header')!.textContent).toContain('· Support')
  host.querySelector<HTMLButtonElement>('[aria-label="Back"]')!.click()
  await nextTick()
  button('Support').click()
  await nextTick()
  expect(p.supports).toEqual([])
  button('Fixed').click()
  await nextTick()
  expect(p.supports).toMatchObject([{ kind: 'fixed', target: { type: 'face', ids: [0] } }])
  expect(host.querySelector('[aria-label="Back"]')).toBeNull()
  button('Resting (can lift)').click()
  expect(p.supports).toMatchObject([{ kind: 'lift' }])
  button('Done').click()
  expect(p.pick).toBeNull()
  expect(p.supports).toHaveLength(1)

  p.openItem(p.supports[0]!.id)
  await nextTick()
  expect(button('Delete').className).toBe('btn small danger')
  button('Delete').click()
  expect(p.supports).toEqual([])
  expect(p.pick).toBeNull()

  p.select({ type: 'face', id: 0 })
  await nextTick()
  button('Cancel').click()
  expect(p.pick).toBeNull()
  p.select({ type: 'face', id: 0 })
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(p.pick).toBeNull()
})

it('shows the Part step Delete as a danger button', async () => {
  const { p, button } = render({ type: 'face', id: 0 })
  p.closePick()
  p.step = 0
  p.select({ type: 'face', id: 0 })
  await nextTick()
  expect(button('Delete').className).toBe('btn small danger')
})

it('disables Pressure and Normal off faces and maps the force radius with t squared', async () => {
  const { host, p, button } = render({ type: 'edge', id: 0 })
  button('Load').click()
  await nextTick()
  expect(button('Pressure').disabled).toBe(true)
  expect(button('Pressure').dataset.tip).toBe('Pressure needs a face.')
  button('Force').click()
  await nextTick()
  const load = p.loads[0]!
  expect(load).toMatchObject({ kind: 'force', vector: [0, 0, -10], radius: 0.025 * 13 })
  const vector = () => (p.loads[0]!.kind === 'force' ? p.loads[0]!.vector.map((v) => v + 0) : [])
  expect(host.textContent).toContain('Direction ↓ −Z')
  expect(button('⊥ Normal').disabled).toBe(true)
  expect(button('⊥ Normal').dataset.tip).toBe('Normal needs a face.')

  expect(button('−Z').getAttribute('aria-pressed')).toBe('true')
  expect(button('⇅ Flip').hasAttribute('aria-pressed')).toBe(false)
  button('−X').click()
  await nextTick()
  expect(vector()).toEqual([-10, 0, 0])
  expect(host.textContent).toContain('Direction −X')
  button('⇅ Flip').click()
  await nextTick()
  expect(vector()).toEqual([10, 0, 0])
  expect(button('+X').getAttribute('aria-pressed')).toBe('true')
  expect(button('⇅ Flip').hasAttribute('aria-pressed')).toBe(false)
  button('+Y').click()
  expect(vector()).toEqual([0, 10, 0])

  const slider = host.querySelector<HTMLInputElement>('input[type="range"]')!
  expect(slider.min).toBe('0.01')
  slider.value = '0.5'
  slider.dispatchEvent(new Event('input'))
  expect(p.loads[0]!.kind === 'force' && p.loads[0]!.radius).toBeCloseTo(3.25)
  const radius = host.querySelector<HTMLInputElement>('#pick-radius')!
  radius.value = '0'
  radius.dispatchEvent(new Event('change'))
  expect(p.loads[0]!.kind === 'force' && p.loads[0]!.radius).toBeCloseTo(3.25)
})

it('adds a force at once with Load off faces and no load on a face', async () => {
  for (const type of ['edge', 'vertex'] as const) {
    const { host, p, button } = render({ type, id: 0 })
    button('Load').click()
    await nextTick()
    expect(p.loads).toMatchObject([{ kind: 'force', target: { type, ids: [0] } }])
    expect(host.querySelector('#pick-value')).not.toBeNull()
    expect(button('Force').getAttribute('aria-pressed')).toBe('true')
    expect(button('Pressure').disabled).toBe(true)
    button('Done')
  }
  const { p, button } = render({ type: 'face', id: 0 })
  button('Load').click()
  await nextTick()
  expect(p.loads).toHaveLength(0)
})

it('sets the inward face normal and switches the load kind on a face', async () => {
  const { p, button } = render({ type: 'face', id: 0 })
  button('Load').click()
  await nextTick()
  button('Pressure').click()
  await nextTick()
  expect(p.loads[0]).toMatchObject({ kind: 'pressure', value: 100, unit: 'kPa', sense: 'push' })
  button('Force').click()
  await nextTick()
  button('⇅ Flip').click()
  await nextTick()
  button('⊥ Normal').click()
  await nextTick()
  const load = p.loads[0]!
  if (load.kind !== 'force') throw new Error('Expected a force')
  expect(load.vector[0]).toBeCloseTo(0)
  expect(load.vector[1]).toBeCloseTo(10 / Math.SQRT2)
  expect(load.vector[2]).toBeCloseTo(-10 / Math.SQRT2)
  expect(button('⊥ Normal').getAttribute('aria-pressed')).toBe('true')
  button('Custom X, Y, Z').click()
  await nextTick()
  expect(document.querySelectorAll('.vectors input')).toHaveLength(3)
})

it('asks for the clicked face or edge or the clicked point first', async () => {
  for (const type of ['face', 'edge'] as const) {
    const { host, p, button } = render({ type, id: 0 }, [1, 2, 3])
    expect(document.activeElement).toBe(button(`Select ${type}`))
    expect(host.textContent).toContain('Select clicked point')
    expect(host.querySelector('[aria-label="Back"]')).toBeNull()
    button(`Select ${type}`).click()
    await nextTick()
    expect(p.selection).toEqual({ type, ids: [0] })
    expect(host.querySelector('[role="dialog"]')!.getAttribute('aria-label')).toBe(`1 ${type}`)
    expect(button('Support')).toBeDefined()
    host.querySelector<HTMLButtonElement>('[aria-label="Back"]')!.click()
    await nextTick()
    expect(document.activeElement).toBe(button(`Select ${type}`))
  }
})

it('does not ask for the target at a vertex, without a point or in a multi-selection', async () => {
  for (const [type, point] of [
    ['vertex', [1, 2, 3]],
    ['face', null],
  ] as const) {
    const { host, button } = render({ type, id: 0 }, point && [...point])
    expect(host.textContent).not.toContain('Select clicked point')
    expect(document.activeElement).toBe(button('Support'))
  }
  const { host, p, button } = render({ type: 'face', id: 0 }, [1, 2, 3])
  p.select({ type: 'face', id: 1 }, true, { point: [4, 5, 6], screen: [10, 10] })
  await nextTick()
  expect(p.selection).toEqual({ type: 'face', ids: [0, 1] })
  expect(host.textContent).not.toContain('Select clicked point')
  expect(button('Support')).toBeDefined()
  expect(host.querySelector('[aria-label="Back"]')).toBeNull()
})

it('uses only the clicked point, allows resting on points and toggles Add more', async () => {
  const { host, p, button } = render({ type: 'edge', id: 0 }, [1, 2, 3])
  button('Select clicked point').click()
  await nextTick()
  expect(p.points).toEqual([1, 2, 3])
  expect(p.selection).toEqual({ type: 'vertex', ids: [1] })
  expect(host.querySelector('[role="dialog"]')!.getAttribute('aria-label')).toBe('1 point')
  button('Load').click()
  await nextTick()
  expect(p.loads[0]!.target).toEqual({ type: 'vertex', ids: [1] })
  expect(button('Pressure').disabled).toBe(true)
  button('Delete').click()
  await nextTick()

  const second = render({ type: 'edge', id: 0 }, [1, 2, 3])
  second.button('Select clicked point').click()
  await nextTick()
  second.button('Support').click()
  await nextTick()
  expect(second.button('Resting').disabled).toBe(false)
  second.button('Fixed').click()
  await nextTick()
  expect(second.p.supports[0]!.target).toEqual({ type: 'vertex', ids: [1] })
  expect(second.host.querySelector<HTMLInputElement>('input[type="range"]')!.min).toBe('0')

  second.button('Add more').click()
  await nextTick()
  expect(second.p.pick!.addMore).toBe(true)
  expect(second.button('Add more').getAttribute('aria-pressed')).toBe('true')
})

it('changes the target to the other choice after Back and keeps no unused point', async () => {
  const { host, p, button } = render({ type: 'edge', id: 0 }, [1, 2, 3])
  button('Select clicked point').click()
  await nextTick()
  expect(p.points).toEqual([1, 2, 3])
  host.querySelector<HTMLButtonElement>('[aria-label="Back"]')!.click()
  await nextTick()
  expect(p.selection).toEqual({ type: 'edge', ids: [0] })
  expect(p.points).toEqual([])
  button('Select edge').click()
  await nextTick()
  button('Support').click()
  await nextTick()
  expect(button('Resting').disabled).toBe(true)
  expect(button('Resting').dataset.tip).toBe('Resting needs faces or picked points.')
  button('Fixed').click()
  expect(p.supports[0]!.target).toEqual({ type: 'edge', ids: [0] })
  expect(p.points).toEqual([])

  const again = render({ type: 'face', id: 0 }, [1, 2, 3])
  again.button('Select face').click()
  await nextTick()
  again.host.querySelector<HTMLButtonElement>('[aria-label="Back"]')!.click()
  await nextTick()
  again.button('Select clicked point').click()
  await nextTick()
  expect(again.p.selection).toEqual({ type: 'vertex', ids: [1] })
  expect(again.p.points).toEqual([1, 2, 3])
})

it('picks only faces for contact side B and asks for them until there is one', async () => {
  const { host, p, button } = render({ type: 'edge', id: 0 })
  button('Support').click()
  await nextTick()
  button('Contact').click()
  await nextTick()
  expect(host.querySelector('.error')!.textContent).toBe(
    'Select at least one face for contact side B.',
  )
  expect(button('Pick faces').getAttribute('aria-pressed')).toBe('false')
  button('Pick faces').click()
  await nextTick()
  expect(p.pick!.sideB).toBe(true)
  p.select({ type: 'edge', id: 0 })
  p.select({ type: 'face', id: 0 })
  await nextTick()
  expect(p.supports).toMatchObject([
    { kind: 'contact', target: { type: 'edge', ids: [0] }, bFaces: [0] },
  ])
  expect(host.querySelector('.error')).toBeNull()
  expect(host.textContent).toContain('1 face')
  button('Done').click()
  await nextTick()
  expect(p.pick!.sideB).toBe(false)
  p.select({ type: 'face', id: 0 }, true)
  expect(p.supports[0]!.bFaces).toEqual([0])
})

it('offers both resting kinds for two faces', async () => {
  const { p, button } = render({ type: 'face', id: 0 })
  p.select({ type: 'face', id: 1 }, true)
  button('Support').click()
  await nextTick()
  for (const kind of ['Resting', 'Resting (can lift)']) expect(button(kind).disabled).toBe(false)
  button('Resting (can lift)').click()
  await nextTick()
  expect(p.supports).toMatchObject([{ kind: 'lift', target: { type: 'face', ids: [0, 1] } }])
})

async function enterValue(kind: 'Force' | 'Pressure') {
  const { host, p, button } = render({ type: 'face', id: 0 })
  button('Load').click()
  await nextTick()
  button(kind).click()
  await nextTick()
  const update = vi.spyOn(p, 'updateLoad')
  const enter = (value: string, isComposing = false) => {
    const input = host.querySelector<HTMLInputElement>('#pick-value')!
    input.value = value
    const event = new KeyboardEvent('keydown', { key: 'Enter', isComposing, cancelable: true })
    input.dispatchEvent(event)
    return { input, event }
  }
  return { p, update, enter }
}

it('applies the force value one time with Enter and closes only if it is valid', async () => {
  const { p, update, enter } = await enterValue('Force')
  expect(enter('0').input.value).toBe('10')
  enter('25', true)
  expect(p.pick).not.toBeNull()
  expect(update).not.toHaveBeenCalled()
  expect(enter('25').event.defaultPrevented).toBe(true)
  expect(update).toHaveBeenCalledOnce()
  expect(p.loads[0]).toMatchObject({ kind: 'force', vector: [0, 0, -25] })
  expect(p.pick).toBeNull()
})

it('applies the pressure value one time with Enter and closes only if it is valid', async () => {
  const { p, update, enter } = await enterValue('Pressure')
  expect(enter('-1').input.value).toBe('100')
  enter('250', true)
  expect(p.pick).not.toBeNull()
  expect(update).not.toHaveBeenCalled()
  expect(enter('250').event.defaultPrevented).toBe(true)
  expect(update).toHaveBeenCalledOnce()
  expect(p.loads[0]).toMatchObject({ kind: 'pressure', value: 250 })
  expect(p.pick).toBeNull()
})
