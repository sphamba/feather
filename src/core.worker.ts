import init, { load_stl, type Part } from '@wasm'
import { toMesh, toVolumeMesh } from './mesh'

const ready = init()
let currentPart: Part | undefined

type Request = { id: number; type: 'load'; bytes: Uint8Array } | { id: number; type: 'mesh' }

async function handle(request: Request) {
  try {
    await ready
    if (request.type === 'mesh') {
      if (!currentPart) throw new Error('Import a part before you make a mesh.')
      return {
        volumeMesh: toVolumeMesh(
          currentPart.mesh((stage: string, pass: number) => {
            self.postMessage({ id: request.id, progress: { stage, pass } }, { transfer: [] })
          }),
        ),
      }
    }
    const part = load_stl(request.bytes)
    try {
      const mesh = toMesh(part, false)
      currentPart?.free()
      currentPart = part
      return { mesh }
    } catch (error) {
      part.free()
      throw error
    }
  } catch (error) {
    return { error: error instanceof Error ? error.message : String(error) }
  }
}

self.addEventListener('message', async (e: MessageEvent<Request>) => {
  const reply = await handle(e.data)
  const data = reply.mesh ?? reply.volumeMesh
  const arrays = data ? Object.values(data) : []
  const transfer = arrays.flatMap((value) =>
    ArrayBuffer.isView(value) ? [value.buffer as ArrayBuffer] : [],
  )
  self.postMessage({ id: e.data.id, ...reply }, { transfer })
})
