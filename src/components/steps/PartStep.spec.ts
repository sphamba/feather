import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { useProjectStore } from '@/stores/project'
import exampleUrl from '../../../assets/simple_bracket.fea?url'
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

it('opens the example study', async () => {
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
  expect(fetchMock).toHaveBeenCalledWith(exampleUrl)
  const file = importFile.mock.calls[0]![0]
  expect(file.name).toBe('simple_bracket.fea')
  expect(new Uint8Array(await file.arrayBuffer())).toEqual(bytes)
})

function setPart() {
  const p = useProjectStore()
  p.part = {
    name: 'part.stl',
    triangles: 1,
    size: [1, 1, 1],
    mesh: {
      positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 1]),
      vertexPositions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 1]),
    },
  } as typeof p.part
  return p
}

function button(host: HTMLElement, text: string) {
  return [...host.querySelectorAll('button')].find((b) => b.textContent?.trim() === text)
}

it('shows the simplify section with the two buttons', async () => {
  const host = mount()
  const p = setPart()
  await nextTick()
  expect(host.textContent).toContain('Simplify geometry')
  expect(button(host, 'Delete small faces')).toBeDefined()
  const restore = button(host, 'Restore original geometry')!
  expect(restore.disabled).toBe(true)
  expect(host.querySelector('input[type="checkbox"]')).toBeNull()

  p.geometryEdited = true
  await nextTick()
  expect(restore.disabled).toBe(false)
  const restoreGeometry = vi.spyOn(p, 'restoreGeometry').mockResolvedValue(undefined)
  restore.click()
  expect(restoreGeometry).toHaveBeenCalledOnce()
})

it('shows the slider and sends the faces below the slider size to Delete', async () => {
  const host = mount()
  const p = setPart()
  await nextTick()
  p.faceSizes = new Float64Array([0.01, 1, 0.2, 0.5])
  expect(host.querySelector('#simplify-size')).toBeNull()
  expect(button(host, 'Delete')).toBeUndefined()

  button(host, 'Delete small faces')!.click()
  await vi.waitFor(() => expect(host.querySelector('#simplify-size')).not.toBeNull())
  expect(host.textContent).toContain('The supports and the loads are cleared.')
  const slider = host.querySelector<HTMLInputElement>('#simplify-size')!
  slider.value = '0.5'
  slider.dispatchEvent(new Event('input'))
  await nextTick()
  expect(p.smallFaces).toEqual([0, 2])
  const deleteFaces = vi.spyOn(p, 'deleteFaces').mockResolvedValue(undefined)
  button(host, 'Delete')!.click()
  expect(deleteFaces).toHaveBeenCalledExactlyOnceWith([0, 2])

  button(host, 'Delete small faces')!.click()
  await vi.waitFor(() => expect(host.querySelector('#simplify-size')).toBeNull())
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
