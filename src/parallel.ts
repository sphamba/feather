export type CoreEnvironment = {
  isolated: boolean
  cores: number
  userAgent?: string
  SharedArrayBuffer?: typeof SharedArrayBuffer
  Memory: typeof WebAssembly.Memory
}

type SelectedCore<T> = {
  wasm: T
  cores: number
}

const initialMemoryPages = 32

export const defaultCores = (hardwareConcurrency = 1) => Math.max(1, hardwareConcurrency - 1)

export async function loadCore<T>(
  environment: CoreEnvironment,
  loadOrdinary: () => Promise<T>,
  loadThreaded: (memory: WebAssembly.Memory, workers: number) => Promise<T>,
): Promise<SelectedCore<T>> {
  const ordinary = async () => ({ wasm: await loadOrdinary(), cores: 1 })
  const { isolated, cores, userAgent, SharedArrayBuffer: SharedBuffer, Memory } = environment
  if (!isolated || !SharedBuffer) return ordinary()

  const phone = /Android|iPhone|iPad|iPod|Mobile/i.test(userAgent ?? '')
  const workers = Math.max(1, cores)
  const maxima = phone ? [16_384, 8192] : [65_536, 16_384]
  for (const maximum of maxima) {
    let memory: WebAssembly.Memory
    try {
      memory = new Memory({ initial: initialMemoryPages, maximum, shared: true })
    } catch {
      continue
    }
    try {
      return { wasm: await loadThreaded(memory, workers), cores: workers }
    } catch {
      return ordinary()
    }
  }
  return ordinary()
}
