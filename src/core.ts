import type { GeneratedMesh, PartMesh } from './mesh'

export type { GeneratedMesh, PartMesh } from './mesh'

type Response = { mesh?: PartMesh; volumeMesh?: GeneratedMesh; error?: string }
type Pending = { resolve: (response: Response) => void; reject: (error: Error) => void }
type Request = { type: 'load'; bytes: Uint8Array } | { type: 'mesh' }

const pending = new Map<number, Pending>()
let worker: Worker | undefined
let nextId = 0

function start() {
  const w = new Worker(new URL('./core.worker.ts', import.meta.url), { type: 'module' })
  w.addEventListener('message', ({ data }: MessageEvent<Response & { id: number }>) => {
    const p = pending.get(data.id)
    pending.delete(data.id)
    if (data.error) p?.reject(new Error(data.error))
    else p?.resolve(data)
  })
  w.addEventListener('error', (e) => {
    for (const p of pending.values()) p.reject(new Error(e.message || 'The core did not start'))
    pending.clear()
  })
  return w
}

function request(message: Request, transfer: Transferable[] = []): Promise<Response> {
  worker ??= start()
  const id = nextId++
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject })
    worker!.postMessage({ ...message, id }, transfer)
  })
}

export async function loadStl(bytes: Uint8Array): Promise<PartMesh> {
  const response = await request({ type: 'load', bytes }, [bytes.buffer as ArrayBuffer])
  if (!response.mesh) throw new Error('The core did not return the part.')
  return response.mesh
}

export async function meshPart(): Promise<GeneratedMesh> {
  const response = await request({ type: 'mesh' })
  if (!response.volumeMesh) throw new Error('The core did not return a mesh.')
  return response.volumeMesh
}
