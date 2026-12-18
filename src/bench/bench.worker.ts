import cylinder from '../../assets/cylinder.stl?url'
import { loadCore } from '@/engine/parallel'

type Wasm = Pick<typeof import('@wasm'), 'benchRun'>

self.addEventListener(
  'message',
  async ({
    data,
  }: MessageEvent<{
    case: string
    size: string
    threads: number
    tangent: string
    solver: string
  }>) => {
    try {
      const { wasm, cores } = await loadCore<Wasm>(
        {
          isolated: crossOriginIsolated && data.threads > 1,
          cores: data.threads,
          SharedArrayBuffer:
            typeof SharedArrayBuffer === 'undefined' ? undefined : SharedArrayBuffer,
          Memory: WebAssembly.Memory,
        },
        async () => {
          const core = await import('@wasm')
          await core.default()
          return core
        },
        async (memory, workers) => {
          const core = await import('@wasm-threads')
          await core.default({ memory })
          await core.initThreadPool(workers)
          return core
        },
      )
      if (cores !== data.threads) throw new Error(`The core loaded with ${cores} threads.`)
      const bytes = new Uint8Array(await (await fetch(cylinder)).arrayBuffer())
      let adapter: unknown
      let init = 0
      let run = () => Promise.resolve(wasm.benchRun(bytes, data.case, data.size))
      if (data.tangent !== 'cpu' || data.solver !== 'cpu') {
        const initGpu: unknown = Reflect.get(wasm, 'initGpu')
        const benchRunAsync: unknown = Reflect.get(wasm, 'benchRunAsync')
        if (typeof initGpu !== 'function' || typeof benchRunAsync !== 'function')
          throw new Error('The bench build has no GPU support. Build it with the gpu feature.')
        const initStarted = performance.now()
        adapter = await initGpu()
        init = (performance.now() - initStarted) / 1000
        run = () =>
          benchRunAsync(bytes, data.case, data.size, data.tangent, data.solver) as Promise<string>
      }
      const started = performance.now()
      const record = JSON.parse(await run())
      postMessage({ ...record, adapter, init, wall: (performance.now() - started) / 1000 })
    } catch (error) {
      postMessage({ error: String(error) })
    }
  },
)
