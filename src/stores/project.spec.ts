import { readFileSync } from 'node:fs'
import { initSync } from '@wasm'
import { createPinia, setActivePinia } from 'pinia'
import { beforeAll, beforeEach, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import type { GeneratedMesh } from '@/mesh'
import { useProjectStore } from './project'

const core = vi.hoisted(() => ({
  meshPart: vi.fn<(onProgress?: (stage: string, pass: number) => void) => Promise<GeneratedMesh>>(),
}))

vi.mock('@/core', async () => {
  const { load_stl } = await import('@wasm')
  const { toMesh } = await import('@/mesh')
  return {
    loadStl: async (bytes: Uint8Array) => toMesh(load_stl(bytes)),
    meshPart: core.meshPart,
  }
})

beforeAll(() => initSync({ module: readFileSync('crates/core/pkg/feather_core_bg.wasm') }))
beforeEach(() => {
  setActivePinia(createPinia())
  core.meshPart.mockReset()
})

const cube = () => new Uint8Array(readFileSync('assets/cube_ascii.stl'))
const generatedMesh = () => ({
  positions: new Float32Array(12),
  normals: new Float32Array(12),
  indices: new Uint32Array([0, 1, 2]),
  lineIndices: new Uint32Array([0, 1, 1, 2, 2, 0]),
  linePositions: new Float32Array(12),
  warnings: ['Small cells remain.'],
  passes: 2,
  nodeCount: 4,
  tetCount: 1,
  nodeTags: new Uint32Array(8),
  boundaryFaceIds: new Uint32Array(1),
})

it('imports an STL file and converts the size to mm', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  expect(p.part).toMatchObject({ name: 'cube.stl', triangles: 12 })
  p.unit = 'cm'
  expect(p.sizeMm).toEqual([20, 20, 20])
  expect(p.summaries[0]).toBe('cube.stl, 20 × 20 × 20 mm')
})

it('shows an error for an invalid file', async () => {
  const p = useProjectStore()
  await p.importBytes('bad.stl', new Uint8Array([1, 2, 3]))
  expect(p.part).toBeNull()
  expect(p.error).not.toBe('')
})

it('makes a volume mesh and shows its warnings', async () => {
  const p = useProjectStore()
  const mesh = generatedMesh()
  core.meshPart.mockResolvedValue(mesh)
  await p.importBytes('cube.stl', cube())
  const request = p.generateMesh()
  expect(p.meshing).toBe(true)
  p.generateMesh()
  expect(core.meshPart).toHaveBeenCalledTimes(1)
  await request
  expect(p.meshing).toBe(false)
  expect(p.volumeMesh).toBe(mesh)
  expect(p.meshWarnings).toEqual(['Small cells remain.'])
  await p.importBytes('new-cube.stl', cube())
  expect(p.volumeMesh).toBeNull()
  expect(p.meshWarnings).toEqual([])
})

it('shows a mesh error and clears the busy state', async () => {
  const p = useProjectStore()
  core.meshPart.mockRejectedValue(new Error('The surface is not closed'))
  await p.importBytes('cube.stl', cube())
  await p.generateMesh()
  expect(p.meshing).toBe(false)
  expect(p.volumeMesh).toBeNull()
  expect(p.meshError).toContain('The surface is not closed')
})

it('ignores a stale mesh response after the part changes', async () => {
  const p = useProjectStore()
  let resolve!: (mesh: ReturnType<typeof generatedMesh>) => void
  core.meshPart.mockImplementation(
    () =>
      new Promise<ReturnType<typeof generatedMesh>>((done) => {
        resolve = done
      }),
  )
  await p.importBytes('cube.stl', cube())
  const request = p.generateMesh()
  await p.importBytes('new-cube.stl', cube())
  expect(p.meshing).toBe(false)
  resolve(generatedMesh())
  await request
  expect(p.volumeMesh).toBeNull()
  expect(p.meshError).toBe('')
})

it('shows mesh progress and ignores progress from a stale request', async () => {
  const p = useProjectStore()
  let reject!: (error: Error) => void
  let progress!: (stage: string, pass: number) => void
  core.meshPart.mockImplementation((onProgress) => {
    progress = onProgress!
    return new Promise<GeneratedMesh>((_, fail) => {
      reject = fail
    })
  })
  await p.importBytes('cube.stl', cube())
  const request = p.generateMesh()
  progress('Stuffing', 2)
  expect(p.meshStage).toBe('Stuffing')
  expect(p.meshPass).toBe(2)
  await p.importBytes('new-cube.stl', cube())
  progress('Quality', 3)
  expect(p.meshStage).toBe('')
  expect(p.meshPass).toBe(0)
  reject(new Error('Stale request'))
  await request
})

it('swaps the other two axes when the part turns', () => {
  const p = useProjectStore()
  p.turn(0)
  expect(p.axes).toEqual([0, 2, 1])
})

it('solves only when the setup is complete, and clears the result on change', async () => {
  vi.useFakeTimers()
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  expect(p.canSolve).toBe(false)
  p.addSupport('fixed')
  p.addLoad('weight')
  expect(p.canSolve).toBe(true)
  p.runSolve()
  vi.runAllTimers()
  expect(p.step).toBe(4)
  expect(p.verdict).toBe('Near the limit')
  p.loads[0]!.value = 2
  await nextTick()
  expect(p.result).toBeNull()
  vi.useRealTimers()
})
