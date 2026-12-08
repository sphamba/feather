import cylinder from '../assets/cylinder.stl?url'
import { loadCore } from './parallel'

type Wasm = Pick<typeof import('@wasm'), 'benchRun'>

self.addEventListener(
  'message',
  async ({ data }: MessageEvent<{ case: string; size: string; threads: number }>) => {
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
      const started = performance.now()
      const record = JSON.parse(wasm.benchRun(bytes, data.case, data.size))
      postMessage({ ...record, wall: (performance.now() - started) / 1000 })
    } catch (error) {
      postMessage({ error: String(error) })
    }
  },
)
