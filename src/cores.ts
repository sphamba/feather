const elements = 1 << 19

/**
 * Yields the thread counts to measure and receives their throughput. Doubles from 1 until the
 * gain is below 10 %, then bisects (at most 3 steps) below the smallest count within 5 % of the best.
 * Returns that count.
 */
export function* searchCores(max: number): Generator<number, number, number> {
  const rates = new Map<number, number>()
  const fastest = () => {
    const best = Math.max(...rates.values())
    return Math.min(...[...rates].filter(([, rate]) => rate >= 0.95 * best).map(([n]) => n))
  }
  let n = 1
  rates.set(n, yield n)
  while (n < max) {
    const next = Math.min(2 * n, max)
    rates.set(next, yield next)
    if (rates.get(next)! < 1.1 * rates.get(n)!) break
    n = next
  }
  for (let step = 0; step < 3; step++) {
    const high = fastest()
    const low = Math.max(0, ...[...rates.keys()].filter((count) => count < high))
    if (high - low < 2) break
    const middle = Math.floor((low + high) / 2)
    rates.set(middle, yield middle)
  }
  return fastest()
}

function reply(worker: Worker, message: object) {
  return new Promise<number>((resolve, reject) => {
    worker.addEventListener('message', ({ data }: MessageEvent<number>) => resolve(data), {
      once: true,
    })
    worker.addEventListener('error', (event) =>
      reject(new Error(event.message || 'The measure did not start.')),
    )
    worker.postMessage(message, [])
  })
}

/** Total elements per millisecond of an element kernel on 80 MiB, split over `count` workers. */
async function throughput(count: number, ms: number) {
  const workers = Array.from(
    { length: count },
    () => new Worker(new URL('./cores.worker.ts', import.meta.url), { type: 'module' }),
  )
  try {
    await Promise.all(
      workers.map((worker) => reply(worker, { elements: Math.ceil(elements / count) })),
    )
    const rates = await Promise.all(workers.map((worker) => reply(worker, { ms })))
    return rates.reduce((sum, rate) => sum + rate, 0)
  } finally {
    for (const worker of workers) worker.terminate()
  }
}

export async function detectCores(max = navigator.hardwareConcurrency || 1, ms = 250) {
  const search = searchCores(max)
  let step = search.next()
  while (!step.done) step = search.next(await throughput(step.value, ms))
  return step.value
}
