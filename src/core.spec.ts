import { expect, it, vi } from 'vitest'
import {
  createCore,
  type GeneratedMesh,
  type SolveInput,
  type StoredMesh,
  type StoredPart,
} from './core'

type Message = { id: number; type: string; [key: string]: unknown }

const workers: FakeWorker[] = []
const generated = {
  nodes: new Float64Array([0.5, 1, 2]),
  linePositions: new Float32Array([0.5, 1, 2]),
  boundaryTriangles: new Uint32Array(6),
  boundaryFaceIds: new Uint32Array([3, 3, 3, 3]),
} as GeneratedMesh

class FakeWorker {
  static panic?: string
  static hang?: string
  messages: Message[] = []
  listeners: ((event: { data: unknown }) => void)[] = []
  constructor(
    _url: URL,
    readonly options: { name: string },
  ) {
    workers.push(this)
  }
  addEventListener(type: string, listener: (event: { data: unknown }) => void) {
    if (type === 'message') this.listeners.push(listener)
  }
  postMessage(message: Message) {
    this.messages.push(message)
    if (FakeWorker.hang === message.type) return
    const reply =
      FakeWorker.panic === message.type
        ? { error: 'The core stopped (test)', restart: true }
        : {
            load: { mesh: {} },
            deleteFaces: { mesh: {} },
            restoreGeometry: { mesh: {} },
            mesh: { volumeMesh: generated },
            restoreMesh: { volumeMesh: generated },
            solve: { solution: {} },
            initGpu: { gpu: 'test adapter' },
          }[message.type]
    queueMicrotask(() =>
      this.listeners.forEach((listener) => listener({ data: { id: message.id, ...reply } })),
    )
  }
  terminate() {}
}
vi.stubGlobal('Worker', FakeWorker)

const {
  cancelSolve,
  deleteFaces,
  initGpu,
  loadStl,
  meshPart,
  restoreGeometry,
  restoreMesh,
  solvePart,
} = createCore()

async function solveInNewWorker() {
  cancelSolve()
  await solvePart({} as SolveInput)
  return workers[workers.length - 1]!.messages
}

it('sends the opened part and mesh to a new worker before the solve', async () => {
  const part = {} as StoredPart
  const mesh = { nodes: new Float64Array([1, 2, 3]), faceIds: new Uint32Array() } as StoredMesh
  await loadStl(new Uint8Array([1]), part)
  await restoreMesh(mesh)
  const messages = await solveInNewWorker()
  expect(messages.map(({ type }) => type)).toEqual(['load', 'restoreMesh', 'solve'])
  expect(messages[0]!.part).toBe(part)
  expect(messages[1]!.mesh).toBe(mesh)
})

it('replays the face deletions and sends the generated mesh to a new worker before the solve', async () => {
  const part = {} as StoredPart
  await loadStl(new Uint8Array([1]), part)
  await deleteFaces([1, 2])
  await deleteFaces([0])
  await meshPart()
  const messages = await solveInNewWorker()
  expect(messages.map(({ type }) => type)).toEqual([
    'load',
    'deleteFaces',
    'deleteFaces',
    'restoreMesh',
    'solve',
  ])
  expect(messages[0]!.part).toBe(part)
  expect(messages.slice(1, 3).map(({ faces }) => faces)).toEqual([
    new Uint32Array([1, 2]),
    new Uint32Array([0]),
  ])
  expect(messages[3]!.mesh).toMatchObject({
    nodes: generated.nodes,
    faceIds: new Uint32Array([3]),
  })

  await restoreGeometry()
  const restored = await solveInNewWorker()
  expect(restored.map(({ type }) => type)).toEqual(['load', 'solve'])
  expect(restored[0]!.part).toBeUndefined()
})

const gpuOpenings = () =>
  workers[workers.length - 1]!.messages.filter(({ type }) => type === 'initGpu').length

it('opens the GPU once in each worker', async () => {
  await loadStl(new Uint8Array([1]))
  expect(await initGpu()).toBe('test adapter')
  await initGpu()
  expect(gpuOpenings()).toBe(1)
  await solveInNewWorker()
  await initGpu()
  expect(gpuOpenings()).toBe(1)
})

it('starts a new worker after a panic and loads the part in it again', async () => {
  await loadStl(new Uint8Array([1]))
  const crashed = workers[workers.length - 1]!
  const terminate = vi.spyOn(crashed, 'terminate')
  FakeWorker.panic = 'mesh'
  await expect(meshPart()).rejects.toThrow('The core stopped (test)')
  FakeWorker.panic = undefined
  expect(terminate).toHaveBeenCalledOnce()

  await meshPart()
  const restarted = workers[workers.length - 1]!
  expect(restarted).not.toBe(crashed)
  expect(restarted.messages.map(({ type }) => type)).toEqual(['load', 'mesh'])
})

it('stops a waiting operation when a pool thread of the core panics', async () => {
  await loadStl(new Uint8Array([1]))
  const crashed = workers[workers.length - 1]!
  const terminate = vi.spyOn(crashed, 'terminate')
  FakeWorker.hang = 'mesh'
  const meshing = meshPart()
  await vi.waitFor(() => expect(crashed.messages[crashed.messages.length - 1]?.type).toBe('mesh'))
  FakeWorker.hang = undefined
  const channel = new BroadcastChannel(crashed.options.name.split(' ')[1]!)
  channel.postMessage('The core stopped (pool test)')
  channel.close()
  await expect(meshing).rejects.toThrow('The core stopped (pool test)')
  expect(terminate).toHaveBeenCalledOnce()

  await meshPart()
  expect(workers[workers.length - 1]).not.toBe(crashed)
})
