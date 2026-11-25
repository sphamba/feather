import init, { load_stl } from '@wasm'
import { toMesh } from './mesh'

const ready = init()

async function load(bytes: Uint8Array) {
  try {
    await ready
    return { mesh: toMesh(load_stl(bytes)) }
  } catch (e) {
    return { error: e instanceof Error ? e.message : String(e) }
  }
}

self.addEventListener('message', async (e: MessageEvent<{ id: number; bytes: Uint8Array }>) => {
  const reply = await load(e.data.bytes)
  const arrays = reply.mesh ? Object.values(reply.mesh) : []
  const transfer = arrays.flatMap((v) => (ArrayBuffer.isView(v) ? [v.buffer as ArrayBuffer] : []))
  self.postMessage({ id: e.data.id, ...reply }, { transfer })
})
