import {
  storedMesh,
  storedPart,
  type GeneratedMesh,
  type PartMesh,
  type StoredMesh,
  type StoredPart,
} from '@/model/mesh'
import type { GpuReport, Solver, Tangent } from './gpu'
import { defaultCores } from './parallel'
import { setStoredCores, storedCores } from '@/study/storage'

export type { GeneratedMesh, PartMesh, StoredMesh, StoredPart } from '@/model/mesh'

export interface SolveInput {
  material: Float64Array
  gravity: Float64Array
  scale: number
  fixedFaces: Uint32Array
  fixedEdges: Uint32Array
  fixedVertices: Uint32Array
  restsOnFaces: Uint32Array
  liftFaces: Uint32Array
  loadIds: Uint32Array
  loadOffsets: Uint32Array
  loadValues: Float64Array
  wallThickness: number
  infill: number
  largeRotation?: boolean
  largeStrain?: boolean
  plasticity?: boolean
  arcLength?: boolean
  plasticUnload?: boolean
  /** The relative residual of the linear static solve. 0 or none gives the default. */
  linearTolerance?: number
  /** The relative residual of the load at each Newton step. 0 or none gives the default. */
  newtonTolerance?: number
  fixedPoints?: Float64Array
  fixedRadii?: Float64Array
  restPoints?: Float64Array
  liftPoints?: Float64Array
  contacts?: Uint32Array
  /** Per item: the face, edge and vertex ids and the points, each with its count first, then the radius, the displacement in mm and 1 if the other directions are fixed. */
  displacements?: Float64Array
  /** The support item of each fixed face, edge, vertex and point, then of each rest face, lift face, rest point and lift point. */
  supportItems?: Uint32Array
  /** E_z, nu_z, G_xz and the print direction. */
  layered?: Float64Array
  /** Where the element tangents of the nonlinear assembly run. The GPU needs `initGpu` first. */
  tangent?: Tangent
  /** Where the linear solves run. The GPU needs `initGpu` first. */
  solver?: Solver
}

export interface MeshConstraints {
  points: Float64Array
  zones: Float64Array
}

/** `meshSize`: the global element size in the part unit, 0 gives the default. */
export type MeshOptions = MeshConstraints & {
  followCurvature: boolean
  meshSize: number
  lineWidth: number
}

/** Ids of the features that keep their material, the symmetry plane `[x, y, z, nx, ny, nz]`, the element size of the design mesh in the part unit, and the mesh constraints of the last solve. */
export interface OptimizeInput extends MeshConstraints {
  volumeFraction: number
  wallThickness: number
  lineWidth: number
  frozenFaces: Uint32Array
  frozenEdges: Uint32Array
  frozenVertices: Uint32Array
  plane?: Float64Array
  detailSize?: number
  /** The design domain is the original part, so that material can come back. */
  regrow: boolean
}

export interface BucklingData {
  factors: Float64Array
  modes: Float32Array
}

/** Natural frequencies in Hz, and the surface modes in the order of the frequencies. */
export interface ModalData {
  frequencies: Float64Array
  modes: Float32Array
}

export interface SolutionData {
  displacement: Float32Array
  volumeDisplacement: Float32Array
  deformation: Float32Array
  stress: Float32Array
  plasticStrain?: Float32Array
  permanentDisplacement?: Float32Array
  volumePermanentDisplacement?: Float32Array
  volumePlasticStrain?: Float32Array
  stressComponents: Float32Array
  coreStressComponents?: Float32Array
  nodeRegions: Uint8Array
  surfaceNodes: Uint32Array
  maxDeformation: number
  maxDeformationAt: [number, number, number]
  maxVonMises: number
  maxVonMisesAt: [number, number, number]
  iterations: number
  openFaces: Uint32Array
  loadFraction: number
  /** The reaction force in N on each displacement item, 3 values per item. */
  reactions?: Float64Array
  /** The force in N that each support item applies to the part, 3 values per item. */
  supportReactions?: Float64Array
  maxStrain: number
  maxPlasticStrain: number
  note?: string
  warnings: string[]
  deformationGradients?: Float32Array
  coreDeformationGradients?: Float32Array
  /** The load fraction, the maximum deformation, von Mises stress and plastic strain of each converged load step. */
  historyScalars?: Float64Array
  /** The surface displacement in mm of each step. */
  historyDisplacement?: Float32Array
  historyStress?: Float32Array
  historyStressComponents?: Float32Array
  historyCoreStressComponents?: Float32Array
  historyPlasticStrain?: Float32Array
  /** For each step and each core load: the mean displacement of its nodes and its force, 6 values. */
  historyLoads?: Float64Array
  /** The reaction on each displacement item of each step, 3 values per item. */
  historyReactions?: Float64Array
  /** The force of each support item of each step, 3 values per item. */
  historySupportReactions?: Float64Array
  /** The GPU variants that ran, only for a solve with the GPU. */
  gpu?: GpuReport
}

type MeshProgress = { stage: string; pass: number }
type SolveProgress = { stage: string; iteration: number; residual: number; p: number }
/** `preview`: the raw surface of the design, 9 values per triangle, at each iteration. */
type OptimizeProgress = { step: number; volume: number; preview?: Float32Array }
type Progress = MeshProgress | SolveProgress | OptimizeProgress

type Response = {
  mesh?: PartMesh
  faceSizes?: Float64Array
  infillEdges?: Float32Array
  volumeMesh?: GeneratedMesh
  solution?: SolutionData
  buckling?: BucklingData
  modal?: ModalData
  fraction?: number
  stl?: Uint8Array<ArrayBuffer>
  error?: string
  /** The core panicked, so the worker must not be used again. */
  restart?: boolean
  progress?: Progress
  gpu?: string
}
type Pending = {
  worker: Worker
  resolve: (response: Response) => void
  reject: (error: Error) => void
  onProgress?: (progress: Progress) => void
  sharedStop?: Int32Array
}
type Request =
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

function cancelledError() {
  const error = new Error('The operation was cancelled.')
  error.name = 'AbortError'
  return error
}

function arrayBuffers(value: object) {
  const buffers = new Set<ArrayBuffer>()
  for (const item of Object.values(value))
    if (ArrayBuffer.isView(item)) buffers.add(item.buffer as ArrayBuffer)
  return [...buffers]
}

const instances = new Set<() => void>()

export function coreCount() {
  const max = navigator.hardwareConcurrency || 1
  const stored = storedCores()
  return stored ? Math.min(Math.max(1, Math.round(stored)), max) : defaultCores(max)
}

/** The thread pool starts once per module instance, so a new count needs a new worker. */
export function setCores(cores: number) {
  setStoredCores(cores)
  for (const stop of instances) stop()
}

/** Each app gets its own core, so two apps on one page do not share the loaded part. */
export function createCore() {
  const pending = new Map<number, Pending>()
  let worker: Worker | undefined
  let loadedWorker: Worker | undefined
  let retainedBytes: Uint8Array | undefined
  let retainedPart: StoredPart | undefined
  let retainedDeletions: Uint32Array[] = []
  let retainedMesh: GeneratedMesh | StoredMesh | undefined
  let nextId = 0
  let gpu: { worker: Worker; name: Promise<string> } | undefined
  const panicChannels = new Map<Worker, BroadcastChannel>()

  function rejectPending(error: Error, source?: Worker) {
    for (const [id, p] of pending) {
      if (source && p.worker !== source) continue
      pending.delete(id)
      p.reject(error)
    }
  }

  function end(w: Worker) {
    w.terminate()
    panicChannels.get(w)?.close()
    panicChannels.delete(w)
  }

  function discard(w: Worker, error: Error) {
    if (worker === w) worker = undefined
    if (loadedWorker === w) loadedWorker = undefined
    end(w)
    rejectPending(error, w)
  }

  /** The worker waits for its pool threads. Thus the core sends a pool thread panic on a channel. */
  function start() {
    const panics = `feather-core-${Math.random().toString(36).slice(2)}`
    const w = new Worker(new URL('./core.worker.ts', import.meta.url), {
      type: 'module',
      name: `${coreCount()} ${panics}`,
    })
    const channel = new BroadcastChannel(panics)
    channel.addEventListener('message', ({ data }: MessageEvent<string>) =>
      discard(w, new Error(data)),
    )
    panicChannels.set(w, channel)
    w.addEventListener('message', ({ data }: MessageEvent<Response & { id: number }>) => {
      const p = pending.get(data.id)
      if (data.progress) {
        p?.onProgress?.(data.progress)
        return
      }
      pending.delete(data.id)
      if (data.restart) discard(w, new Error(data.error))
      if (data.error) p?.reject(new Error(data.error))
      else p?.resolve(data)
    })
    w.addEventListener('error', (e) => discard(w, new Error(e.message || 'The core did not start')))
    return w
  }

  function send(
    target: Worker,
    message: Request,
    transfer: Transferable[] = [],
    onProgress?: (progress: Progress) => void,
  ): Promise<Response> {
    const id = nextId++
    return new Promise((resolve, reject) => {
      pending.set(id, {
        worker: target,
        resolve,
        reject,
        onProgress,
        sharedStop: message.type === 'solve' ? message.sharedStop : undefined,
      })
      try {
        target.postMessage({ ...message, id }, transfer)
      } catch (error) {
        pending.delete(id)
        reject(error instanceof Error ? error : new Error(String(error)))
      }
    })
  }

  async function loaded() {
    const target = (worker ??= start())
    if (loadedWorker === target) return target
    if (!retainedBytes) throw new Error('Import a part first.')
    const bytes = retainedBytes.slice()
    const response = await send(target, { type: 'load', bytes, part: retainedPart }, [
      bytes.buffer as ArrayBuffer,
    ])
    if (!response.mesh) throw new Error(response.error ?? 'The core did not return the part.')
    for (const faces of retainedDeletions) await send(target, { type: 'deleteFaces', faces })
    if (retainedMesh) await send(target, { type: 'restoreMesh', mesh: storedMesh(retainedMesh) })
    if (worker !== target) throw cancelledError()
    loadedWorker = target
    return target
  }

  async function request(
    message: Exclude<Request, { type: 'load' }>,
    transfer: Transferable[] = [],
    onProgress?: (progress: Progress) => void,
  ): Promise<Response> {
    const target = await loaded()
    if (worker !== target) throw cancelledError()
    return send(target, message, transfer, onProgress)
  }

  /** With `part`, the core uses this processed part and does not detect faces again. */
  async function loadStl(bytes: Uint8Array, part?: StoredPart): Promise<PartMesh> {
    const retained = bytes.slice()
    const target = (worker ??= start())
    const response = await send(target, { type: 'load', bytes, part }, [
      bytes.buffer as ArrayBuffer,
    ])
    if (!response.mesh) throw new Error('The core did not return the part.')
    if (worker !== target) throw cancelledError()
    retainedBytes = retained
    retainedPart = part
    retainedDeletions = []
    retainedMesh = undefined
    loadedWorker = target
    return response.mesh
  }

  async function faceSizes(): Promise<Float64Array> {
    const response = await request({ type: 'faceSizes' })
    if (!response.faceSizes) throw new Error('The core did not return the sizes.')
    return response.faceSizes
  }

  /** The feature edges of the infill solid, 6 values per segment, lengths in the part unit. */
  async function infillEdges(thickness: number, lineWidth: number): Promise<Float32Array> {
    const response = await request({ type: 'infillEdges', thickness, lineWidth })
    if (!response.infillEdges) throw new Error('The core did not return the infill edges.')
    return response.infillEdges
  }

  async function editGeometry(message: Exclude<Request, { type: 'load' }>): Promise<PartMesh> {
    const response = await request(message)
    if (!response.mesh) throw new Error('The core did not return the part.')
    retainedMesh = undefined
    return response.mesh
  }

  async function deleteFaces(faces: number[]): Promise<PartMesh> {
    const ids = Uint32Array.from(faces)
    const mesh = await editGeometry({ type: 'deleteFaces', faces: ids })
    retainedDeletions.push(ids)
    return mesh
  }

  async function restoreGeometry(): Promise<PartMesh> {
    const mesh = await editGeometry({ type: 'restoreGeometry' })
    retainedPart = undefined
    retainedDeletions = []
    return mesh
  }

  /** Replaces the geometry with the optimized shape. Returns the new part and the reached volume fraction. */
  async function optimizePart(
    input: OptimizeInput,
    onProgress?: (iteration: number, volume: number, preview?: Float32Array) => void,
  ): Promise<{ mesh: PartMesh; fraction: number }> {
    const response = await request({ type: 'optimize', ...input }, [], (progress) => {
      if ('volume' in progress) onProgress?.(progress.step, progress.volume, progress.preview)
    })
    if (!response.mesh || response.fraction === undefined)
      throw new Error('The core did not return the optimized part.')
    retainedPart = storedPart(response.mesh)
    retainedDeletions = []
    retainedMesh = undefined
    return { mesh: response.mesh, fraction: response.fraction }
  }

  /** The binary STL file of the current geometry, in the part unit. */
  async function stl(): Promise<Uint8Array<ArrayBuffer>> {
    const response = await request({ type: 'stl' })
    if (!response.stl) throw new Error('The core did not return the STL file.')
    return response.stl
  }

  async function restoreMesh(mesh: StoredMesh): Promise<GeneratedMesh> {
    const response = await request({ type: 'restoreMesh', mesh })
    if (!response.volumeMesh) throw new Error('The core did not return a mesh.')
    retainedMesh = mesh
    return response.volumeMesh
  }

  async function volumeMesh(
    type: 'mesh' | 'refine',
    onProgress: ((stage: string, pass: number) => void) | undefined,
    wallThickness: number,
    infill: number,
    constraints?: MeshConstraints,
    followCurvature = false,
    meshSize = 0,
    lineWidth = 0,
  ): Promise<GeneratedMesh> {
    const { points, zones } = constraints ?? {
      points: new Float64Array(),
      zones: new Float64Array(),
    }
    const message = {
      type,
      wallThickness,
      infill,
      points,
      zones,
      followCurvature,
      meshSize,
      lineWidth,
    }
    const response = await request(message, [], (progress) => {
      if ('pass' in progress) onProgress?.(progress.stage, progress.pass)
    })
    if (!response.volumeMesh) throw new Error('The core did not return a mesh.')
    retainedMesh = response.volumeMesh
    return response.volumeMesh
  }

  const meshPart = (
    onProgress?: (stage: string, pass: number) => void,
    wallThickness = 0,
    infill = 1,
    constraints?: MeshConstraints,
    followCurvature?: boolean,
    meshSize?: number,
    lineWidth?: number,
  ) =>
    volumeMesh(
      'mesh',
      onProgress,
      wallThickness,
      infill,
      constraints,
      followCurvature,
      meshSize,
      lineWidth,
    )
  const refinePart = (
    onProgress?: (stage: string, pass: number) => void,
    wallThickness = 0,
    infill = 1,
    constraints?: MeshConstraints,
    followCurvature?: boolean,
    meshSize?: number,
    lineWidth?: number,
  ) =>
    volumeMesh(
      'refine',
      onProgress,
      wallThickness,
      infill,
      constraints,
      followCurvature,
      meshSize,
      lineWidth,
    )

  async function solvePart(
    input: SolveInput,
    onProgress?: (stage: string, iteration: number, residual: number, p: number) => void,
  ): Promise<SolutionData> {
    const sharedStop =
      (input.largeRotation || input.largeStrain || input.plasticity) &&
      globalThis.crossOriginIsolated &&
      typeof SharedArrayBuffer !== 'undefined'
        ? new Int32Array(new SharedArrayBuffer(Int32Array.BYTES_PER_ELEMENT))
        : undefined
    const response = await request(
      { type: 'solve', ...input, sharedStop },
      arrayBuffers(input),
      (progress) => {
        if ('iteration' in progress)
          onProgress?.(progress.stage, progress.iteration, progress.residual, progress.p)
      },
    )
    if (!response.solution) throw new Error('The core did not return a solution.')
    return response.solution
  }

  async function checkBuckling(
    modes: number,
    onProgress?: (stage: string, iteration: number, residual: number, p: number) => void,
  ): Promise<BucklingData> {
    const response = await request({ type: 'checkBuckling', modes }, [], (progress) => {
      if ('iteration' in progress)
        onProgress?.(progress.stage, progress.iteration, progress.residual, progress.p)
    })
    if (!response.buckling) throw new Error('The core did not return a buckling result.')
    return response.buckling
  }

  async function checkModal(
    modes: number,
    onProgress?: (stage: string, iteration: number, residual: number, p: number) => void,
  ): Promise<ModalData> {
    const response = await request({ type: 'checkModal', modes }, [], (progress) => {
      if ('iteration' in progress)
        onProgress?.(progress.stage, progress.iteration, progress.residual, progress.p)
    })
    if (!response.modal) throw new Error('The core did not return a vibration result.')
    return response.modal
  }

  /** Opens the GPU once in each worker and returns the adapter name. */
  function initGpu(): Promise<string> {
    const target = (worker ??= start())
    if (gpu?.worker !== target) {
      const name = send(target, { type: 'initGpu' }).then((response) => {
        if (response.gpu === undefined) throw new Error('The core did not return the GPU.')
        return response.gpu
      })
      name.catch(() => {
        if (gpu?.name === name) gpu = undefined
      })
      gpu = { worker: target, name }
    }
    return gpu.name
  }

  function cancelSolve() {
    for (const p of pending.values()) {
      if (p.sharedStop) {
        Atomics.store(p.sharedStop, 0, 1)
        return
      }
    }
    stop()
  }

  function stop() {
    const target = worker
    worker = undefined
    loadedWorker = undefined
    if (target) end(target)
    rejectPending(cancelledError())
  }

  instances.add(stop)
  return {
    loadStl,
    faceSizes,
    infillEdges,
    deleteFaces,
    restoreGeometry,
    restoreMesh,
    meshPart,
    refinePart,
    solvePart,
    checkBuckling,
    checkModal,
    optimizePart,
    stl,
    initGpu,
    cancelSolve,
    cancelBuckling: cancelSolve,
    dispose() {
      instances.delete(stop)
      stop()
    },
  }
}
