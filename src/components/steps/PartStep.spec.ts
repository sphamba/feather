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

it('imports the bracket example', async () => {
  const host = mount()
  const p = useProjectStore()
  const importBytes = vi.spyOn(p, 'importBytes').mockResolvedValue(undefined)
  const bytes = new Uint8Array([1, 2, 3, 4])
  const fetchMock = vi
    .fn<() => Promise<Pick<Response, 'arrayBuffer'>>>()
    .mockResolvedValue({ arrayBuffer: async () => bytes.buffer })
  vi.stubGlobal('fetch', fetchMock)

  host.querySelector<HTMLButtonElement>('.start')!.click()
  await vi.waitFor(() => expect(importBytes).toHaveBeenCalled())
  expect(host.querySelector('select')).toBeNull()
  expect(fetchMock).toHaveBeenCalledWith(bracketUrl)
  expect(importBytes).toHaveBeenCalledWith('bracket.stl', bytes)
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
