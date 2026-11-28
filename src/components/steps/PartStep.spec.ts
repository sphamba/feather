import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { useProjectStore } from '@/stores/project'
import wedgeUrl from '../../../assets/wedge.stl?url'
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

it('reveals the examples and imports the selected part', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  const importBytes = vi.spyOn(p, 'importBytes').mockResolvedValue(undefined)
  const bytes = new Uint8Array([1, 2, 3, 4])
  const fetchMock = vi
    .fn<() => Promise<Pick<Response, 'arrayBuffer'>>>()
    .mockResolvedValue({ arrayBuffer: async () => bytes.buffer })
  vi.stubGlobal('fetch', fetchMock)
  const host = document.createElement('div')
  document.body.append(host)
  hosts.push(host)
  const app = createApp(PartStep)
  apps.push(app)
  app.use(pinia)
  app.mount(host)

  const button = host.querySelector('.start') as HTMLButtonElement
  expect(button.getAttribute('aria-expanded')).toBe('false')
  button.click()
  await nextTick()
  expect(button.getAttribute('aria-expanded')).toBe('true')

  const select = host.querySelector('select') as HTMLSelectElement
  expect(select.id).toBe(button.getAttribute('aria-controls'))
  expect(select.getAttribute('aria-label')).toBe('Example part')
  expect(document.activeElement).toBe(select)
  expect(
    Array.from(select.options)
      .slice(1)
      .map((option) => option.textContent),
  ).toEqual(['Bracket', 'Cube', 'Cylinder', 'Thin plate', 'Wedge', 'Teardrop'])
  expect(select.options[0]!.disabled).toBe(true)

  select.value = 'wedge.stl'
  select.dispatchEvent(new Event('change'))
  await vi.waitFor(() => expect(importBytes).toHaveBeenCalled())
  expect(fetchMock).toHaveBeenCalledWith(wedgeUrl)
  expect(importBytes).toHaveBeenCalledWith('wedge.stl', bytes)
})
