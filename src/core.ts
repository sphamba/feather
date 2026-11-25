import type { PartMesh } from './mesh'

export type { PartMesh } from './mesh'

type Pending = { resolve: (mesh: PartMesh) => void; reject: (error: Error) => void }

const pending = new Map<number, Pending>()
let worker: Worker | undefined
let nextId = 0

function start() {
  const w = new Worker(new URL('./core.worker.ts', import.meta.url), { type: 'module' })
  w.addEventListener(
    'message',
    ({ data }: MessageEvent<{ id: number; mesh?: PartMesh; error?: string }>) => {
      const p = pending.get(data.id)
      pending.delete(data.id)
      if (data.mesh) p?.resolve(data.mesh)
      else p?.reject(new Error(data.error))
    },
  )
  w.addEventListener('error', (e) => {
    for (const p of pending.values()) p.reject(new Error(e.message || 'The core did not start'))
    pending.clear()
  })
  return w
}

export function loadStl(bytes: Uint8Array): Promise<PartMesh> {
  worker ??= start()
  const id = nextId++
  worker.postMessage({ id, bytes }, [bytes.buffer as ArrayBuffer])
  return new Promise((resolve, reject) => pending.set(id, { resolve, reject }))
}
