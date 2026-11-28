import init, { load_stl, type Part, type Solution } from '@wasm'
import type { SolutionData, SolveInput } from './core'
import { toMesh, toVolumeMesh } from './mesh'

const ready = init()
let currentPart: Part | undefined

type Request = (
  | { type: 'load'; bytes: Uint8Array }
  | { type: 'simplify'; size: number }
  | { type: 'mesh' }
  | { type: 'refine' }
  | ({ type: 'solve' } & SolveInput)
) & { id: number }

function toSolution(solution: Solution): SolutionData {
  try {
    return {
      displacement: solution.displacement,
      volumeDisplacement: solution.volumeDisplacement,
      deformation: solution.deformation,
      stress: solution.stress,
      stressComponents: solution.stressComponents,
      nodeRegions: solution.nodeRegions,
      surfaceNodes: solution.surfaceNodes,
      maxDeformation: solution.maxDeformation,
      maxDeformationAt: [...solution.maxDeformationAt] as [number, number, number],
      maxVonMises: solution.maxVonMises,
      maxVonMisesAt: [...solution.maxVonMisesAt] as [number, number, number],
      iterations: solution.iterations,
      openFaces: solution.openFaces,
    }
  } finally {
    solution.free()
  }
}

async function handle(request: Request) {
  try {
    await ready
    if (request.type === 'mesh' || request.type === 'refine') {
      if (!currentPart) throw new Error('Import a part before you make a mesh.')
      const progress = (stage: string, pass: number) => {
        self.postMessage({ id: request.id, progress: { stage, pass } }, { transfer: [] })
      }
      const mesh =
        request.type === 'mesh' ? currentPart.mesh(progress) : currentPart.refine(progress)
      return { volumeMesh: toVolumeMesh(mesh) }
    }
    if (request.type === 'simplify') {
      if (!currentPart) throw new Error('Import a part before you simplify it.')
      currentPart.simplify(request.size)
      return { mesh: toMesh(currentPart, false) }
    }
    if (request.type === 'solve') {
      if (!currentPart) throw new Error('Import a part before you solve it.')
      return {
        solution: toSolution(
          currentPart.solve(
            request.material,
            request.gravity,
            request.scale,
            request.fixedFaces,
            request.fixedEdges,
            request.fixedVertices,
            request.restsOnFaces,
            request.liftFaces,
            request.loadFaces,
            request.loadOffsets,
            request.loadValues,
            (stage: string, iteration: number, residual: number) => {
              self.postMessage(
                { id: request.id, progress: { stage, iteration, residual } },
                { transfer: [] },
              )
            },
            request.wallThickness,
            request.infill,
          ),
        ),
      }
    }
    const part = load_stl(request.bytes)
    try {
      const mesh = toMesh(part, false)
      currentPart?.free()
      currentPart = part
      return { mesh }
    } catch (error) {
      part.free()
      throw error
    }
  } catch (error) {
    return { error: error instanceof Error ? error.message : String(error) }
  }
}

self.addEventListener('message', async (e: MessageEvent<Request>) => {
  const reply = await handle(e.data)
  const data = reply.mesh ?? reply.volumeMesh ?? reply.solution
  const buffers = new Set<ArrayBuffer>()
  if (data)
    for (const value of Object.values(data))
      if (ArrayBuffer.isView(value)) buffers.add(value.buffer as ArrayBuffer)
  self.postMessage({ id: e.data.id, ...reply }, { transfer: [...buffers] })
})
