import { expect, it, vi } from 'vitest'
import { defaultCores, loadCore, type CoreEnvironment } from './parallel'

type TestCore = { package: string; solve: () => string }

function setup(options: {
  isolated?: boolean
  phone?: boolean
  fail: (maximum: number | undefined) => boolean
}) {
  const descriptors: WebAssembly.MemoryDescriptor[] = []
  class Memory {
    buffer = new ArrayBuffer(0)

    constructor(descriptor: WebAssembly.MemoryDescriptor) {
      descriptors.push(descriptor)
      if (options.fail(descriptor.maximum)) throw new RangeError('Allocation failed')
    }
  }
  const environment: CoreEnvironment = {
    isolated: options.isolated ?? true,
    cores: 4,
    userAgent: options.phone ? 'Android' : 'desktop',
    SharedArrayBuffer,
    Memory: Memory as unknown as typeof WebAssembly.Memory,
  }
  return { environment, descriptors }
}

const ordinary: TestCore = { package: 'pkg', solve: () => 'solved' }
const threaded: TestCore = { package: 'pkg-threads', solve: () => 'solved' }
type Threaded = (memory: WebAssembly.Memory, workers: number) => Promise<TestCore>

it('selects the ordinary package without cross-origin isolation', async () => {
  const { environment, descriptors } = setup({ isolated: false, fail: () => false })
  const loadOrdinary = vi.fn<() => Promise<TestCore>>(async () => ordinary)
  const loadThreaded = vi.fn<Threaded>(async () => threaded)

  const selected = await loadCore<TestCore>(environment, loadOrdinary, loadThreaded)

  expect(selected).toEqual({ wasm: ordinary, cores: 1 })
  expect(selected.wasm.solve()).toBe('solved')
  expect(loadOrdinary).toHaveBeenCalledOnce()
  expect(loadThreaded).not.toHaveBeenCalled()
  expect(descriptors).toHaveLength(0)
})

it('retries a failed phone allocation at 512 MiB', async () => {
  const { environment, descriptors } = setup({
    phone: true,
    fail: (maximum) => maximum === 16_384,
  })
  const loadOrdinary = vi.fn<() => Promise<TestCore>>(async () => ordinary)
  const loadThreaded = vi.fn<Threaded>(async () => threaded)

  const selected = await loadCore<TestCore>(environment, loadOrdinary, loadThreaded)

  expect(descriptors).toEqual([
    { initial: 32, maximum: 16_384, shared: true },
    { initial: 32, maximum: 8192, shared: true },
  ])
  expect(selected).toEqual({ wasm: threaded, cores: 4 })
  expect(loadThreaded).toHaveBeenCalledExactlyOnceWith(expect.anything(), 4)
  expect(loadOrdinary).not.toHaveBeenCalled()
})

it('falls back to the ordinary package after all phone allocations fail', async () => {
  const { environment, descriptors } = setup({ phone: true, fail: () => true })
  const loadOrdinary = vi.fn<() => Promise<TestCore>>(async () => ordinary)
  const loadThreaded = vi.fn<Threaded>(async () => threaded)

  const selected = await loadCore<TestCore>(environment, loadOrdinary, loadThreaded)

  expect(descriptors.map(({ maximum }) => maximum)).toEqual([16_384, 8192])
  expect(selected).toEqual({ wasm: ordinary, cores: 1 })
  expect(loadThreaded).not.toHaveBeenCalled()
  expect(loadOrdinary).toHaveBeenCalledOnce()
})

it('uses a new module for the next desktop maximum', async () => {
  const { environment, descriptors } = setup({
    fail: (maximum) => maximum === 65_536,
  })
  const loadOrdinary = vi.fn<() => Promise<TestCore>>(async () => ordinary)
  const loadThreaded = vi.fn<Threaded>(async () => threaded)

  const selected = await loadCore<TestCore>(environment, loadOrdinary, loadThreaded)

  expect(descriptors.map(({ maximum }) => maximum)).toEqual([65_536, 16_384])
  expect(selected).toEqual({ wasm: threaded, cores: 4 })
  expect(loadThreaded).toHaveBeenCalledExactlyOnceWith(expect.anything(), 4)
  expect(loadOrdinary).not.toHaveBeenCalled()
})

it('selects the ordinary package when pool initialization fails', async () => {
  const { environment } = setup({ fail: () => false })
  const loadOrdinary = vi.fn<() => Promise<TestCore>>(async () => ordinary)
  const loadThreaded = vi.fn<Threaded>().mockRejectedValue(new Error('Pool initialization failed'))

  const selected = await loadCore<TestCore>(environment, loadOrdinary, loadThreaded)

  expect(selected).toEqual({ wasm: ordinary, cores: 1 })
  expect(loadThreaded).toHaveBeenCalledOnce()
  expect(loadOrdinary).toHaveBeenCalledOnce()
})

it.each([
  [undefined, 1],
  [1, 1],
  [2, 1],
  [16, 15],
  [64, 63],
])('keeps one of %s threads free with %i pool threads', (hardwareConcurrency, workers) => {
  expect(defaultCores(hardwareConcurrency)).toBe(workers)
})
