import { readFileSync } from 'node:fs'
import { initSync, load_stl } from '@wasm'
import { createPinia, setActivePinia } from 'pinia'
import { beforeAll, expect, it, vi } from 'vitest'
import { toMesh } from '@/model/mesh'
import { useProjectStore } from './project'

type Listener = (event: { data: unknown }) => void

/** Like the core worker, it keeps the last loaded part and works on it. */
class FakeWorker {
  bytes?: Uint8Array
  listeners: Listener[] = []
  addEventListener(type: string, listener: Listener) {
    if (type === 'message') this.listeners.push(listener)
  }
  postMessage(message: { id: number; type: string; bytes?: Uint8Array }) {
    if (message.type === 'load') this.bytes = message.bytes
    const data = { id: message.id, mesh: toMesh(load_stl(this.bytes!)) }
    queueMicrotask(() => this.listeners.forEach((listener) => listener({ data })))
  }
  terminate() {}
}
vi.stubGlobal('Worker', FakeWorker)

beforeAll(() => initSync({ module: readFileSync('crates/core/pkg/feather_core_bg.wasm') }))

const stl = (name: string) => new Uint8Array(readFileSync(`crates/core/tests/data/${name}`))

it('changes the geometry of the main app after the start-page example loads its part', async () => {
  setActivePinia(createPinia())
  const main = useProjectStore()
  setActivePinia(createPinia())
  const example = useProjectStore()
  await main.importBytes('cube.stl', stl('cube_ascii.stl'))
  await example.importBytes('cylinder.stl', stl('cylinder.stl'))
  await main.deleteFaces([0])
  expect(main.simplifyError).toBe('')
  expect(main.part!.mesh.indices.length).toBe(main.part!.triangles * 3)
})
