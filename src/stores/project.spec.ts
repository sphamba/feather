import { readFileSync } from 'node:fs'
import { initSync } from '@wasm'
import { createPinia, setActivePinia } from 'pinia'
import { beforeAll, beforeEach, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { faceAreas, faceSamples, type GeneratedMesh, type PartMesh } from '@/mesh'
import {
  loadArrows,
  loadResultant,
  usageToPart,
  useProjectStore,
  validateSupportOrLoad,
  type Load,
  type Support,
} from './project'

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

it('computes the push resultant of 1 MPa pressure on one cube face', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.unit = 'cm'
  const mesh = p.part!.mesh
  const areas = faceAreas(mesh)
  const faceId = areas.findIndex(({ vector }) => Math.hypot(...vector) > 0)
  const vector = areas[faceId]!.vector

  const load: Load = {
    id: 1,
    kind: 'pressure',
    faceIds: [faceId],
    value: 1,
    unit: 'MPa',
    sense: 'push',
  }
  const resultant = loadResultant(load, mesh, p.axes, p.unit)
  for (const [axis, value] of vector.entries()) expect(resultant[axis]).toBeCloseTo(-value * 100)
  expect(Math.hypot(...resultant)).toBeCloseTo(400)
})

const forceLoad = (id: number, value: number, faceIds = [0]): Load => ({
  id,
  kind: 'force',
  faceIds,
  value,
  unit: 'N',
  direction: [0, 1, 0],
})

const pressureLoad = (id: number, faceIds: number[]): Extract<Load, { kind: 'pressure' }> => ({
  id,
  kind: 'pressure',
  faceIds,
  value: 100,
  unit: 'kPa',
  sense: 'push',
})

it('converts usage vectors to part vectors with the inverse axes mapping', () => {
  expect(usageToPart([1, 2, 3], [1, 2, 0])).toEqual([3, 1, 2])
})

it('scales force arrows by surface traction and applies the usage-to-part direction', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const samples = faceSamples(p.part!.mesh)
  const firstFaceCount = samples.filter((sample) => sample.faceId === 1).length
  const count = firstFaceCount + samples.length
  const arrows = loadArrows(
    [forceLoad(1, 10, [1]), forceLoad(2, 20, [0, 1, 2, 3, 4, 5])],
    p.part!.mesh,
    [0, 2, 1],
    'mm',
    100,
  )
  expect(arrows).toHaveLength(count * 6)
  const length = (arrow: number) =>
    Math.hypot(
      ...[0, 1, 2].map((axis) => arrows[arrow * 6 + 3 + axis]! - arrows[arrow * 6 + axis]!),
    )
  expect(length(0)).toBeCloseTo(40)
  expect(length(firstFaceCount)).toBeCloseTo(40 / 3)
  expect(length(count - 1)).toBeCloseTo(40 / 3)
  const direction = [0, 1, 2].map((axis) => (arrows[3 + axis]! - arrows[axis]!) / length(0))
  expect(direction[0]).toBeCloseTo(0)
  expect(direction[1]).toBeCloseTo(0)
  expect(direction[2]).toBeCloseTo(1)
  const sample = samples.find((candidate) => candidate.faceId === 1)!
  expect(arrows[2]).toBeCloseTo(sample.position[2]! + 40 * 0.01)
  expect(arrows[5]).toBeCloseTo(sample.position[2]! + 40 * 1.01)
})

it('scales pressure arrows by surface traction and anchors push and pull', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const samples = faceSamples(p.part!.mesh)
  const face0 = samples.filter((sample) => sample.faceId === 0)
  const face1Count = samples.filter((sample) => sample.faceId === 1).length
  const pull = 2 * face0.length + face1Count
  const count = pull + face0.length
  const arrows = loadArrows(
    [pressureLoad(1, [0]), pressureLoad(2, [0, 1]), { ...pressureLoad(3, [0]), sense: 'pull' }],
    p.part!.mesh,
    [0, 1, 2],
    'mm',
    100,
  )
  expect(arrows).toHaveLength(count * 6)
  const length = (arrow: number) =>
    Math.hypot(
      ...[0, 1, 2].map((axis) => arrows[arrow * 6 + 3 + axis]! - arrows[arrow * 6 + axis]!),
    )
  expect(length(0)).toBeCloseTo(40)
  expect(length(face0.length)).toBeCloseTo(40)
  expect(length(pull - 1)).toBeCloseTo(40)
  const zDirection = (arrow: number) =>
    (arrows[arrow * 6 + 5]! - arrows[arrow * 6 + 2]!) / length(arrow)
  expect(zDirection(0)).toBeCloseTo(1)
  expect(zDirection(2 * face0.length)).toBeCloseTo(-1)
  expect(arrows[5]).toBeCloseTo(face0[0]!.position[2]! - 40 * 0.01)
  expect(arrows[2]).toBeCloseTo(face0[0]!.position[2]! - 40 * 1.01)
  expect(arrows[pull * 6 + 2]).toBeCloseTo(face0[0]!.position[2]! - 40 * 0.01)
  expect(arrows[pull * 6 + 5]).toBeCloseTo(face0[0]!.position[2]! - 40 * 1.01)
})

it('gives equal pressure loads equal arrow lengths on faces with different areas', () => {
  const mesh: PartMesh = {
    positions: new Float32Array([0, 0, 0, 4, 0, 0, 0, 4, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0]),
    normals: new Float32Array(18),
    indices: new Uint32Array([0, 1, 2, 3, 4, 5]),
    faceIds: new Uint32Array([0, 0, 0, 1, 1, 1]),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array([0, 1]),
    vertexPositions: new Float32Array(),
    faceCount: 2,
    edgeCount: 0,
  }
  const [large, small] = faceAreas(mesh)
  expect(large!.area).toBeGreaterThan(small!.area)

  const arrows = loadArrows(
    [pressureLoad(1, [0]), pressureLoad(2, [1])],
    mesh,
    [0, 1, 2],
    'mm',
    100,
  )
  expect(arrows.length).toBeGreaterThan(0)
  for (let arrow = 0; arrow < arrows.length / 6; arrow++) {
    const length = Math.hypot(
      ...[0, 1, 2].map((axis) => arrows[arrow * 6 + 3 + axis]! - arrows[arrow * 6 + axis]!),
    )
    expect(length).toBeCloseTo(40)
  }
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

it('reports support selection errors', () => {
  const fixed: Support = { id: 1, kind: 'fixed', target: { type: 'face', ids: [0, 2] } }
  expect(validateSupportOrLoad(fixed)).toBe('')
  expect(validateSupportOrLoad({ ...fixed, target: { type: 'edge', ids: [1] } })).toBe('')
  expect(validateSupportOrLoad({ ...fixed, target: { type: 'vertex', ids: [3, 4] } })).toBe('')
  expect(validateSupportOrLoad({ ...fixed, target: { type: 'face', ids: [] } })).toBe(
    'Select at least one entity.',
  )
  expect(
    validateSupportOrLoad({ ...fixed, kind: 'rests', target: { type: 'face', ids: [2] } }),
  ).toBe('')
  for (const target of [
    { type: 'face', ids: [1, 2] },
    { type: 'edge', ids: [1] },
  ] as Support['target'][])
    expect(validateSupportOrLoad({ ...fixed, kind: 'rests', target })).toBe(
      'Select exactly one face.',
    )
})

it('reports load selection, value and force direction errors', () => {
  const pressure: Load = {
    id: 1,
    kind: 'pressure',
    faceIds: [0, 2],
    value: 100,
    unit: 'kPa',
    sense: 'push',
  }
  const force: Load = {
    id: 2,
    kind: 'force',
    faceIds: [1],
    value: 10,
    unit: 'N',
    direction: [0, 0, -1],
  }
  expect(validateSupportOrLoad(pressure)).toBe('')
  expect(validateSupportOrLoad(force)).toBe('')
  expect(validateSupportOrLoad({ ...force, direction: [1, 2, 3] })).toBe('')
  for (const direction of [
    [0, 0, 0],
    [Number.NaN, 0, 1],
    [Number.POSITIVE_INFINITY, 0, 1],
  ] as [number, number, number][])
    expect(validateSupportOrLoad({ ...force, direction })).toBe(
      'Set a force direction that is not zero.',
    )
  for (const item of [pressure, force]) {
    expect(validateSupportOrLoad({ ...item, faceIds: [] })).toBe('Select at least one face.')
    for (const value of [0, -1, Number.NaN, Number.POSITIVE_INFINITY])
      expect(validateSupportOrLoad({ ...item, value })).toBe('Enter a value greater than zero.')
  }
})

it('checks each item and reports its first validation problem', () => {
  const p = useProjectStore()
  p.addSupport('fixed', { type: 'edge', ids: [2] })
  p.addLoad('pressure', [])
  p.updateLoad(p.loads[0]!.id, { value: 0 })
  expect(p.supportChecks.slice(4)).toEqual([
    { ok: true, text: 'Fixed support is valid.' },
    { ok: false, text: 'Pressure load: Select at least one face.' },
  ])
})

it('keeps size checks separate and gates later steps on support checks', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  expect(p.checks).toEqual([{ ok: true, text: 'The size is between 1 mm and 2 m.' }])
  expect(p.canGo(2)).toBe(true)
  expect(p.canGo(3)).toBe(false)
  expect(p.canSolve).toBe(false)

  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addLoad('force', [1])
  expect(p.canGo(3)).toBe(true)
  expect(p.canGo(4)).toBe(false)
  p.result = { safetyFactor: 2, maxBend: 1, maxVonMises: 1, weakest: '', cause: '' }
  expect(p.canGo(4)).toBe(true)

  p.updateLoad(p.loads[0]!.id, { faceIds: [0] })
  expect(
    p.supportChecks.some((check) => check.text === 'A load is on a fixed face.' && !check.ok),
  ).toBe(true)
  expect(p.canGo(3)).toBe(false)
  expect(p.canGo(4)).toBe(false)
  expect(p.canSolve).toBe(false)
})

it('returns to supports and loads when a later-step check fails', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addLoad('force', [1])
  p.step = 3
  p.removeSupport(p.supports[0]!.id)
  await nextTick()
  expect(p.step).toBe(2)
})

it('adds and updates items without validation, including empty selections', () => {
  const p = useProjectStore()
  p.addSupport('rests', { type: 'face', ids: [] })
  const supportId = p.supports[0]!.id
  expect(p.supports[0]!.target.ids).toEqual([])
  expect(validateSupportOrLoad(p.supports[0]!)).toBe('Select at least one entity.')
  p.updateSupport(supportId, { kind: 'fixed', target: { type: 'vertex', ids: [] } })
  expect(p.supports[0]).toMatchObject({ kind: 'fixed', target: { type: 'vertex', ids: [] } })

  p.addLoad('force', [])
  const forceId = p.loads[0]!.id
  expect(p.loads[0]).toMatchObject({ faceIds: [], value: 10, unit: 'N', direction: [0, 0, -1] })
  expect(validateSupportOrLoad(p.loads[0]!)).toBe('Select at least one face.')
  p.updateLoad(forceId, { value: 0, unit: 'kg', direction: [0, 0, 0] })
  expect(p.loads[0]).toMatchObject({ value: 0, unit: 'kg', direction: [0, 0, 0] })

  p.addLoad('pressure', [0, 1])
  const pressureId = p.loads[1]!.id
  expect(p.loads[1]).toMatchObject({ value: 100, unit: 'kPa', sense: 'push' })
  p.updateLoad(pressureId, { value: 0, unit: 'MPa', sense: 'pull' })
  expect(p.loads[1]).toMatchObject({ value: 0, unit: 'MPa', sense: 'pull' })
  expect(validateSupportOrLoad(p.loads[1]!)).toBe('Enter a value greater than zero.')

  p.removeSupport(supportId)
  p.removeLoad(forceId)
  p.removeLoad(pressureId)
  expect(p.supports).toEqual([])
  expect(p.loads).toEqual([])
})

it('replaces and toggles entity selections and clears on background clicks', () => {
  const p = useProjectStore()
  p.select({ type: 'face', id: 0 })
  expect(p.selection).toEqual({ type: 'face', ids: [0] })
  p.select({ type: 'face', id: 1 })
  expect(p.selection.ids).toEqual([1])
  p.select({ type: 'face', id: 0 }, true)
  expect(p.selection.ids).toEqual([1, 0])
  p.select({ type: 'face', id: 1 }, true)
  expect(p.selection.ids).toEqual([0])
  p.select({ type: 'edge', id: 2 }, true)
  expect(p.selection).toEqual({ type: 'edge', ids: [2] })
  p.select({ type: 'edge', id: 3 }, true)
  expect(p.selection).toEqual({ type: 'edge', ids: [2, 3] })
  p.select({ type: 'vertex', id: 4 })
  expect(p.selection).toEqual({ type: 'vertex', ids: [4] })
  p.select(null)
  expect(p.selection).toEqual({ type: 'vertex', ids: [] })
})

it('clears supports and loads when a new STL is loaded', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addLoad('pressure', [1])
  p.select({ type: 'vertex', id: 0 })
  p.selfWeight = true
  await p.importBytes('new-cube.stl', cube())
  expect(p.supports).toEqual([])
  expect(p.loads).toEqual([])
  expect(p.selection).toEqual({ type: 'face', ids: [] })
  expect(p.selfWeight).toBe(true)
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
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addLoad('force', [1])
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
