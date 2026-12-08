type Adapter = { info: Record<string, string> }
type Gpu = { requestAdapter(): Promise<Adapter | null> }

const params = new URLSearchParams(location.search)
const out = document.getElementById('out')!

async function adapterInfo() {
  const gpu = (navigator as Navigator & { gpu?: Gpu }).gpu
  const info = (await gpu?.requestAdapter())?.info
  if (!info) return null
  const { vendor, architecture, device, description } = info
  return { vendor, architecture, device, description }
}

const worker = new Worker(new URL('./bench.worker.ts', import.meta.url), { type: 'module' })
worker.addEventListener('message', async ({ data }) => {
  out.textContent = JSON.stringify({
    ...data,
    isolated: crossOriginIsolated,
    gpu: await adapterInfo(),
    userAgent: navigator.userAgent,
  })
  worker.terminate()
})
worker.addEventListener('error', (event) => {
  out.textContent = JSON.stringify({ error: event.message || 'The worker failed.' })
})
worker.postMessage(
  {
    case: params.get('case') ?? 'E',
    size: params.get('size') ?? '3.5k',
    threads: Number(params.get('threads') ?? 1),
    tangent: params.get('tangent') ?? 'cpu',
    solver: params.get('solver') ?? 'cpu',
  },
  { transfer: [] },
)
