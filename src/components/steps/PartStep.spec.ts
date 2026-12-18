import { readFileSync } from 'node:fs'
import { strFromU8, unzipSync } from 'fflate'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { useProjectStore } from '@/stores/project'
import bracketUrl from '../../../assets/bracket.stl?url'
import PartStep from './PartStep.vue'

const apps: App[] = []
const hosts: HTMLElement[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  for (const host of hosts) host.remove()
  apps.length = 0
  hosts.length = 0
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function mount() {
  const pinia = createPinia()
  setActivePinia(pinia)
  const host = document.createElement('div')
  document.body.append(host)
  hosts.push(host)
  const app = createApp(PartStep)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  return host
}

it('opens the example part', async () => {
  const host = mount()
  const p = useProjectStore()
  const importFile = vi.spyOn(p, 'importFile').mockResolvedValue(undefined)
  const bytes = new Uint8Array([1, 2, 3, 4])
  const fetchMock = vi
    .fn<() => Promise<Pick<Response, 'arrayBuffer'>>>()
    .mockResolvedValue({ arrayBuffer: async () => bytes.buffer })
  vi.stubGlobal('fetch', fetchMock)

  host.querySelector<HTMLButtonElement>('.start')!.click()
  await vi.waitFor(() => expect(importFile).toHaveBeenCalled())
  expect(host.querySelector('select')).toBeNull()
  expect(fetchMock).toHaveBeenCalledWith(bracketUrl)
  const file = importFile.mock.calls[0]![0]
  expect(file.name).toBe('bracket.stl')
  expect(new Uint8Array(await file.arrayBuffer())).toEqual(bytes)
})

it('has example results from the current solver version', () => {
  const files = unzipSync(readFileSync('assets/simple_bracket.fea'))
  expect(JSON.parse(strFromU8(files['study.json']!)).results.solver).toBe(__SOLVER_VERSION__)
})

function setPart(repairs?: string[]) {
  const p = useProjectStore()
  p.part = {
    name: 'part.stl',
    triangles: 1,
    size: [1, 1, 1],
    mesh: {
      positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 1]),
      vertexPositions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 1]),
      repairs,
    },
  } as typeof p.part
  return p
}

function button(host: HTMLElement, text: string) {
  return [...host.querySelectorAll('button')].find((b) => b.textContent?.trim() === text)
}

function smallFaces(host: HTMLElement) {
  return host.querySelector<HTMLDetailsElement>('details.fold')!
}

async function setOpen(details: HTMLDetailsElement, open: boolean) {
  details.open = open
  await new Promise((resolve) => details.addEventListener('toggle', resolve, { once: true }))
}

it('shows the simplify section with the small faces details and the restore button', async () => {
  const host = mount()
  const p = setPart()
  await nextTick()
  expect(host.textContent).toContain('Original geometry')
  const details = smallFaces(host)
  expect(details.querySelector('summary')!.textContent?.trim()).toBe('Delete small faces')
  expect(details.open).toBe(false)
  const restore = button(host, 'Restore original geometry')!
  expect(details.contains(restore)).toBe(false)
  expect(restore.disabled).toBe(true)
  expect(host.querySelector('input[type="checkbox"]')).toBeNull()

  p.geometryEdited = true
  await nextTick()
  expect(restore.disabled).toBe(false)
  const restoreGeometry = vi.spyOn(p, 'restoreGeometry').mockResolvedValue(undefined)
  restore.click()
  expect(restoreGeometry).toHaveBeenCalledOnce()
})

it('restores the original part from the File subsection after a shape optimization', async () => {
  const host = mount()
  const p = setPart()
  await nextTick()
  expect(button(host, 'Restore the original part')).toBeUndefined()

  p.optimized = { wallVolume: 1, coreVolume: 1, infill: 0.2, target: 0.7, reached: 0.7 }
  await nextTick()
  const restore = button(host, 'Restore the original part')!
  expect(restore.closest('details')!.querySelector('input[accept=".stl,.fea"]')).not.toBeNull()
  const restoreOriginal = vi.spyOn(p, 'restoreOriginal').mockResolvedValue(undefined)
  restore.click()
  expect(restoreOriginal).toHaveBeenCalledOnce()

  p.solve.running = true
  await nextTick()
  expect(restore.disabled).toBe(true)
})

it('turns the small faces mode on and off with the details and sends the small faces to Delete', async () => {
  const host = mount()
  const p = setPart()
  await nextTick()
  p.faceSizes = new Float64Array([0.01, 1, 0.2, 0.5])
  const details = smallFaces(host)

  await setOpen(details, true)
  expect(p.showSmallFaces).toBe(true)
  const slider = details.querySelector<HTMLInputElement>('#simplify-size')!
  expect(slider).not.toBeNull()
  expect(host.textContent).toContain('The 3D view shows the faces that Delete removes.')
  slider.value = '0.5'
  slider.dispatchEvent(new Event('input'))
  await nextTick()
  expect(p.smallFaces).toEqual([0, 2])
  const deleteFaces = vi.spyOn(p, 'deleteFaces').mockResolvedValue(undefined)
  button(host, 'Delete')!.click()
  expect(deleteFaces).toHaveBeenCalledExactlyOnceWith([0, 2])

  await setOpen(details, false)
  expect(p.showSmallFaces).toBe(false)
  expect(host.textContent).toContain('Click faces in the 3D view to delete them.')
})

it('collapses the details when the store turns the small faces mode off', async () => {
  const host = mount()
  const p = setPart()
  await nextTick()
  p.faceSizes = new Float64Array([0.01])
  const details = smallFaces(host)
  await setOpen(details, true)
  expect(p.showSmallFaces).toBe(true)

  vi.spyOn(p, 'deleteFaces').mockImplementation(async () => {
    p.showSmallFaces = false
  })
  button(host, 'Delete')!.click()
  await vi.waitFor(() => expect(details.open).toBe(false))
  expect(p.showSmallFaces).toBe(false)
})

it('does not expand the details while the geometry simplifies', async () => {
  const host = mount()
  const p = setPart()
  p.simplifying = true
  await nextTick()
  const details = smallFaces(host)
  details.querySelector('summary')!.click()
  await nextTick()
  expect(details.open).toBe(false)
  expect(p.showSmallFaces).toBe(false)
})

it('shows a spinner while the geometry simplifies', async () => {
  const host = mount()
  const p = setPart()
  p.simplifying = true
  await nextTick()
  const status = host.querySelector('[role="status"]')!
  expect(status.querySelector('.spinner')).not.toBeNull()
  expect(status.textContent?.trim()).toBe('Simplifying geometry…')

  p.simplifying = false
  await nextTick()
  expect(host.querySelector('.spinner')).toBeNull()
})

it('hides the example when the browser is offline', async () => {
  const onLine = vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(false)
  const host = mount()
  expect(host.querySelector('.start')).toBeNull()

  onLine.mockReturnValue(true)
  window.dispatchEvent(new Event('online'))
  await nextTick()
  expect(host.querySelector('.start')).not.toBeNull()

  onLine.mockReturnValue(false)
  window.dispatchEvent(new Event('offline'))
  await nextTick()
  expect(host.querySelector('.start')).toBeNull()
})

it('lists the STL repairs below the part file', async () => {
  const host = mount()
  setPart()
  await nextTick()
  expect(host.querySelector('[aria-label="STL repairs"]')).toBeNull()

  setPart(['Removed 12 triangles with no area.', 'Closed 2 holes.'])
  await nextTick()
  expect(host.querySelector('[aria-label="STL repairs"]')!.textContent!.trim()).toBe(
    'Removed 12 triangles with no area. Closed 2 holes.',
  )
})
