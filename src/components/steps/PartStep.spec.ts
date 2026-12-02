import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, type App } from 'vue'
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

it('imports the bracket example', async () => {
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

  host.querySelector<HTMLButtonElement>('.start')!.click()
  await vi.waitFor(() => expect(importBytes).toHaveBeenCalled())
  expect(host.querySelector('select')).toBeNull()
  expect(fetchMock).toHaveBeenCalledWith(bracketUrl)
  expect(importBytes).toHaveBeenCalledWith('bracket.stl', bytes)
})
