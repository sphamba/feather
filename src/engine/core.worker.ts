import type { BucklingResult, ModalResult, Part, Solution } from '@wasm'
import type {
  BucklingData,
  ModalData,
  MeshOptions,
  OptimizeInput,
  SolutionData,
  SolveInput,
  StoredMesh,
  StoredPart,
} from './core'
import { restoreMesh, restorePart, toMesh, toVolumeMesh } from '@/model/mesh'
import { defaultCores, loadCore } from './parallel'

type Wasm = Pick<typeof import('@wasm'), 'load_stl'>

const [cores, panicChannel = ''] = self.name.split(' ')
const ready = loadCore<Wasm>(
  {
    isolated: crossOriginIsolated,
    cores: Number(cores) || defaultCores(navigator.hardwareConcurrency),
    userAgent: navigator.userAgent,
    SharedArrayBuffer: typeof SharedArrayBuffer === 'undefined' ? undefined : SharedArrayBuffer,
    Memory: WebAssembly.Memory,
  },
  async () => {
    const wasm = await import('@wasm')
    await wasm.default()
    return wasm
  },
  async (memory, workers) => {
    const wasm = await import('@wasm-threads')
    await wasm.default({ memory })
    await wasm.initThreadPool(workers)
    wasm.setPanicChannel(panicChannel)
    return wasm
  },
)
let currentPart: Part | undefined

type PlasticSolution = Solution & {
  readonly plasticStrain?: Float32Array
  readonly permanentDisplacement?: Float32Array
  readonly volumePermanentDisplacement?: Float32Array
  readonly volumePlasticStrain?: Float32Array
  readonly maxPlasticStrain: number
}

type Request = (
  | { type: 'load'; bytes: Uint8Array; part?: StoredPart }
  | { type: 'restoreMesh'; mesh: StoredMesh }
  | { type: 'faceSizes' }
  | { type: 'deleteFaces'; faces: Uint32Array }
  | { type: 'restoreGeometry' }
  | { type: 'infillEdges'; thickness: number; lineWidth: number }
  | ({ type: 'mesh'; wallThickness: number; infill: number } & MeshOptions)
  | ({ type: 'refine'; wallThickness: number; infill: number } & MeshOptions)
  | ({ type: 'solve'; sharedStop?: Int32Array } & SolveInput)
  | { type: 'checkBuckling'; modes: number }
  | { type: 'checkModal'; modes: number }
  | ({ type: 'optimize' } & OptimizeInput)
  | { type: 'stl' }
  | { type: 'initGpu' }
) & { id: number }

type SolveOutput = {
  takePart(): Part | undefined
  takeSolution(): Solution
  gpuReport(): string
  free(): void
}

function toSolution(solution: Solution): SolutionData {
  const plastic = solution as PlasticSolution
  try {
    return {
      displacement: solution.displacement,
      volumeDisplacement: solution.volumeDisplacement,
      deformation: solution.deformation,
      stress: solution.stress,
      plasticStrain: plastic.plasticStrain,
      permanentDisplacement: plastic.permanentDisplacement,
      volumePermanentDisplacement: plastic.volumePermanentDisplacement,
      volumePlasticStrain: plastic.volumePlasticStrain,
      stressComponents: solution.stressComponents,
      coreStressComponents: solution.coreStressComponents,
      nodeRegions: solution.nodeRegions,
      surfaceNodes: solution.surfaceNodes,
      maxDeformation: solution.maxDeformation,
      maxDeformationAt: [...solution.maxDeformationAt] as [number, number, number],
      maxVonMises: solution.maxVonMises,
      maxVonMisesAt: [...solution.maxVonMisesAt] as [number, number, number],
      iterations: solution.iterations,
      openFaces: solution.openFaces,
      loadFraction: solution.loadFraction,
      reactions: solution.reactions,
      supportReactions: solution.supportReactions,
      maxStrain: solution.maxStrain,
      maxPlasticStrain: plastic.maxPlasticStrain,
      note: solution.note,
      warnings: solution.warnings,
      deformationGradients: solution.deformationGradients,
      coreDeformationGradients: solution.coreDeformationGradients,
      historyScalars: solution.historyScalars,
      historyDisplacement: solution.historyDisplacement,
      historyStress: solution.historyStress,
      historyStressComponents: solution.historyStressComponents,
      historyCoreStressComponents: solution.historyCoreStressComponents,
      historyPlasticStrain: solution.historyPlasticStrain,
      historyLoads: solution.historyLoads,
      historyReactions: solution.historyReactions,
      historySupportReactions: solution.historySupportReactions,
    }
  } finally {
    solution.free()
  }
}

function toBuckling(result: BucklingResult): BucklingData {
  try {
    return { factors: result.factors, modes: result.modes }
  } finally {
    result.free()
  }
}

function toModal(result: ModalResult): ModalData {
  try {
    return { frequencies: result.frequencies, modes: result.modes }
  } finally {
    result.free()
  }
}

async function handle(request: Request) {
  try {
    const { wasm, cores } = await ready
    if (request.type === 'mesh' || request.type === 'refine') {
      if (!currentPart) throw new Error('Import a part before you make a mesh.')
      const progress = (stage: string, pass: number) => {
        self.postMessage({ id: request.id, progress: { stage, pass } }, { transfer: [] })
      }
      currentPart.setMeshSize(request.meshSize)
      const mesh =
        request.type === 'mesh'
          ? currentPart.mesh(
              request.wallThickness,
              request.infill,
              progress,
              request.points,
              request.zones,
              request.followCurvature,
              request.lineWidth || undefined,
            )
          : currentPart.refine(
              request.wallThickness,
              request.infill,
              progress,
              request.points,
              request.zones,
              request.followCurvature,
              request.lineWidth || undefined,
            )
      return { volumeMesh: toVolumeMesh(mesh) }
    }
    if (request.type === 'restoreMesh') {
      if (!currentPart) throw new Error('Import a part before you open a mesh.')
      return { volumeMesh: restoreMesh(currentPart, request.mesh) }
    }
    if (request.type === 'faceSizes') {
      if (!currentPart) throw new Error('Import a part before you simplify it.')
      return { faceSizes: currentPart.faceSizes() }
    }
    if (request.type === 'infillEdges') {
      if (!currentPart) throw new Error('Import a part before you show the infill.')
      return { infillEdges: currentPart.infillEdges(request.thickness, request.lineWidth) }
    }
    if (request.type === 'deleteFaces' || request.type === 'restoreGeometry') {
      if (!currentPart) throw new Error('Import a part before you simplify it.')
      if (request.type === 'deleteFaces') currentPart.deleteFaces(request.faces)
      else currentPart.restoreOriginal()
      return { mesh: toMesh(currentPart, false) }
    }
    if (request.type === 'optimize') {
      if (!currentPart) throw new Error('Import a part before you optimize it.')
      let preview: Float32Array | undefined
      const fraction = currentPart.optimizeStart(
        request.volumeFraction,
        request.wallThickness,
        request.lineWidth || undefined,
        request.frozenFaces,
        request.frozenEdges,
        request.frozenVertices,
        request.plane,
        (iteration: number, volume: number) => {
          self.postMessage(
            { id: request.id, progress: { step: iteration, volume, preview } },
            { transfer: preview ? [preview.buffer] : [] },
          )
          preview = undefined
          return false
        },
        request.detailSize,
        (positions: Float32Array) => (preview = positions),
        request.points,
        request.zones,
        request.regrow,
      )
      return { fraction, mesh: toMesh(currentPart, false) }
    }
    if (request.type === 'stl') {
      if (!currentPart) throw new Error('Import a part before you download it.')
      return { stl: currentPart.stl() }
    }
    if (request.type === 'checkBuckling' || request.type === 'checkModal') {
      if (!currentPart) throw new Error('Import a part before you check buckling or vibration.')
      const progress = (stage: string, iteration: number, residual: number, p: number) => {
        self.postMessage(
          { id: request.id, progress: { stage, iteration, residual, p } },
          { transfer: [] },
        )
      }
      return request.type === 'checkBuckling'
        ? { buckling: toBuckling(currentPart.checkBuckling(request.modes, progress)) }
        : { modal: toModal(currentPart.checkModal(request.modes, progress)) }
    }
    if (request.type === 'solve') {
      if (!currentPart) throw new Error('Import a part before you solve it.')
      const sharedStop =
        request.largeRotation || request.largeStrain || request.plasticity
          ? request.sharedStop
          : undefined
      self.postMessage(
        {
          id: request.id,
          progress: {
            stage: `Solving on ${cores} core${cores === 1 ? '' : 's'}`,
            iteration: 0,
            residual: 0,
            p: 0,
          },
        },
        { transfer: [] },
      )
      currentPart.setSolveTolerances(request.linearTolerance ?? 0, request.newtonTolerance ?? 0)
      const args = [
        request.material,
        request.gravity,
        request.scale,
        request.fixedFaces,
        request.fixedEdges,
        request.fixedVertices,
        request.restsOnFaces,
        request.liftFaces,
        request.loadIds,
        request.loadOffsets,
        request.loadValues,
        (stage: string, iteration: number, residual: number, p: number) => {
          self.postMessage(
            { id: request.id, progress: { stage, iteration, residual, p } },
            { transfer: [] },
          )
          if (sharedStop) return Atomics.load(sharedStop, 0) !== 0
        },
        request.wallThickness,
        request.infill,
        request.largeRotation ?? false,
        request.largeStrain ?? false,
        request.plasticity ?? false,
        request.fixedPoints,
        request.fixedRadii,
        request.restPoints,
        request.liftPoints,
        request.layered,
        request.contacts,
        request.displacements,
        request.arcLength ?? false,
        request.plasticUnload ?? true,
        request.supportItems,
      ]
      const { tangent = 'cpu', solver = 'cpu' } = request
      if (tangent === 'cpu' && solver === 'cpu')
        return { solution: toSolution(Reflect.apply(currentPart.solve, currentPart, args)) }
      const solveAsync: unknown = Reflect.get(currentPart, 'solveAsync')
      if (typeof solveAsync !== 'function') throw new Error('This build has no GPU support.')
      const part = currentPart
      currentPart = undefined
      const output: SolveOutput = await Reflect.apply(solveAsync, part, [...args, tangent, solver])
      try {
        const returned = output.takePart()
        if (currentPart) returned?.free()
        else currentPart = returned
        return {
          solution: { ...toSolution(output.takeSolution()), gpu: JSON.parse(output.gpuReport()) },
        }
      } finally {
        output.free()
      }
    }
    if (request.type === 'initGpu') {
      const initGpu: unknown = Reflect.get(wasm, 'initGpu')
      if (typeof initGpu !== 'function') throw new Error('This build has no GPU support.')
      return { gpu: String(await initGpu()) }
    }
    const part = wasm.load_stl(request.bytes)
    try {
      const mesh = request.part ? restorePart(part, request.part) : toMesh(part, false)
      currentPart?.free()
      currentPart = part
      return { mesh }
    } catch (error) {
      part.free()
      throw error
    }
  } catch (error) {
    if (typeof error === 'string') return { error, restart: true }
    if (error instanceof WebAssembly.RuntimeError)
      return {
        error: `The core stopped because of an internal error (${error.message})`,
        restart: true,
      }
    return { error: error instanceof Error ? error.message : String(error) }
  }
}

self.addEventListener('message', async (e: MessageEvent<Request>) => {
  const reply = await handle(e.data)
  const data = reply.mesh ?? reply.volumeMesh ?? reply.solution ?? reply.buckling ?? reply.modal
  const buffers = new Set<ArrayBuffer>()
  if (data)
    for (const value of Object.values(data))
      if (ArrayBuffer.isView(value)) buffers.add(value.buffer as ArrayBuffer)
  self.postMessage({ id: e.data.id, ...reply }, { transfer: [...buffers] })
})
