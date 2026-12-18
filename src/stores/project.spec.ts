import { readFileSync } from 'node:fs'
import { initSync, load_stl } from '@wasm'
import { createPinia, setActivePinia } from 'pinia'
import { beforeAll, beforeEach, expect, it, vi } from 'vitest'
import { isReactive, nextTick } from 'vue'
import type {
  BucklingData,
  MeshConstraints,
  ModalData,
  OptimizeInput,
  SolutionData,
  SolveInput,
} from '@/engine/core'
import type { ConfirmOptions } from '@/ui/dialog'
import { identityRotation, partToUsage, turnRotation, type Rotation } from '@/model/orientation'
import { faceAreas, meanNormal, toMesh, type GeneratedMesh, type PartMesh } from '@/model/mesh'
import { UNITS } from '@/viewer/overlay/symbols'
import {
  FILAMENTS,
  findWeakPoints,
  fmt,
  group,
  loadArrows,
  loadResultant,
  meshConstraints,
  safetyVerdict,
  storedMaterial,
  supportGlyphs,
  usageToPart,
  updateSafety,
  useProjectStore,
  validateSupportOrLoad,
  type Load,
  type Result,
  type Support,
  type SupportTarget,
} from './project'
import { regionSamples } from '@/viewer/overlay/load-region'
import { displacementArrows, displacementGhosts, reactionArrows } from '@/viewer/overlay/symbols'
import { makeSolveInput } from './logic/solve-input'
import { valuesOf } from './logic/material'
import { displacementConflict } from './logic/supports'

it('groups digits in threes with a narrow no-break space from 4 digits on each side', () => {
  const cases = {
    '999': '999',
    '1234': '1\u202f234',
    '12345.6': '12\u202f345.6',
    '-12345': '-12\u202f345',
    '0.1234': '0.123\u202f4',
    '0.12345': '0.123\u202f45',
    '1234.5678': '1\u202f234.567\u202f8',
    '0': '0',
    '1e-7': '1e-7',
    '1.2345e-7': '1.234\u202f5e-7',
  }
  for (const [text, grouped] of Object.entries(cases)) expect(group(text)).toBe(grouped)
})

it('formats numbers with one decimal and no comma', () => {
  expect([1234567.89, 999.94, -12345, 0.04].map(fmt)).toEqual([
    '1\u202f234\u202f567.9',
    '999.9',
    '-12\u202f345',
    '0',
  ])
})

const core = vi.hoisted(() => ({
  loadStl: vi.fn<(bytes: Uint8Array) => Promise<PartMesh>>(),
  meshPart:
    vi.fn<
      (
        onProgress?: (stage: string, pass: number) => void,
        wallThickness?: number,
        infill?: number,
        constraints?: MeshConstraints,
        followCurvature?: boolean,
      ) => Promise<GeneratedMesh>
    >(),
  refinePart:
    vi.fn<
      (
        onProgress?: (stage: string, pass: number) => void,
        wallThickness?: number,
        infill?: number,
        constraints?: MeshConstraints,
        followCurvature?: boolean,
      ) => Promise<GeneratedMesh>
    >(),
  faceSizes: vi.fn<() => Promise<Float64Array>>(),
  infillEdges: vi.fn<(thickness: number, lineWidth: number) => Promise<Float32Array>>(),
  deleteFaces: vi.fn<(faces: number[]) => Promise<PartMesh>>(),
  restoreGeometry: vi.fn<() => Promise<PartMesh>>(),
  solvePart:
    vi.fn<
      (
        input: SolveInput,
        onProgress?: (stage: string, iteration: number, residual: number, p: number) => void,
      ) => Promise<SolutionData>
    >(),
  checkBuckling:
    vi.fn<
      (
        modes: number,
        onProgress?: (stage: string, iteration: number, residual: number, p: number) => void,
      ) => Promise<BucklingData>
    >(),
  checkModal:
    vi.fn<
      (
        modes: number,
        onProgress?: (stage: string, iteration: number, residual: number, p: number) => void,
      ) => Promise<ModalData>
    >(),
  cancelSolve: vi.fn<() => void>(),
  cancelBuckling: vi.fn<() => void>(),
  initGpu: vi.fn<() => Promise<string>>(),
  optimizePart:
    vi.fn<
      (
        input: OptimizeInput,
        onProgress?: (iteration: number, volume: number, preview?: Float32Array) => void,
      ) => Promise<{ mesh: PartMesh; fraction: number }>
    >(),
  askConfirm: vi.fn<(options: ConfirmOptions) => Promise<boolean>>(),
}))

vi.mock('@/ui/dialog', () => ({ askConfirm: core.askConfirm }))

vi.mock('@/engine/core', () => ({
  coreCount: () => 1,
  createCore: () => ({
    loadStl: core.loadStl,
    meshPart: core.meshPart,
    refinePart: core.refinePart,
    faceSizes: core.faceSizes,
    infillEdges: core.infillEdges,
    deleteFaces: core.deleteFaces,
    restoreGeometry: core.restoreGeometry,
    solvePart: core.solvePart,
    checkBuckling: core.checkBuckling,
    checkModal: core.checkModal,
    cancelSolve: core.cancelSolve,
    cancelBuckling: core.cancelBuckling,
    initGpu: core.initGpu,
    optimizePart: core.optimizePart,
    restoreMesh: vi.fn<() => Promise<void>>(async () => {}),
    dispose: () => {},
  }),
}))

beforeAll(() => initSync({ module: readFileSync('crates/core/pkg/feather_core_bg.wasm') }))
beforeEach(() => {
  setActivePinia(createPinia())
  core.loadStl.mockReset().mockImplementation(async (bytes) => toMesh(load_stl(bytes)))
  core.meshPart.mockReset()
  core.refinePart.mockReset()
  core.faceSizes.mockReset()
  core.infillEdges.mockReset().mockResolvedValue(new Float32Array())
  core.deleteFaces.mockReset()
  core.restoreGeometry.mockReset()
  core.solvePart.mockReset()
  core.checkBuckling.mockReset()
  core.checkModal.mockReset()
  core.cancelSolve.mockReset()
  core.cancelBuckling.mockReset()
  core.initGpu.mockReset()
  core.optimizePart.mockReset()
  core.askConfirm.mockReset()
})

const cube = () => new Uint8Array(readFileSync('crates/core/tests/data/cube_ascii.stl'))
const RZ90: Rotation = [0, -1, 0, 1, 0, 0, 0, 0, 1]
const RX_NEG90: Rotation = [1, 0, 0, 0, 0, 1, 0, -1, 0]
const generatedMesh = () => ({
  positions: new Float32Array(12),
  normals: new Float32Array(12),
  indices: new Uint32Array([0, 1, 2]),
  lineIndices: new Uint32Array([0, 1, 1, 2, 2, 0]),
  nodes: new Float64Array(12),
  linePositions: new Float32Array(12),
  warnings: ['Small cells remain.'],
  passes: 2,
  nodeCount: 4,
  tetCount: 1,
  tets: new Uint32Array(10),
  prismCount: 0,
  prisms: new Uint32Array(),
  pyramidCount: 0,
  pyramids: new Uint32Array(),
  rawCells: new Uint8Array([1]),
  wallVolume: 1,
  coreVolume: 0,
  nodeTags: new Uint32Array(8),
  boundaryTriangles: new Uint32Array(6),
  boundaryQuads: new Uint32Array(),
  boundaryFaceIds: new Uint32Array(1),
  surfaceNodes: new Uint32Array(3),
})

const solution = (): SolutionData => ({
  displacement: new Float32Array([30, 0, -20, 60, 0, 0, 0, 0, 0, 0, 0, 0]),
  volumeDisplacement: new Float32Array([10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120]),
  deformation: new Float32Array([3, 6, 0, 0]),
  stress: new Float32Array([1, 2, 3, 4]),
  stressComponents: new Float32Array([
    0, 0, 0, 0, 0, 40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
  ]),
  nodeRegions: new Uint8Array([0, 0, 0, 0]),
  surfaceNodes: new Uint32Array([0, 1, 2, 3]),
  maxDeformation: 6,
  maxDeformationAt: [30, 40, 50],
  maxVonMises: 4,
  maxVonMisesAt: [60, 70, 80],
  iterations: 50,
  openFaces: new Uint32Array([4]),
  loadFraction: 1,
  maxStrain: 0,
  warnings: ['The mesh volume is different from the part volume by 1.2 %.'],
  maxPlasticStrain: 0,
})

async function readyForSolve() {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.infill = 20
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addLoad('force', { type: 'face', ids: [1] })
  core.meshPart.mockResolvedValue(generatedMesh())
  await p.generateMesh()
  return p
}

async function startedStudy() {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  core.refinePart.mockResolvedValue({
    ...generatedMesh(),
    nodeCount: 8,
    tetCount: 2,
    prismCount: 3,
    linePositions: new Float32Array([2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
  })
  await p.refine()
  return p
}

it('imports an STL file and converts the size to mm', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  expect(p.part).toMatchObject({ name: 'cube.stl', triangles: 12 })
  p.unit = 'cm'
  expect(p.sizeMm).toEqual([20, 20, 20])
  expect(p.summaries[0]).toBe('cube.stl, 20 × 20 × 20 mm')
})

it('imports a replacement without a dialog when no step after Part is complete', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())

  await p.importBytes('new-cube.stl', cube())

  expect(p.part?.name).toBe('new-cube.stl')
  expect(core.askConfirm).not.toHaveBeenCalled()
})

it('computes the usage size from vertices after a 45 degree turn', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.turn(2, 45)
  expect(p.sizeMm![0]).toBeCloseTo(2 * Math.SQRT2)
  expect(p.sizeMm![1]).toBeCloseTo(2 * Math.SQRT2)
  expect(p.sizeMm![2]).toBeCloseTo(2)
})

it('sets the print direction from a face and keeps it in the part frame', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  expect(p.printDirection).toEqual([0, 0, 1])
  expect(p.printRotation).toEqual(identityRotation())
  expect(partToUsage(p.printDirection, p.rotation)).toEqual([0, 0, 1])
  p.turn(0, 90)
  const usage = partToUsage(p.printDirection, p.rotation)
  expect(usage[0]).toBeCloseTo(0)
  expect(usage[1]).toBeCloseTo(-1)
  expect(usage[2]).toBeCloseTo(0)
  p.turn(0, -90)

  const normal = meanNormal(p.part!.mesh, 0).normal
  p.setPrintFace(0)
  p.printDirection.forEach((value, axis) => expect(value).toBeCloseTo(-normal[axis]!))
  const direction = [...p.printDirection]
  p.turn(0, 90)
  expect(p.printDirection).toEqual(direction)
})

it('turns the print pose without changing the orientation in use', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const rotation = [...p.rotation]

  p.turnPrint(0, 90)
  p.printDirection.forEach((value, axis) => expect(value).toBeCloseTo([0, 1, 0][axis]!))
  expect(p.rotation).toEqual(rotation)

  const direction = [...p.printDirection]
  p.turnPrint(2, 90)
  expect(p.printDirection).toEqual(direction)
  expect(p.rotation).toEqual(rotation)
  expect(partToUsage([1, 0, 0], p.printRotation)[1]).toBeCloseTo(1)
})

it('uses the shortest face correction and retains an existing plate spin', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.turnPrint(2, 90)
  const current = [...p.printRotation]

  p.setPrintFace(0)
  expect(p.printRotation).toEqual(current)

  const face = 3
  const { normal } = meanNormal(p.part!.mesh, face)
  expect(normal).toEqual([1, 0, 0])
  p.setPrintFace(face)
  const expected = turnRotation(turnRotation(identityRotation(), 2, 90), 0, -90)
  p.printRotation.forEach((value, index) => expect(value).toBeCloseTo(expected[index]!))
  const placedNormal = partToUsage(normal, p.printRotation)
  placedNormal.forEach((value, axis) => expect(value).toBeCloseTo([0, 0, -1][axis]!))
})

it('computes weight from cell volumes, then adds self-weight in usage -Z', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  core.meshPart.mockResolvedValue({ ...generatedMesh(), wallVolume: 2, coreVolume: 6 })
  await p.generateMesh()
  expect(p.partWeight).toBeCloseTo(1240 * (2 + 0.2 * 6) * 1e-9 * 9.81)

  p.infill = 40
  await nextTick()
  const weight = 1240 * (2 + 0.4 * 6) * 1e-9 * 9.81
  expect(p.partWeight).toBeCloseTo(weight)
  p.selfWeight = true
  expect(p.totalLoad[0]).toBe(0)
  expect(p.totalLoad[1]).toBe(0)
  expect(p.totalLoad[2]).toBeCloseTo(-weight)
  p.turn(0, 90)
  expect(p.totalLoad[2]).toBeCloseTo(-weight)
})

it('remeshes after wall count and line width changes', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())

  p.walls++
  await nextTick()
  expect(p.volumeMesh).toBeNull()
  await p.runSolve()
  expect(core.meshPart).toHaveBeenCalledTimes(2)
  expect(core.meshPart.mock.calls[1]!.slice(1, 3)).toEqual([1.6, 0.2])

  p.lineWidth = 0.5
  await nextTick()
  expect(p.volumeMesh).toBeNull()
  await p.runSolve()
  expect(core.meshPart).toHaveBeenCalledTimes(3)
  expect(core.meshPart.mock.calls[2]!.slice(1, 3)).toEqual([2, 0.2])
})

it('passes the curved surface option to meshing and refinement and remeshes after a change', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  expect(p.followCurvature).toBe(false)
  expect(core.meshPart.mock.calls[0]![4]).toBe(false)

  p.followCurvature = true
  await nextTick()
  expect(p.volumeMesh).toBeNull()
  await p.runSolve()
  expect(core.meshPart.mock.calls[1]![4]).toBe(true)
  core.refinePart.mockResolvedValue(generatedMesh())
  await p.refine()
  expect(core.refinePart.mock.calls[0]![4]).toBe(true)
})

it('scales wall thickness to file units for meshing and refinement', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())

  p.unit = 'cm'
  await nextTick()
  expect(p.volumeMesh).toBeNull()
  await p.runSolve()

  expect(core.meshPart.mock.calls[1]![1]).toBeCloseTo(0.12)
  expect(core.meshPart.mock.calls[1]![2]).toBe(0.2)
  expect(core.solvePart.mock.calls[0]![0].wallThickness).toBeCloseTo(1.2)
  core.refinePart.mockResolvedValue(generatedMesh())
  await p.refine()
  expect(core.refinePart.mock.calls[0]![1]).toBeCloseTo(0.12)
  expect(core.refinePart.mock.calls[0]![2]).toBe(0.2)
})

it('reuses the mesh below 100 percent infill and remeshes across 100 percent', async () => {
  const p = await readyForSolve()
  const layered = p.volumeMesh
  core.solvePart.mockResolvedValue(solution())

  p.infill = 40
  await nextTick()
  expect(p.volumeMesh).toBe(layered)
  await p.runSolve()
  expect(core.meshPart).toHaveBeenCalledTimes(1)
  expect(core.solvePart.mock.calls[0]![0].infill).toBe(0.4)
  expect(p.result?.mesh).toBe(layered)
  expect(p.study).toHaveLength(1)

  p.infill = 100
  await nextTick()
  expect(p.volumeMesh).toBeNull()
  await p.runSolve()
  expect(core.meshPart).toHaveBeenCalledTimes(2)
  expect(core.meshPart.mock.calls[1]![1]).toBeCloseTo(1.2)
  expect(core.meshPart.mock.calls[1]![2]).toBe(1)
  expect(core.solvePart.mock.calls[1]![0].infill).toBe(1)
  expect(p.study).toHaveLength(1)

  p.infill = 80
  await nextTick()
  expect(p.volumeMesh).toBeNull()
  await p.runSolve()
  expect(core.meshPart).toHaveBeenCalledTimes(3)
  expect(core.meshPart.mock.calls[2]![1]).toBeCloseTo(1.2)
  expect(core.meshPart.mock.calls[2]![2]).toBe(0.8)
  expect(core.solvePart.mock.calls[2]![0].infill).toBe(0.8)
})

it('resets all active values from each picked preset', () => {
  const p = useProjectStore()
  p.infill = 20
  p.editMaterial('E', 3100)
  p.editMaterial('strengthZ', 99)
  p.editMaterial('infillExponent', 1)
  p.editMaterial('infillModulusExponent', 2)
  expect(p.coreStrength).toBeCloseTo(1.32 * 0.2)

  p.filament = 'PETG'

  expect(p.material).toMatchObject({
    E: 1600,
    nu: 0.38,
    density: 1270,
    yield: 35,
    hardening: 20,
    strengthXY: 38,
    strengthZ: 25,
    shearZ: 14,
    infillExponent: 1.89,
    infillModulusExponent: 1.37,
  })
})

it('copies preset values to Custom on the first edit and retains later edits', () => {
  const p = useProjectStore()
  p.editMaterial('E', 3100)
  p.editMaterial('density', 1300)
  p.editMaterial('E', Number.NaN)
  p.filament = 'PETG'

  p.filament = 'Custom'

  expect(p.material).toMatchObject({
    E: 3100,
    nu: 0.36,
    density: 1300,
    yield: 45,
    hardening: 20,
    strengthXY: 45,
    strengthZ: 26,
  })
  p.editMaterial('yield', 50)
  p.filament = 'PLA'
  p.filament = 'Custom'
  expect(p.material.yield).toBe(50)
  expect(p.material.E).toBe(3100)
})

it('replaces the Custom cache on an edit from another preset', () => {
  const p = useProjectStore()
  p.editMaterial('E', 3100)
  p.filament = 'PETG'
  p.filament = 'Custom'
  expect(p.material.E).toBe(3100)

  p.filament = 'ABS'
  p.editMaterial('nu', 0.4)
  p.filament = 'PLA'
  p.filament = 'Custom'

  expect(p.material).toMatchObject({
    E: 1900,
    nu: 0.4,
    density: 1040,
    yield: 29,
    hardening: 50,
    strengthXY: 31,
    strengthZ: 21,
  })
  expect(FILAMENTS[2]!.nu).toBe(0.35)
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
    target: { type: 'face', ids: [faceId] },
    value: 1,
    unit: 'MPa',
    sense: 'push',
  }
  const resultant = loadResultant(load, mesh, RZ90, p.unit)
  for (const [axis, value] of vector.entries()) expect(resultant[axis]).toBeCloseTo(-value * 100)
  expect(Math.hypot(...resultant)).toBeCloseTo(400)
})

const forceLoad = (id: number, value: number, faceIds = [0]): Load => ({
  id,
  kind: 'force',
  target: { type: 'face', ids: faceIds },
  unit: 'N',
  vector: [0, value, 0],
})

const force = (vector: [number, number, number]): Load => ({
  id: 1,
  kind: 'force',
  target: { type: 'face', ids: [0] },
  unit: 'N',
  vector,
})

const pressureLoad = (id: number, faceIds: number[]): Extract<Load, { kind: 'pressure' }> => ({
  id,
  kind: 'pressure',
  target: { type: 'face', ids: faceIds },
  value: 100,
  unit: 'kPa',
  sense: 'push',
})

const fixedOn = (type: SupportTarget['type'], id: number): Support => ({
  id: 1,
  kind: 'fixed',
  target: { type, ids: [id] },
})

it('keeps the tangent edges of the support and load targets in the mesh', () => {
  const mesh = { tangentEdges: new Uint32Array([5, 1, 2, 3, 0xffffffff]) } as PartMesh
  const zones = (supports: Support[], loads: Load[] = []) =>
    Array.from(meshConstraints(supports, loads, 10, [], mesh).zones)
  expect(zones([fixedOn('face', 0), fixedOn('vertex', 4)])).toEqual([])
  for (const support of [fixedOn('face', 2), fixedOn('edge', 5), fixedOn('vertex', 3)])
    expect(zones([support])).toEqual([3, 0, 0, 1, 5])
  expect(zones([], [pressureLoad(2, [1])])).toEqual([3, 0, 0, 1, 5])
})

it('converts usage vectors to part vectors with the transpose rotation', () => {
  expect(usageToPart([1, 0, 0], RZ90)).toEqual([0, -1, 0])
  expect(partToUsage([1, 0, 0], RZ90)).toEqual([0, 1, 0])
})

it('returns an edge force resultant in the part frame', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.addLoad('force', { type: 'edge', ids: [0] })
  expect(p.resultant(p.loads[0]!)).toEqual([0, 0, -10])

  p.turn(0, 90)
  for (const [axis, value] of [0, -10, 0].entries())
    expect(p.resultant(p.loads[0]!)[axis]).toBeCloseTo(value)
  p.updateLoad(p.loads[0]!.id, { unit: 'kg', vector: [1, 2, 3] })
  for (const [axis, value] of [9.81, 29.43, -19.62].entries())
    expect(p.resultant(p.loads[0]!)[axis]).toBeCloseTo(value)
})

it('defaults edge and vertex radii from the part bounding box', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.addLoad('force', { type: 'edge', ids: [0] })
  p.addLoad('force', { type: 'vertex', ids: [0] })
  p.addLoad('force', { type: 'face', ids: [0] })
  const radius = 0.025 * Math.hypot(...p.part!.size)
  expect(p.loads[0]).toMatchObject({ radius })
  expect(p.loads[1]).toMatchObject({ radius })
  expect(p.loads[2]).not.toHaveProperty('radius')
})

it('initializes a missing radius when a force target changes to an edge or vertex', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.addLoad('force', { type: 'face', ids: [0] })
  const id = p.loads[0]!.id
  p.updateLoad(id, { target: { type: 'edge', ids: [0] } })
  expect(p.loads[0]).toMatchObject({ radius: 0.025 * Math.hypot(...p.part!.size) })

  p.updateLoad(id, { target: { type: 'vertex', ids: [0] }, radius: 0.2 })
  p.updateLoad(id, { target: { type: 'edge', ids: [1] } })
  expect(p.loads[0]).toMatchObject({ radius: 0.2 })
})

const glyphMesh = (): PartMesh => ({
  positions: new Float32Array([0, 0, 0, 2, 0, 0, 0, 2, 0]),
  normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
  indices: new Uint32Array([0, 1, 2]),
  faceIds: new Uint32Array([0, 0, 0]),
  edgePositions: new Float32Array([0, 0, 0, 2, 0, 0]),
  edgeIds: new Uint32Array([0, 0]),
  triangleFace: new Uint32Array([0]),
  vertexPositions: new Float32Array([0, 0, 0]),
  faceCount: 1,
  edgeCount: 1,
})

const arc = (cx: number, cz: number, r: number, from: number, to: number, n: number) =>
  Array.from({ length: n }, (_, k) => {
    const a = from + (k * (to - from)) / n
    const b = from + ((k + 1) * (to - from)) / n
    return [cx + r * Math.cos(a), cz + r * Math.sin(a), cx + r * Math.cos(b), cz + r * Math.sin(b)]
  })
const triangle = [
  [0, 0, -0.2, 0.4],
  [0, 0, 0.2, 0.4],
  [-0.2, 0.4, 0.2, 0.4],
]
const glyphShapes = {
  fixed: [...triangle, ...[-0.1, 0.05, 0.2].map((x) => [x, 0.4, x - 0.1, 0.55])],
  rests: [
    ...triangle,
    ...arc(-0.1, 0.5, 0.1, 0, 2 * Math.PI, 8),
    ...arc(0.1, 0.5, 0.1, 0, 2 * Math.PI, 8),
  ],
  lift: [
    ...arc(0, 0.25, 0.25, 0, -Math.PI, 12),
    [-0.25, 0.25, 0.25, 0.25],
    ...[-0.15, 0.05, 0.25].map((x) => [x, 0.25, x - 0.1, 0.4]),
  ],
}

for (const kind of ['fixed', 'rests', 'lift'] as const) {
  for (const target of ['face', 'edge', 'vertex'] as const) {
    it(`places ${kind} support glyphs on a ${target} target`, () => {
      const mesh = glyphMesh()
      const samples =
        target === 'face'
          ? regionSamples(mesh, [0], 0.5, 16).samples
          : (target === 'edge' ? [0.25, 0.75, 1.25, 1.75] : [0]).map((x) => ({
              position: [x, 0, 0] as [number, number, number],
              normal: [0, 0, 1] as [number, number, number],
            }))
      const support: Support = { id: 1, kind, target: { type: target, ids: [0] } }
      const data = supportGlyphs([support], mesh, 10)
      const doubled = target === 'vertex' ? [supportGlyphs([support], mesh, 20)] : []
      const shape = glyphShapes[kind]
      const count = { fixed: 6, rests: 19, lift: 16 }[kind]
      const halfWidth = { fixed: 0.2, rests: 0.2, lift: 0.25 }[kind] * 1.6
      const height = { fixed: 0.55, rests: 0.6, lift: 0.4 }[kind] * 1.6
      expect(shape).toHaveLength(count)
      expect(data).toHaveLength(samples.length * count * 6)

      for (const [glyph, sample] of samples.entries()) {
        const offset = glyph * count * 6
        const xs: number[] = []
        const zs: number[] = []
        for (const [segment, [x0, z0, x1, z1]] of shape.entries()) {
          const start = offset + segment * 6
          expect(data[start]).toBeCloseTo(sample.position[0]! + x0! * 1.6)
          expect(data[start + 1]).toBeCloseTo(sample.position[1]!)
          expect(data[start + 2]).toBeCloseTo(z0! * 1.6)
          expect(data[start + 3]).toBeCloseTo(sample.position[0]! + x1! * 1.6)
          expect(data[start + 5]).toBeCloseTo(z1! * 1.6)
          xs.push(data[start]! - sample.position[0]!, data[start + 3]! - sample.position[0]!)
          zs.push(data[start + 2]!, data[start + 5]!)
        }
        expect(Math.max(...xs.map(Math.abs))).toBeLessThanOrEqual(halfWidth + 1e-6)
        expect(Math.min(...zs)).toBeCloseTo(0)
        expect(Math.max(...zs)).toBeCloseTo(height)
        for (const scaled of doubled)
          for (let i = 0; i < count * 6; i++) {
            const axis = i % 3
            expect(scaled[offset + i]).toBeCloseTo(
              sample.position[axis]! + 2 * (data[offset + i]! - sample.position[axis]!),
            )
          }
      }
    })
  }
}

it('spreads support glyphs over the zone of a picked point', () => {
  const corners = [
    [0, 0, 0, 10, 0, 0, 10, 10, 0],
    [0, 0, 0, 10, 10, 0, 0, 10, 0],
    [0, 0, 0, 0, 10, 0, 0, 10, 10],
    [0, 0, 0, 0, 10, 10, 0, 0, 10],
  ]
  const mesh: PartMesh = {
    positions: new Float32Array(corners.flat()),
    normals: new Float32Array(
      [0, 1, 2, 3].flatMap((t) => [0, 1, 2].flatMap(() => (t < 2 ? [0, 0, 1] : [1, 0, 0]))),
    ),
    indices: Uint32Array.from({ length: 12 }, (_, i) => i),
    faceIds: new Uint32Array(12),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array([0, 0, 1, 1]),
    vertexPositions: new Float32Array([2, 5, 0]),
    faceCount: 2,
    edgeCount: 0,
  }
  const tips = (kind: 'fixed' | 'rests', radius?: number) => {
    const count = kind === 'fixed' ? 6 : 19
    const data = supportGlyphs(
      [{ id: 1, kind, target: { type: 'vertex', ids: [0] }, radius }],
      mesh,
      20,
    )
    return Array.from({ length: data.length / (count * 6) }, (_, glyph) => {
      const offset = glyph * count * 6
      return {
        tip: Array.from(data.slice(offset, offset + 3)),
        left: Array.from(data.slice(offset + 3, offset + 6)),
      }
    })
  }

  const rests = tips('rests', 4)
  expect(rests.length).toBeGreaterThan(4)
  expect(rests.length).toBeLessThanOrEqual(16)
  for (const { tip, left } of rests) {
    expect(Math.hypot(tip[0]! - 2, tip[1]! - 5, tip[2]!)).toBeLessThanOrEqual(4)
    expect(tip[2]).toBeCloseTo(0)
    expect(Math.abs(left[2]!)).toBeCloseTo(20 * 0.16 * 0.4)
  }
  const fixed = tips('fixed', 4)
  expect(fixed.some(({ tip }) => Math.abs(tip[0]!) < 1e-6 && tip[2]! > 0)).toBe(true)
  for (const { tip } of fixed)
    expect(Math.hypot(tip[0]! - 2, tip[1]! - 5, tip[2]!)).toBeLessThanOrEqual(4)
  expect(tips('rests')).toEqual([{ tip: [2, 5, 0], left: expect.any(Array) }])
})

it('scales the support glyph count on faces and edges with the zoom, from 1 to 16', () => {
  const mesh = glyphMesh()
  const count = (type: 'face' | 'edge', radius: number) =>
    supportGlyphs([{ id: 1, kind: 'fixed', target: { type, ids: [0] } }], mesh, radius).length / 36
  expect([10, 20, 1000].map((radius) => count('edge', radius))).toEqual([4, 2, 1])
  expect(count('face', 1)).toBe(16)
  expect(count('face', 10)).toBeGreaterThan(count('face', 20))
  expect(count('face', 1000)).toBe(1)
})

it('uses joint face samples for support glyphs and spreads load arrows over the faces', () => {
  const mesh: PartMesh = {
    positions: new Float32Array([
      0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 0, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, 2, 0, 0, 2, 1, 0, 1, 0, 0, 2,
      1, 0, 1, 1, 0,
    ]),
    normals: new Float32Array(36),
    indices: Uint32Array.from({ length: 12 }, (_, i) => i),
    faceIds: new Uint32Array(),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array([0, 0, 1, 1]),
    vertexPositions: new Float32Array(),
    faceCount: 2,
    edgeCount: 0,
  }
  const { samples } = regionSamples(mesh, [0, 1, 2, 3], 0.5, 16)
  const support: Support = { id: 1, kind: 'fixed', target: { type: 'face', ids: [1, 0] } }
  const glyphs = supportGlyphs([support], mesh, 10)
  const arrows = loadArrows([pressureLoad(1, [1, 0])], mesh, identityRotation(), 'mm', 1)

  expect(glyphs).toHaveLength(samples.length * 6 * 6)
  for (const [i, sample] of samples.entries()) {
    expect(glyphs[i * 36]).toBeCloseTo(sample.position[0]!)
    expect(glyphs[i * 36 + 1]).toBeCloseTo(sample.position[1]!)
  }
  const tails = Array.from({ length: arrows.length / 6 }, (_, i) => arrows.slice(i * 6, i * 6 + 3))
  expect(tails.some(([x]) => x! < 1)).toBe(true)
  expect(tails.some(([x]) => x! > 1)).toBe(true)
  for (const [x, y] of tails) {
    expect(x).toBeGreaterThanOrEqual(0)
    expect(x).toBeLessThanOrEqual(2)
    expect(y).toBeGreaterThanOrEqual(0)
    expect(y).toBeLessThanOrEqual(1)
  }
})

const faceZ = (mesh: PartMesh, face: number) =>
  mesh.positions[mesh.indices[mesh.triangleFace.indexOf(face) * 3]! * 3 + 2]!

it('scales force arrows by surface traction and applies the usage-to-part direction', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const loads = [forceLoad(1, 10, [1]), forceLoad(2, 20, [0, 1, 2, 3, 4, 5])]
  const [firstFaceCount, secondCount] = loads.map(
    (load) => loadArrows([load], p.part!.mesh, RX_NEG90, 'mm', 100).length / 6,
  )
  const count = firstFaceCount! + secondCount!
  const arrows = loadArrows(loads, p.part!.mesh, RX_NEG90, 'mm', 100)
  expect(arrows).toHaveLength(count * 6)
  const length = (arrow: number) =>
    Math.hypot(
      ...[0, 1, 2].map((axis) => arrows[arrow * 6 + 3 + axis]! - arrows[arrow * 6 + axis]!),
    )
  expect(length(0)).toBeCloseTo(40)
  expect(length(firstFaceCount!)).toBeCloseTo(40 / 3)
  expect(length(count - 1)).toBeCloseTo(40 / 3)
  const direction = [0, 1, 2].map((axis) => (arrows[3 + axis]! - arrows[axis]!) / length(0))
  expect(direction[0]).toBeCloseTo(0)
  expect(direction[1]).toBeCloseTo(0)
  expect(direction[2]).toBeCloseTo(1)
  const z = faceZ(p.part!.mesh, 1)
  expect(arrows[2]).toBeCloseTo(z + 40 * 0.01)
  expect(arrows[5]).toBeCloseTo(z + 40 * 1.01)
})

const lineLength = (line: number[]) =>
  Math.hypot(...[0, 1, 2].map((axis) => line[3 + axis]! - line[axis]!))

it('gives one reaction arrow per support item, scaled with the load totals, and none for contact', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const mesh = p.part!.mesh
  const outward = (face: number, size: number) => meanNormal(mesh, face).normal.map((n) => n * size)
  const items: (Support | Load)[] = [
    { id: 1, kind: 'fixed', target: { type: 'face', ids: [0] } },
    { id: 2, kind: 'rests', target: { type: 'face', ids: [1] } },
    { id: 3, kind: 'contact', target: { type: 'face', ids: [2] } },
    forceLoad(4, 10, [3]),
  ]
  const reactions = [
    { id: 1, force: outward(0, 30) },
    { id: 2, force: outward(1, 15) },
    { id: 3, force: outward(2, 5) },
  ]
  const arrows = reactionArrows(reactions, items, mesh, identityRotation(), 'mm', 100)
  expect(arrows.map(({ id }) => id)).toEqual([1, 2])
  expect(lineLength(arrows[0]!.line)).toBeCloseTo(40)
  expect(lineLength(arrows[1]!.line)).toBeCloseTo(20)
  expect(arrows[0]!.force).toBe(reactions[0]!.force)
  const heavier = reactionArrows(
    reactions,
    items.map((item) => (item.id === 4 ? forceLoad(4, 60, [3]) : item)),
    mesh,
    identityRotation(),
    'mm',
    100,
  )
  expect(lineLength(heavier[0]!.line)).toBeCloseTo(20)
  const normal = meanNormal(mesh, 0).normal
  const into = [normal[1], normal[2], normal[0]].map(
    (t, axis) => (10 * (t - 0.04 * normal[axis]!)) / Math.hypot(1, 0.04),
  )
  const [grazing] = reactionArrows(
    [{ id: 1, force: into }],
    items,
    mesh,
    identityRotation(),
    'mm',
    1,
  )
  expect(lineLength(grazing!.line)).toBeCloseTo(0.4, 9)
})

it('places edge and vertex force arrows only inside the target radius', () => {
  const mesh = glyphMesh()
  const radius = 0.5
  for (const type of ['edge', 'vertex'] as const) {
    const load: Extract<Load, { kind: 'force' }> = {
      id: 1,
      kind: 'force',
      target: { type, ids: [0] },
      unit: 'N',
      vector: [0, 0, -10],
      radius,
    }
    const arrows = loadArrows([load], mesh, identityRotation(), 'mm', 1)
    expect(arrows.length).toBeGreaterThan(6)
    for (let index = 0; index < arrows.length; index += 6) {
      const [x, y] = [arrows[index + 3]!, arrows[index + 4]!]
      const along = type === 'vertex' ? 0 : Math.max(0, Math.min(2, x))
      expect(Math.hypot(x - along, y)).toBeLessThanOrEqual(radius)
    }
  }
})

it('puts the head of a pushing force on the surface and the tail on tangent faces, never inside', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const mesh = p.part!.mesh
  const at = (index: number, axis: number) => mesh.edgePositions[index * 3 + axis]
  const segment = [...Array(mesh.edgeIds.length / 2).keys()].find((s) =>
    [2 * s, 2 * s + 1].every((index) => at(index, 1) === 1 && at(index, 2) === 1),
  )!
  const load: Load = {
    id: 1,
    kind: 'force',
    target: { type: 'edge', ids: [mesh.edgeIds[segment * 2]!] },
    unit: 'N',
    vector: [0, 0, -10],
    radius: 1,
  }
  const arrows = loadArrows([load], mesh, identityRotation(), 'mm', 10)
  const lines = Array.from({ length: arrows.length / 6 }, (_, i) => arrows.slice(i * 6, i * 6 + 6))
  expect(lines.some(([, , , , , z]) => z! > 0.99 && z! < 1.05)).toBe(true)
  expect(lines.some(([, y, z, , , tipZ]) => y! > 0.99 && y! < 1.05 && tipZ! < z! - 1)).toBe(true)
  for (const line of lines)
    for (const t of [0, 0.25, 0.5, 0.75, 1]) {
      const point = [0, 1, 2].map((axis) => line[axis]! + t * (line[axis + 3]! - line[axis]!))
      expect(Math.max(...point.map(Math.abs))).toBeGreaterThan(0.99)
    }
})

it('puts the head of a force slightly into a flat face on the surface and the tail of a tangent force', () => {
  const angle = (10 * Math.PI) / 180
  const into = loadArrows(
    [force([Math.cos(angle), 0, -Math.sin(angle)])],
    glyphMesh(),
    identityRotation(),
    'mm',
    1,
  )
  const tangent = loadArrows([force([1, 0, 0])], glyphMesh(), identityRotation(), 'mm', 1)
  expect(into.length).toBeGreaterThan(0)
  expect(tangent.length).toBeGreaterThan(0)
  for (let index = 0; index < into.length; index += 6) {
    expect(into[index + 5]).toBeCloseTo(0.004)
    expect(into[index + 2]).toBeCloseTo(0.004 + 0.4 * Math.sin(angle))
  }
  for (let index = 0; index < tangent.length; index += 6) {
    expect(tangent[index + 2]).toBeCloseTo(0.004)
    expect(tangent[index + 3]! - tangent[index]!).toBeCloseTo(0.4)
  }
})

it('stops arrow shafts before they pass through other parts of the surface', () => {
  const mesh: PartMesh = {
    positions: new Float32Array([0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 1, 0, 2, 1, 2, 0, 1]),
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
  const arrows = loadArrows([pressureLoad(1, [0])], mesh, identityRotation(), 'mm', 10)
  expect(arrows.length).toBeGreaterThan(0)
  for (const value of arrows.filter((_, index) => index % 3 === 2)) {
    expect(value).toBeGreaterThan(0)
    expect(value).toBeLessThan(1)
  }
})

it('scales pressure arrows by surface traction and anchors push and pull', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const z = faceZ(p.part!.mesh, 0)
  const loads: Load[] = [
    pressureLoad(1, [0]),
    pressureLoad(2, [0, 1]),
    { ...pressureLoad(3, [0]), sense: 'pull' },
  ]
  const [face0Count, jointCount] = loads.map(
    (load) => loadArrows([load], p.part!.mesh, identityRotation(), 'mm', 100).length / 6,
  )
  const pull = face0Count! + jointCount!
  const count = pull + face0Count!
  const arrows = loadArrows(loads, p.part!.mesh, identityRotation(), 'mm', 100)
  expect(arrows).toHaveLength(count * 6)
  const length = (arrow: number) =>
    Math.hypot(
      ...[0, 1, 2].map((axis) => arrows[arrow * 6 + 3 + axis]! - arrows[arrow * 6 + axis]!),
    )
  expect(length(0)).toBeCloseTo(40)
  expect(length(face0Count!)).toBeCloseTo(40)
  expect(length(pull - 1)).toBeCloseTo(40)
  const zDirection = (arrow: number) =>
    (arrows[arrow * 6 + 5]! - arrows[arrow * 6 + 2]!) / length(arrow)
  expect(zDirection(0)).toBeCloseTo(1)
  for (let i = face0Count!; i < pull; i++) expect(Math.abs(zDirection(i))).toBeCloseTo(1)
  expect(zDirection(pull)).toBeCloseTo(-1)
  expect(arrows[5]).toBeCloseTo(z - 40 * 0.01)
  expect(arrows[2]).toBeCloseTo(z - 40 * 1.01)
  expect(arrows[pull * 6 + 2]).toBeCloseTo(z - 40 * 0.01)
  expect(arrows[pull * 6 + 5]).toBeCloseTo(z - 40 * 1.01)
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
    identityRotation(),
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

it('shows the loading state while a file or a study opens', async () => {
  const p = useProjectStore()
  for (const [request, name] of [
    [() => p.importFile(new File([cube() as Uint8Array<ArrayBuffer>], 'cube.stl')), 'cube.stl'],
    [() => p.importFile(new File(['bad'], 'bad.stl')), undefined],
    [() => p.importFile(new File(['bad'], 'bad.fea')), undefined],
    [() => p.openStudy('missing'), undefined],
  ] as const) {
    p.error = ''
    const opening = request()
    expect(p.loading).toBe(true)
    await opening
    expect(p.loading).toBe(false)
    expect([p.part?.name, p.error === '']).toEqual([name, !!name])
  }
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
  progress('Feature separation', 2)
  expect(p.meshStage).toBe('Feature separation')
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
  for (const kind of ['rests', 'lift'] as const) {
    expect(validateSupportOrLoad({ ...fixed, kind, target: { type: 'face', ids: [2] } })).toBe('')
    expect(validateSupportOrLoad({ ...fixed, kind, target: { type: 'face', ids: [1, 2] } })).toBe(
      '',
    )
    expect(validateSupportOrLoad({ ...fixed, kind, target: { type: 'edge', ids: [1] } })).toBe(
      'Select one or more faces, or picked points.',
    )
    const points: Support = { ...fixed, kind, target: { type: 'vertex', ids: [8, 9] } }
    expect(validateSupportOrLoad(points, 8)).toBe('')
    for (const base of [9, Infinity])
      expect(validateSupportOrLoad(points, base)).toBe(
        'Select one or more faces, or picked points.',
      )
  }
  for (const target of [
    { type: 'face', ids: [1, 2] },
    { type: 'edge', ids: [1] },
    { type: 'vertex', ids: [3] },
  ] as Support['target'][]) {
    const contact: Support = { ...fixed, kind: 'contact', target }
    expect(validateSupportOrLoad(contact)).toBe('Select at least one face for contact side B.')
    expect(validateSupportOrLoad({ ...contact, bFaces: [4] })).toBe('')
  }
  expect(
    validateSupportOrLoad(
      { ...fixed, kind: 'contact', target: { type: 'vertex', ids: [9] }, bFaces: [4] },
      8,
    ),
  ).toBe('Contact side A cannot use picked points.')
  const edge: Support = { ...fixed, target: { type: 'edge', ids: [1] }, radius: 0.5 }
  expect(validateSupportOrLoad(edge)).toBe('')
  expect(validateSupportOrLoad({ ...fixed, radius: 0 })).toBe('')
  expect(validateSupportOrLoad({ ...edge, radius: 0 })).toBe('')
  for (const radius of [-1, Number.NaN, Number.POSITIVE_INFINITY])
    expect(validateSupportOrLoad({ ...edge, radius })).toBe('Enter a radius of zero or more.')
})

it('reports load selection, value, vector and radius errors', () => {
  const pressure: Load = {
    id: 1,
    kind: 'pressure',
    target: { type: 'face', ids: [0, 2] },
    value: 100,
    unit: 'kPa',
    sense: 'push',
  }
  const force: Load = {
    id: 2,
    kind: 'force',
    target: { type: 'face', ids: [1] },
    unit: 'N',
    vector: [0, 0, -1],
  }
  expect(validateSupportOrLoad(pressure)).toBe('')
  expect(validateSupportOrLoad(force)).toBe('')
  expect(validateSupportOrLoad({ ...force, vector: [1, 2, 3] })).toBe('')
  for (const vector of [
    [0, 0, 0],
    [Number.NaN, 0, 1],
    [Number.POSITIVE_INFINITY, 0, 1],
  ] as [number, number, number][])
    expect(validateSupportOrLoad({ ...force, vector })).toBe('Set a force vector that is not zero.')
  const edgeForce: Load = {
    ...force,
    target: { type: 'edge', ids: [1] },
    radius: 0.1,
  }
  expect(validateSupportOrLoad(edgeForce)).toBe('')
  for (const radius of [0, -1, Number.NaN, Number.POSITIVE_INFINITY])
    expect(validateSupportOrLoad({ ...edgeForce, radius })).toBe(
      'Enter a radius greater than zero.',
    )
  expect(validateSupportOrLoad({ ...pressure, target: { type: 'edge', ids: [1] } })).toBe(
    'Pressure can be applied to faces only.',
  )
  for (const item of [pressure, force]) {
    expect(validateSupportOrLoad({ ...item, target: { type: 'face', ids: [] } })).toBe(
      'Select at least one face.',
    )
  }
  for (const value of [0, -1, Number.NaN, Number.POSITIVE_INFINITY])
    expect(validateSupportOrLoad({ ...pressure, value })).toBe('Enter a value greater than zero.')
})

it('validates displacements and reports their conflicts', () => {
  const item: Load = {
    id: 3,
    kind: 'displacement',
    target: { type: 'face', ids: [1] },
    unit: 'mm',
    vector: [0, 0, -1],
    others: 'free',
  }
  expect(validateSupportOrLoad(item)).toBe('')
  expect(validateSupportOrLoad({ ...item, vector: [0, 0, 0] })).toBe(
    'Set a displacement that is not zero.',
  )
  const edge: Load = { ...item, target: { type: 'edge', ids: [2] } }
  expect(validateSupportOrLoad(edge)).toBe('')
  expect(validateSupportOrLoad({ ...edge, radius: 0 })).toBe('')
  expect(validateSupportOrLoad({ ...edge, radius: -1 })).toBe('Enter a radius of zero or more.')

  const fixed: Support = { id: 1, kind: 'fixed', target: { type: 'face', ids: [0, 1] } }
  const rests: Support = { ...fixed, kind: 'rests' }
  expect(displacementConflict(item, [rests], [item])).toBe('')
  expect(displacementConflict(item, [fixed], [item])).toBe('An entity is also in a fixed support.')
  expect(displacementConflict(item, [], [item, { ...item, id: 4 }])).toBe(
    'An entity is also in another displacement.',
  )
  expect(displacementConflict(item, [], [item, { ...item, id: 4, target: edge.target }])).toBe('')
})

it('passes one displacement block per item to the solve, and no force for it', () => {
  const loads: Load[] = [
    {
      id: 1,
      kind: 'displacement',
      target: { type: 'face', ids: [4, 5] },
      unit: 'mm',
      vector: [0, 0, -2],
      others: 'free',
    },
    {
      id: 2,
      kind: 'displacement',
      target: { type: 'vertex', ids: [3, 8] },
      unit: 'mm',
      vector: [1, 0, 0],
      radius: 0.5,
      others: 'fixed',
    },
  ]
  const input = (items: Load[]) =>
    makeSolveInput(
      [],
      items,
      identityRotation(),
      'cm',
      valuesOf(FILAMENTS[0]!),
      null,
      false,
      1,
      1,
      false,
      false,
      false,
      false,
      true,
      8,
      [1, 2, 3],
    )
  const solveInput = input(loads)
  expect(solveInput.loadValues).toHaveLength(0)
  expect([...solveInput.displacements!]).toEqual([
    2, 4, 5, 0, 0, 0, 0, 0, 0, -2, 0, 0, 0, 1, 3, 1, 10, 20, 30, 5, 1, 0, 0, 1,
  ])
  expect(input([]).displacements).toBeUndefined()
})

const item = (
  vector: [number, number, number],
  others: 'free' | 'fixed' = 'free',
  target: Load['target'] = { type: 'vertex', ids: [0] },
): Load => ({ id: 1, kind: 'displacement', target, unit: 'mm', vector, others })
const round = (values: Float32Array) => Array.from(values, (value) => +value.toFixed(6))

it('allows a study with displacements and no load, and draws one arrow for each sample', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addLoad('displacement', { type: 'face', ids: [1] })
  expect(p.loads[0]).toMatchObject({ unit: 'mm', vector: [0, 0, -1], others: 'free' })
  expect(p.canGo(3)).toBe(true)
  p.addLoad('displacement', { type: 'face', ids: [1] })
  expect(p.itemErrors.get(p.loads[1]!.id)).toBe(
    'Displacement: An entity is also in another displacement.',
  )
  expect(p.canGo(3)).toBe(false)

  const mesh = glyphMesh()
  const arrows = (loads: Load[], unit: 'mm' | 'cm' = 'mm') =>
    displacementArrows(loads, mesh, identityRotation(), unit, 10)

  const free = arrows([item([0, 0, 1])])
  expect(round(free.arrows)).toEqual([0, 0, 0, 0, 0, 1])
  expect(free.marks).toHaveLength(0)
  expect(round(arrows([item([0, 0, -1])]).arrows)).toEqual([0, 0, 0, 0, 0, -1])
  expect(round(arrows([item([0, 0, 20])], 'cm').arrows)).toEqual([0, 0, 0, 0, 0, 2])
  expect(round(arrows([item([30, 0, 0])]).arrows)).toEqual([0, 0, 0, 30, 0, 0])
  const fixed = arrows([item([0, 0, 1], 'fixed')])
  expect(fixed.marks).toHaveLength(4 * 6)
  for (let z = 2; z < fixed.marks.length; z += 3) {
    expect(fixed.marks[z]).toBeGreaterThanOrEqual(-1e-6)
    expect(fixed.marks[z]).toBeLessThanOrEqual(0.2 + 1e-6)
  }
  const onFace = arrows([item([0, 0, 0.5], 'free', { type: 'face', ids: [0] })])
  expect(onFace.arrows.length).toBeGreaterThan(6)
  for (let k = 0; k < onFace.arrows.length; k += 6) {
    expect(onFace.arrows[k + 2]).toBeCloseTo(0)
    expect(onFace.arrows[k + 5]).toBeCloseTo(0.5)
  }
  expect(arrows([item([0, 0, 0])]).arrows).toHaveLength(0)

  const ghosts = (
    target: Load['target'],
    unit: 'mm' | 'cm' = 'mm',
    rotation = identityRotation(),
  ) => displacementGhosts([item([0.01, 0, 5], 'free', target)], mesh, rotation, unit)
  const face = ghosts({ type: 'face', ids: [0] })
  expect(round(face.fill)).toEqual([0.01, 0, 5, 2.01, 0, 5, 0.01, 2, 5])
  expect(face.lines).toHaveLength(3 * 6)
  expect(round(ghosts({ type: 'edge', ids: [0] }).lines)).toEqual([0.01, 0, 5, 2.01, 0, 5])
  expect(round(ghosts({ type: 'vertex', ids: [0] }, 'cm').points)).toEqual([0.001, 0, 0.5])
  expect(round(ghosts({ type: 'vertex', ids: [0] }, 'mm', RX_NEG90).points)).toEqual(
    round(new Float32Array(usageToPart([0.01, 0, 5], RX_NEG90))),
  )
  expect(displacementGhosts([item([0, 0, 0])], mesh, identityRotation(), 'mm').points).toHaveLength(
    0,
  )
})

it('checks each item and reports its first validation problem', () => {
  const p = useProjectStore()
  p.addSupport('fixed', { type: 'edge', ids: [2] })
  p.addLoad('pressure', { type: 'face', ids: [] })
  p.updateLoad(p.loads[0]!.id, { value: 0 })
  expect(p.supportChecks.slice(4)).toEqual([
    { ok: true, text: 'Fixed support is valid.', id: p.supports[0]!.id },
    { ok: false, text: 'Pressure load: Select at least one face.', id: p.loads[0]!.id },
  ])
  expect([...p.itemErrors]).toEqual([[p.loads[0]!.id, 'Pressure load: Select at least one face.']])
})

it('gates later steps on support checks', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  expect(p.canGo(2)).toBe(true)
  expect(p.canGo(3)).toBe(false)
  expect(p.canSolve).toBe(false)
  expect(p.freeMode).toBeNull()

  p.addSupport('rests', { type: 'face', ids: [0] })
  expect(p.freeMode?.vector).toHaveLength(6)
  const [support, , rigid] = p.supportChecks
  expect(support).toEqual({ ok: true, text: 'At least one support is set.' })
  expect(rigid?.ok).toBe(false)
  expect(rigid?.text).toMatch(/^The part can (slide along|turn around) [XYZ]\.$/)
  expect(p.freeMode?.center).toHaveLength(3)
  p.updateSupport(p.supports[0]!.id, { kind: 'fixed' })
  expect(p.freeMode).toBeNull()
  p.addLoad('force', { type: 'face', ids: [1] })
  expect(p.canGo(3)).toBe(true)
  expect(p.canGo(4)).toBe(false)
  p.result = {
    mesh: generatedMesh(),
    stressComponents: new Float32Array(6),
    nodeRegions: new Uint8Array([1]),
    nodePositions: new Float32Array(3),
    volumeDisplacement: new Float32Array(),
    surfaceNodes: new Uint32Array([0]),
    fi: new Float32Array([0]),
    wallFI: new Float32Array([0]),
    coreFI: new Float32Array([0]),
    cause: new Uint8Array([0]),
    detail: new Uint8Array([0]),
    minSafetyFactor: 1,
    minSafetyFactorAt: [0, 0, 0],
    minSafetyFactorNode: 0,
    minSafetyStress: 0,
    weakestCause: 'material',
    maxDeformation: 1,
    maxDeformationAt: [0, 0, 0],
    maxDeformationNode: 0,
    maxVonMises: 1,
    maxVonMisesAt: [0, 0, 0],
    loadFraction: 1,
    maxStrain: 0,
    warnings: [],
    maxPlasticStrain: 0,
    openFaces: new Uint32Array(),
    fields: {
      displacement: new Float32Array(),
      deformation: new Float32Array(),
      stress: new Float32Array(),
      safetyFactor: new Float32Array(),
    },
  }
  expect(p.canGo(4)).toBe(true)

  p.updateLoad(p.loads[0]!.id, { target: { type: 'face', ids: [0] } })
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
  p.addLoad('force', { type: 'face', ids: [1] })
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

  p.addLoad('force', { type: 'face', ids: [] })
  const forceId = p.loads[0]!.id
  expect(p.loads[0]).toMatchObject({
    target: { type: 'face', ids: [] },
    unit: 'N',
    vector: [0, 0, -10],
  })
  expect(validateSupportOrLoad(p.loads[0]!)).toBe('Select at least one face.')
  p.updateLoad(forceId, { unit: 'kg', vector: [0, 0, 0] })
  expect(p.loads[0]).toMatchObject({ unit: 'kg', vector: [0, 0, 0] })

  p.addLoad('pressure', { type: 'face', ids: [0, 1] })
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

it('opens the pick dialog from a click in step 2 and edits the open item', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.step = 1
  p.select({ type: 'face', id: 0 }, false, { point: [1, 2, 3], screen: [10, 20] })
  expect(p.pick).toBeNull()

  p.step = 2
  p.select({ type: 'face', id: 0 }, false, { point: [1, 2, 3], screen: [10, 20] })
  expect(p.pick).toEqual({
    point: [1, 2, 3],
    pointId: 0,
    screen: [10, 20],
    choice: null,
    addMore: false,
    clicked: { target: { type: 'face', ids: [0] }, point: [1, 2, 3], open: true },
  })
  p.select({ type: 'face', id: 1 }, true)
  expect(p.selection).toEqual({ type: 'face', ids: [0, 1] })
  expect(p.pick!.clicked).toBeUndefined()
  p.select({ type: 'face', id: 1 }, true)
  p.select({ type: 'face', id: 0 }, true)
  expect(p.selection).toEqual({ type: 'face', ids: [0] })

  p.addSupport('fixed', { ...p.selection, ids: [...p.selection.ids] })
  const supportId = p.supports[0]!.id
  expect(p.openId).toBe(supportId)
  expect(p.pick).toMatchObject({ point: [1, 2, 3], screen: [10, 20], choice: 'support' })
  p.select({ type: 'face', id: 0 })
  expect(p.openId).toBe(supportId)
  p.pick!.addMore = true
  p.select({ type: 'edge', id: 2 })
  p.select({ type: 'edge', id: 3 }, true)
  expect(p.supports[0]!.target).toEqual({ type: 'edge', ids: [2, 3] })
  expect(p.supports[0]!.radius).toBeGreaterThan(0)
  p.pick!.addMore = false

  p.select({ type: 'vertex', id: 4 }, false, { point: null, screen: [5, 6] })
  expect(p.openId).toBeNull()
  expect(p.supports[0]!.target).toEqual({ type: 'edge', ids: [2, 3] })
  expect(p.pick).toEqual({
    point: null,
    pointId: 4,
    screen: [5, 6],
    choice: null,
    addMore: false,
  })
  p.addLoad('force', { type: 'vertex', ids: [4] })
  const loadId = p.loads[0]!.id
  p.updateLoad(loadId, { kind: 'pressure' })
  expect(p.loads[0]).toMatchObject({
    id: loadId,
    kind: 'pressure',
    target: { type: 'vertex', ids: [4] },
  })

  p.openItem(supportId)
  expect(p.pick).toEqual({ point: null, screen: null, choice: 'support', addMore: false })
  expect(p.selection).toEqual({ type: 'edge', ids: [2, 3] })
  p.removeLoad(loadId)
  expect(p.openId).toBe(supportId)
  p.removeSupport(supportId)
  expect(p.openId).toBeNull()
  expect(p.pick).toBeNull()

  p.select({ type: 'face', id: 0 })
  p.closePick()
  expect(p.pick).toBeNull()
  expect(p.selection.ids).toEqual([])

  p.select({ type: 'face', id: 0 })
  p.select(null)
  expect(p.pick).toBeNull()
  p.select({ type: 'face', id: 0 })
  p.step = 1
  expect(p.pick).toBeNull()
  p.step = 2
  p.select({ type: 'face', id: 0 })
  await p.importBytes('new-cube.stl', cube())
  expect(p.pick).toBeNull()
  expect(p.step).toBe(0)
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

it('deletes faces and clears the mesh, the supports, the loads and the selection', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const mesh = p.part!.mesh
  const changed = { ...mesh, positions: mesh.positions.map((value) => value + 1) }
  core.deleteFaces.mockResolvedValueOnce(changed)
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addLoad('pressure', { type: 'face', ids: [1] })
  p.select({ type: 'face', id: 2 })
  expect(p.geometryEdited).toBe(false)

  const request = p.deleteFaces([2, 3])
  expect(p.simplifying).toBe(true)
  await request
  expect(core.deleteFaces).toHaveBeenCalledExactlyOnceWith([2, 3])
  expect(p.part!.mesh).toBe(changed)
  expect(p.supports).toEqual([])
  expect(p.loads).toEqual([])
  expect(p.selection).toEqual({ type: 'face', ids: [] })
  expect(p.pick).toBeNull()
  expect(p.volumeMesh).toBeNull()
  expect(p.geometryEdited).toBe(true)
  expect(p.simplifying).toBe(false)

  core.restoreGeometry.mockResolvedValueOnce(mesh)
  p.addSupport('fixed', { type: 'face', ids: [0] })
  await p.restoreGeometry()
  expect(core.restoreGeometry).toHaveBeenCalledOnce()
  expect(p.part!.mesh).toBe(mesh)
  expect(p.supports).toEqual([])
  expect(p.geometryEdited).toBe(false)
})

it('keeps the geometry, the supports and the loads when a deletion fails', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const mesh = p.part!.mesh
  core.deleteFaces.mockRejectedValueOnce(new Error('The selected faces cannot be deleted'))
  p.addSupport('fixed', { type: 'face', ids: [0] })
  await p.deleteFaces([1])
  expect(p.part!.mesh).toBe(mesh)
  expect(p.supports).toHaveLength(1)
  expect(p.geometryEdited).toBe(false)
  expect(p.simplifyError).toBe(
    'The geometry cannot be changed: The selected faces cannot be deleted.',
  )
})

it('gets the face sizes once per geometry and finds the faces below the slider size', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const diagonal = Math.hypot(...p.part!.size)
  core.faceSizes.mockResolvedValue(new Float64Array([0.5, 0.02, 0.2, 2].map((s) => s * diagonal)))
  p.smallFacesT = 0.5
  await p.setSmallFaces(true)
  expect(p.showSmallFaces).toBe(true)
  expect(p.smallFaces).toEqual([1, 2])
  p.smallFacesT = 0.2
  expect(p.smallFaces).toEqual([1])
  await p.setSmallFaces(false)
  expect(p.showSmallFaces).toBe(false)
  await p.setSmallFaces(true)
  await p.setSmallFaces(true)
  expect(core.faceSizes).toHaveBeenCalledOnce()

  core.deleteFaces.mockResolvedValueOnce({ ...p.part!.mesh })
  await p.deleteFaces(p.smallFaces)
  expect(core.deleteFaces).toHaveBeenCalledExactlyOnceWith([1])
  expect(p.showSmallFaces).toBe(false)
  await p.setSmallFaces(true)
  expect(core.faceSizes).toHaveBeenCalledTimes(2)
})

it('gets the infill edges in part units only in the Material step and below 100 % infill', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.unit = 'cm'
  p.walls = 2
  await nextTick()
  expect(core.infillEdges).not.toHaveBeenCalled()

  const edges = new Float32Array([0, 0, 0, 1, 1, 1])
  core.infillEdges.mockResolvedValue(edges)
  p.step = 1
  await vi.waitFor(() => expect(p.infillEdges).toBe(edges))
  expect(core.infillEdges).toHaveBeenCalledExactlyOnceWith(
    expect.closeTo(0.08),
    expect.closeTo(0.04),
  )
  p.infill = 30
  await nextTick()
  expect(core.infillEdges).toHaveBeenCalledOnce()

  p.infill = 100
  await nextTick()
  expect(p.infillEdges).toHaveLength(0)
  p.infill = 50
  await vi.waitFor(() => expect(p.infillEdges).toBe(edges))
  p.lineWidth = 0.5
  await nextTick()
  expect(core.infillEdges).toHaveBeenLastCalledWith(expect.closeTo(0.1), expect.closeTo(0.05))
  expect(p.infillEdges).toBe(edges)

  p.step = 2
  await nextTick()
  expect(p.infillEdges).toHaveLength(0)
  expect(core.infillEdges).toHaveBeenCalledTimes(3)
})

it('keeps the infill edges of the newest request', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const replies: ((edges: Float32Array) => void)[] = []
  core.infillEdges.mockImplementation(() => new Promise((done) => replies.push(done)))
  p.step = 1
  await nextTick()
  p.walls = 4
  await nextTick()
  expect(replies).toHaveLength(2)

  const newest = new Float32Array(6).fill(2)
  replies[1]!(newest)
  await vi.waitFor(() => expect(p.infillEdges).toBe(newest))
  replies[0]!(new Float32Array(6))
  await new Promise((resolve) => setTimeout(resolve))
  expect(p.infillEdges).toBe(newest)
})

it('stays busy until the newest infill request ends, also on error', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const replies: [(edges: Float32Array) => void, (error: Error) => void][] = []
  core.infillEdges.mockImplementation(() => new Promise((done, fail) => replies.push([done, fail])))
  expect(p.infillBusy).toBe(false)
  p.step = 1
  await nextTick()
  expect(p.infillBusy).toBe(true)
  p.walls = 4
  await nextTick()

  replies[0]![0](new Float32Array(6))
  await new Promise((resolve) => setTimeout(resolve))
  expect(p.infillBusy).toBe(true)
  replies[1]![1](new Error('stopped'))
  await vi.waitFor(() => expect(p.infillBusy).toBe(false))

  p.walls = 5
  await nextTick()
  expect(p.infillBusy).toBe(true)
  p.step = 2
  await nextTick()
  expect(p.infillBusy).toBe(false)
})

it('selects faces in the Part step with the Loads step rule and opens the panel at the last face', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.step = 0
  p.select({ type: 'face', id: 2 }, false, { point: [1, 2, 3], screen: [10, 20] })
  expect(p.selection).toEqual({ type: 'face', ids: [2] })
  expect(p.pick).toMatchObject({ point: [1, 2, 3], screen: [10, 20] })
  p.select({ type: 'face', id: 4 }, true, { point: [4, 5, 6], screen: [30, 40] })
  expect(p.selection).toEqual({ type: 'face', ids: [2, 4] })
  expect(p.pick).toMatchObject({ point: [4, 5, 6], screen: [30, 40] })
  p.select({ type: 'face', id: 5 }, false, { point: [7, 8, 9], screen: [50, 60] })
  expect(p.selection).toEqual({ type: 'face', ids: [5] })
  p.select(null)
  expect(p.selection).toEqual({ type: 'face', ids: [] })
  expect(p.pick).toBeNull()
})

it('resets the study settings to the defaults when a new STL is loaded', async () => {
  const p = useProjectStore()
  const defaults = {
    unit: p.unit,
    filament: p.filament,
    material: { ...p.material },
    infill: p.infill,
    walls: p.walls,
    lineWidth: p.lineWidth,
    followCurvature: p.followCurvature,
    selfWeight: p.selfWeight,
    largeRotation: p.largeRotation,
    largeStrain: p.largeStrain,
    arcLength: p.arcLength,
    plasticity: p.plasticity,
    plasticUnload: p.plasticUnload,
    bucklingEnabled: p.bucklingEnabled,
    scale: p.scale,
    geometryEdited: false,
    smallFacesT: p.smallFacesT,
    showSmallFaces: false,
    rotation: p.rotation,
    printRotation: p.printRotation,
    supports: [],
    loads: [],
    points: [],
    field: p.field,
    step: 0,
  }
  await p.importBytes('cube.stl', cube())
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addLoad('pressure', { type: 'face', ids: [1] })
  p.select({ type: 'vertex', id: 0 })
  Object.assign(p, {
    unit: 'cm',
    filament: 'PETG',
    infill: 40,
    walls: 2,
    lineWidth: 0.6,
    followCurvature: true,
    selfWeight: true,
    largeRotation: true,
    largeStrain: true,
    arcLength: true,
    plasticity: true,
    plasticUnload: false,
    bucklingEnabled: true,
    scale: 1,
    geometryEdited: true,
    smallFacesT: 0.5,
    showSmallFaces: true,
    field: 'displacement',
    step: 2,
  })
  p.editMaterial('E', 1234)
  p.turn(1, -45)
  p.turnPrint(0, 90)
  p.slice.on = true
  await p.importBytes('new-cube.stl', cube())
  expect(p).toMatchObject(defaults)
  expect(p.infill).toBe(20)
  expect(p.selection).toEqual({ type: 'face', ids: [] })
  expect(p.slice.on).toBe(false)
  p.addSupport('fixed', { type: 'face', ids: [0] })
  expect(p.supports[0]!.id).toBe(1)
})

it('uses positive right-handed turns and returns to identity after four quarter turns', () => {
  const p = useProjectStore()
  p.turn(2, 90)
  expect(partToUsage([1, 0, 0], p.rotation)[0]).toBeCloseTo(0)
  expect(partToUsage([1, 0, 0], p.rotation)[1]).toBeCloseTo(1)
  p.turn(2, 90)
  p.turn(2, 90)
  p.turn(2, 90)
  const identity = identityRotation()
  for (let i = 0; i < 9; i++) expect(p.rotation[i]).toBeCloseTo(identity[i]!)
})

it('solves only when the setup is complete and keeps the result when a load changes', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  expect(p.canSolve).toBe(false)
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addLoad('force', { type: 'face', ids: [1] })
  expect(p.canSolve).toBe(true)
  core.meshPart.mockResolvedValue(generatedMesh())
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  expect(p.step).toBe(4)
  expect(p.result?.maxDeformation).toBe(6)
  expect(p.solve.error).toBe('')
  const result = p.result
  p.updateLoad(p.loads[0]!.id, { vector: [0, 0, -2] })
  await nextTick()
  expect(p.result).toBe(result)
})

it('keeps a linear result until a large-rotation solve replaces it', async () => {
  const p = await readyForSolve()
  expect(p.largeRotation).toBe(false)
  core.solvePart.mockResolvedValueOnce(solution())
  await p.runSolve()
  const result = p.result
  expect(p.result).not.toBeNull()

  p.largeRotation = true
  expect(p.result).toBe(result)

  core.solvePart.mockImplementationOnce(async (_input, onProgress) => {
    onProgress?.('Step 2', 0, Number.NaN, 0)
    expect(p.solve.stage).toBe('Step 2')
    onProgress?.('Step 2, contact 1, Newton iteration 3', 12, 0.01, 0.5)
    expect(p.solve.stage).toBe('Step 2, contact 1, Newton iteration 3')
    onProgress?.('Unloading', 7, 0.01, 0.9)
    expect(p.solve.stage).toBe('Unloading iteration 7')
    return { ...solution(), loadFraction: 0.625, maxStrain: 0.04 }
  })
  await p.runSolve()

  expect(core.solvePart).toHaveBeenCalledTimes(2)
  expect(core.solvePart.mock.calls[1]![0].largeRotation).toBe(true)
  expect(p.result).toMatchObject({ loadFraction: 0.625, maxStrain: 0.04 })
})

it.each([
  ['linear', 0.5, 5],
  ['linear', 0.1, 20],
  ['linear', 10, 1],
  ['linear', 0, 1],
  ['largeRotation', 0.5, 5],
  ['plasticity', 0.1, 20],
] as const)(
  'moves the deformation scale after a %s solve with a maximum displacement of %s mm to %s',
  async (mode, maximum, scale) => {
    const p = useProjectStore()
    await p.importBytes('cube.stl', cube())
    p.addSupport('fixed', { type: 'face', ids: [0] })
    p.addLoad('force', { type: 'face', ids: [1] })
    if (mode !== 'linear') await p.setSolveMode(mode, true)
    core.meshPart.mockResolvedValue({
      ...generatedMesh(),
      positions: new Float32Array([0, 0, 0, 30, 0, 0, 0, 40, 0, 0, 0, 0]),
    })
    core.solvePart.mockResolvedValueOnce({
      ...solution(),
      displacement: new Float32Array([0, 0, 0, 0, maximum, 0, 0, 0, 0, 0, 0, 0]),
    })
    p.scale = 9
    await p.runSolve()
    expect(p.scale).toBe(scale)
  },
)

it('uses finite kinematics for large strain without large rotations', async () => {
  const p = await readyForSolve()
  expect(p.largeStrain).toBe(false)
  core.solvePart.mockResolvedValueOnce(solution())

  await p.setSolveMode('largeStrain', true)
  await p.runSolve()

  expect(p.largeRotation).toBe(false)
  expect(core.solvePart.mock.calls[0]![0]).toMatchObject({
    largeRotation: true,
    largeStrain: true,
  })
})

it('follows snap-through with large rotations and sends the option only when it is on', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())

  await p.runSolve()
  expect(core.solvePart.mock.calls[0]![0]).not.toHaveProperty('arcLength')

  await p.setSolveMode('arcLength', true)
  await p.runSolve()

  expect(p.largeRotation).toBe(false)
  expect(core.solvePart.mock.calls[1]![0]).toMatchObject({
    largeRotation: true,
    largeStrain: false,
    arcLength: true,
  })
})

it('sends the plastic unload option only when it is off', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  p.plasticity = true

  await p.runSolve()
  expect(core.solvePart.mock.calls[0]![0]).not.toHaveProperty('plasticUnload')

  p.plasticUnload = false
  await p.runSolve()
  expect(core.solvePart.mock.calls[1]![0]).toMatchObject({ plasticity: true, plasticUnload: false })
})

it('solves independently with plasticity and maps the plastic strain result', async () => {
  const p = await readyForSolve()
  p.updateLoad(p.loads[0]!.id, { kind: 'pressure', value: 3, unit: 'MPa', sense: 'push' })
  const returned = {
    ...solution(),
    plasticStrain: new Float32Array([0, 0.01, 0.02, 0.027]),
    permanentDisplacement: new Float32Array([1, 2, 3, 4, 5, 6]),
    volumePermanentDisplacement: new Float32Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    volumePlasticStrain: new Float32Array([0.027, 0.02, 0.01, 0]),
    maxPlasticStrain: 0.027,
  }
  core.solvePart.mockResolvedValue(returned)

  await p.setSolveMode('plasticity', true)
  await p.runSolve()

  expect(core.solvePart.mock.calls[0]![0]).toMatchObject({
    largeRotation: false,
    largeStrain: false,
    plasticity: true,
  })
  expect(core.solvePart.mock.calls[0]![0].material).toEqual(
    new Float64Array([2900, 0.36, 1240e-12, 45, 20, 1.89, 1.37]),
  )
  expect(core.solvePart.mock.calls[0]![0].loadValues).toEqual(new Float64Array([0, -3, 0, 0]))
  expect(p.largeRotation).toBe(false)
  expect(p.largeStrain).toBe(false)
  expect(p.result).toMatchObject({
    maxPlasticStrain: 0.027,
    volumePlasticStrain: returned.volumePlasticStrain,
  })
  expect(p.result!.fields.displacement).toEqual(returned.displacement)
  expect(p.result!.volumeDisplacement).toEqual(returned.volumeDisplacement)
  expect(p.result!.fields.deformation).toBe(returned.deformation)
  expect(p.result!.fields.stress).toBe(returned.stress)
  expect(p.result!.stressComponents).toBe(returned.stressComponents)
  expect(p.result!.fields.plasticStrain).toBe(returned.plasticStrain)
  expect(p.result!.volumePlasticStrain).toBe(returned.volumePlasticStrain)
  expect(p.result!.fields.permanentDisplacement).toEqual(returned.permanentDisplacement)
  expect(p.result!.volumePermanentDisplacement).toEqual(returned.volumePermanentDisplacement)

  p.field = 'plasticStrain'
  p.plasticity = false
  expect(p.result).not.toBeNull()
  expect(p.field).toBe('plasticStrain')
})

it('solves a layered material by default and the old isotropic input when it is off', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  expect(p.layered).toBe(true)

  await p.runSolve()
  const { layered, ...isotropic } = core.solvePart.mock.calls[0]![0]
  expect(layered).toEqual(new Float64Array([2500, 0.36, 920, ...p.printDirection]))

  p.layered = false
  await p.runSolve()
  expect(core.solvePart.mock.calls[1]![0]).toEqual(isotropic)
})

it('makes the result outdated at a setting change until the value is back or restored', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  const result = p.result
  expect([p.outdated, p.stepState(3), p.stepState(4)]).toEqual([false, 'done', 'done'])

  p.bucklingModes = 5
  expect([p.outdated, p.stepState(3), p.stepState(4)]).toEqual([true, 'outdated', 'outdated'])
  p.bucklingModes = 3
  expect(p.outdated).toBe(false)

  p.meshSize = 2
  p.selfWeight = !p.selfWeight
  expect(p.volumeMesh).toBeNull()
  expect(p.outdated).toBe(true)
  await p.refine()
  expect(core.refinePart).not.toHaveBeenCalled()

  await p.restoreSolved()
  expect(p.meshSize).toBeNull()
  expect(p.outdated).toBe(false)
  expect(p.volumeMesh).toBe(result!.mesh)
  expect(p.result).toBe(result)
})

it('keeps the outdated result and the study after a failed solve, and replaces them after a solve', async () => {
  const p = await startedStudy()
  const result = p.result
  const study = p.study
  p.infill = p.infill === 30 ? 40 : 30
  core.solvePart.mockRejectedValueOnce(new Error('no'))
  await p.runSolve()
  expect([p.result, p.study, p.outdated]).toEqual([result, study, true])

  core.solvePart.mockResolvedValueOnce(solution())
  await p.runSolve()
  expect(p.result).not.toBe(result)
  expect(p.study).toHaveLength(1)
  expect(p.outdated).toBe(false)
})

it('makes the result outdated at an infill change', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  expect(p.outdated).toBe(false)

  p.infill = 30
  expect(p.outdated).toBe(true)
})

it('uses active Custom values in the solve request and self-weight', async () => {
  const p = await readyForSolve()
  p.editMaterial('E', 4000)
  p.editMaterial('nu', 0.3)
  p.editMaterial('density', 2000)
  p.editMaterial('yield', 60)
  p.editMaterial('hardening', 0)
  p.editMaterial('infillExponent', 2)
  p.editMaterial('infillModulusExponent', 1.5)
  p.infill = 100
  p.selfWeight = true
  core.solvePart.mockResolvedValue(solution())

  await p.runSolve()

  expect(core.solvePart.mock.calls[0]![0].material).toEqual(
    new Float64Array([4000, 0.3, 2000e-12, 60, 0, 2, 1.5]),
  )
  expect(p.partWeight).toBeCloseTo(2000 * 8 * 1e-9 * 9.81)
  expect(p.totalLoad[2]).toBeCloseTo(-10 - p.partWeight)
})

it('runs buckling after the static solve when the switch is on', async () => {
  const p = await readyForSolve()
  const checked = { factors: new Float64Array([2]), modes: new Float32Array(9) }
  let staticDone = false
  core.solvePart.mockImplementation(async () => {
    staticDone = true
    return solution()
  })
  core.checkBuckling.mockImplementation(async () => {
    expect(staticDone).toBe(true)
    expect(p.result).not.toBeNull()
    expect(p.step).toBe(3)
    return checked
  })

  await p.setSolveMode('buckling', true)
  p.step = 3
  await p.runSolve()

  expect(core.checkBuckling).toHaveBeenCalledWith(3, expect.any(Function))
  expect(p.bucklingCheck).toMatchObject({ running: false, progress: 1, stage: 'Done' })
  expect(p.buckling).toBe(checked)
  expect(p.step).toBe(4)
})

it('runs the vibration check after buckling with the mode counts of each option', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  const order: string[] = []
  core.checkBuckling.mockImplementation(async (modes) => {
    order.push(`buckling ${modes}`)
    return { factors: new Float64Array([2]), modes: new Float32Array(9) }
  })
  const modal = { frequencies: new Float64Array([120, 300]), modes: new Float32Array(18) }
  core.checkModal.mockImplementation(async (modes, onProgress) => {
    order.push(`modal ${modes}`)
    onProgress?.('Mode 2 of 2', 10, 0.1, 0.4)
    expect(p.modalCheck).toMatchObject({ running: true, progress: 0.4, stage: 'Mode 2 of 2' })
    return modal
  })
  await p.setSolveMode('buckling', true)
  await p.setSolveMode('modal', true)
  p.bucklingModes = 5
  p.modalModes = 2
  await p.runSolve()

  expect(order).toEqual(['buckling 5', 'modal 2'])
  expect(p.modal).toBe(modal)
  expect([p.bucklingMode, p.modalMode]).toEqual([null, 0])
  expect(p.modalCheck).toMatchObject({ running: false, progress: 1, stage: 'Done', error: '' })
})

it('gives the vibration error and stops a running vibration check', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  core.checkModal.mockRejectedValueOnce(new Error('The part can move freely.'))
  await p.checkModal()
  expect(p.modalCheck.error).toBe('The vibration check failed: The part can move freely.')

  let finish!: (value: ModalData) => void
  core.checkModal.mockImplementationOnce(
    () =>
      new Promise<ModalData>((resolve) => {
        finish = resolve
      }),
  )
  const running = p.checkModal()
  await vi.waitFor(() => expect(p.modalCheck.running).toBe(true))
  p.stopModal()
  finish({ frequencies: new Float64Array([1]), modes: new Float32Array(9) })
  await running
  expect(core.cancelBuckling).toHaveBeenCalledTimes(1)
  expect(p.modal).toBeNull()
  expect(p.canCheckBuckling).toBe(false)
})

it('stops the automatic buckling check and keeps the static result', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  let finish!: (value: BucklingData) => void
  core.checkBuckling.mockImplementation(
    () =>
      new Promise<BucklingData>((resolve) => {
        finish = resolve
      }),
  )
  await p.setSolveMode('buckling', true)
  p.step = 3

  const running = p.runSolve()
  await vi.waitFor(() => expect(p.bucklingCheck.running).toBe(true))
  expect(p.step).toBe(3)
  p.stopBuckling()
  finish({ factors: new Float64Array([2]), modes: new Float32Array(9) })
  await running

  expect(core.cancelBuckling).toHaveBeenCalledTimes(1)
  expect(p.bucklingCheck).toMatchObject({ running: false, progress: 0, stage: '', error: '' })
  expect(p.buckling).toBeNull()
  expect(p.result).not.toBeNull()
  expect(p.step).toBe(4)
})

it('checks buckling, gives an earlier buckling failure first and keeps it after a load change', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  const checked = {
    factors: new Float64Array([0.5, 2, 3]),
    modes: new Float32Array(9),
  }
  core.checkBuckling.mockImplementation(async (_modes, onProgress) => {
    onProgress?.('Assembly', 0, Number.NaN, 0)
    expect(p.bucklingCheck).toMatchObject({ running: true, progress: 0, stage: 'Assembly' })
    onProgress?.('Mode 1 of 3', 50, 0.01, 0.5)
    expect(p.bucklingCheck).toMatchObject({ progress: 0.5, stage: 'Mode 1 of 3' })
    onProgress?.('Mode 1 of 3', 60, 0.001, 0.25)
    expect(p.bucklingCheck).toMatchObject({ progress: 0.5, stage: 'Mode 1 of 3' })
    return checked
  })

  await p.checkBuckling()

  expect(core.checkBuckling).toHaveBeenCalledWith(3, expect.any(Function))
  expect(p.buckling).toBe(checked)
  expect(p.bucklingMode).toBe(0)
  expect(p.bucklingCheck).toMatchObject({ running: false, progress: 1, stage: 'Done', error: '' })
  expect(p.result!.minSafetyFactor).toBeGreaterThan(0.5)
  expect(p.failureText).toBe('. At 0.5× the load, the part buckles first.')

  p.bucklingMode = 2
  const result = p.result
  p.updateLoad(p.loads[0]!.id, { vector: [0, 0, -2] })
  await nextTick()
  expect(p.result).toBe(result)
  expect(p.buckling).toBe(checked)
  expect(p.bucklingMode).toBe(2)
})

it('selects a valid buckling mode and clears it when no mode field is available', () => {
  const p = useProjectStore()
  expect(p.bucklingMode).toBeNull()

  p.buckling = {
    factors: new Float64Array([Number.NaN, -1, 0, 4]),
    modes: new Float32Array(12),
  }
  expect(p.bucklingMode).toBe(3)

  p.buckling = {
    factors: new Float64Array([Number.POSITIVE_INFINITY, 0]),
    modes: new Float32Array(6),
  }
  expect(p.bucklingMode).toBeNull()
})

it('disables buckling after standalone mesh regeneration and keeps the old result', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  const oldResult = p.result
  expect(p.canCheckBuckling).toBe(true)

  core.meshPart.mockResolvedValueOnce({ ...generatedMesh(), nodeCount: 8 })
  await p.generateMesh()

  expect(p.result).toBe(oldResult)
  expect(p.canCheckBuckling).toBe(false)
  await p.checkBuckling()
  expect(core.checkBuckling).not.toHaveBeenCalled()
})

it('cancels a buckling check and ignores a late result from the cancelled request', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  expect(p.canCheckBuckling).toBe(true)
  let finish!: (value: BucklingData) => void
  core.checkBuckling
    .mockImplementationOnce(
      () =>
        new Promise<BucklingData>((resolve) => {
          finish = resolve
        }),
    )
    .mockResolvedValueOnce({ factors: new Float64Array([2]), modes: new Float32Array([4]) })

  const cancelled = p.checkBuckling()
  await vi.waitFor(() => expect(core.checkBuckling).toHaveBeenCalledTimes(1))
  p.stopBuckling()
  expect(core.cancelBuckling).toHaveBeenCalledTimes(1)
  expect(p.bucklingCheck).toMatchObject({ running: false, progress: 0, stage: '', error: '' })
  expect(p.result).not.toBeNull()
  expect(p.canCheckBuckling).toBe(false)

  await p.checkBuckling()
  expect(core.checkBuckling).toHaveBeenCalledTimes(1)
  expect(p.buckling).toBeNull()

  await p.runSolve()
  expect(p.canCheckBuckling).toBe(true)
  await p.checkBuckling()
  expect(core.checkBuckling).toHaveBeenCalledTimes(2)
  const current = p.buckling
  finish({ factors: new Float64Array([0.5]), modes: new Float32Array([1]) })
  await cancelled
  expect(p.buckling).toBe(current)
  expect(p.buckling?.factors[0]).toBe(2)
  expect(p.bucklingCheck.error).toBe('')
})

it('builds the flat solve request and converts the solution to file units', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.unit = 'cm'
  p.filament = 'PETG'
  p.infill = 35
  p.walls = 4
  p.lineWidth = 0.5
  p.turn(1, 90)
  p.selfWeight = true
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addSupport('fixed', { type: 'edge', ids: [2] })
  p.addSupport('fixed', { type: 'vertex', ids: [3] })
  p.addSupport('rests', { type: 'face', ids: [4, 2] })
  p.addSupport('lift', { type: 'face', ids: [5, 3] })
  p.addLoad('force', { type: 'face', ids: [1] })
  p.updateLoad(p.loads[0]!.id, { unit: 'kg', vector: [0, 0, -2] })
  p.addLoad('force', { type: 'edge', ids: [6] })
  p.updateLoad(p.loads[1]!.id, { vector: [0, 0, -10], radius: 0.25 })
  p.addLoad('force', { type: 'vertex', ids: [7] })
  p.updateLoad(p.loads[2]!.id, { vector: [1, 2, 3], radius: 0.5 })
  p.addLoad('pressure', { type: 'face', ids: [2, 3] })
  core.meshPart.mockImplementation(async (onProgress) => {
    onProgress?.('Quality', 1)
    expect(p.meshProgress).toBe(0.75)
    expect(p.solve).toMatchObject({ progress: 0, stage: 'Generate mesh' })
    return generatedMesh()
  })
  const returned = {
    ...solution(),
    permanentDisplacement: new Float32Array([10, 20, 30, 40, 50, 60]),
  }
  core.solvePart.mockImplementation(async (_input, onProgress) => {
    expect(p.solve).toMatchObject({ progress: 0, stage: 'Solve' })
    onProgress?.('Solve', 0, 10, 0)
    expect(p.solve.progress).toBe(0)
    onProgress?.('Solve', 50, 0.01, 0.5)
    expect(p.solve.stage).toBe('Solve iteration 50')
    expect(p.solve.progress).toBe(0.5)
    onProgress?.('Contact 2', 0, Number.NaN, 0.5)
    expect(p.solve.stage).toBe('Contact 2')
    onProgress?.('Solve', 100, 0, 1)
    expect(p.solve.progress).toBe(1)
    return returned
  })

  await p.runSolve()

  expect(core.meshPart).toHaveBeenCalledTimes(1)
  const input = core.solvePart.mock.calls[0]![0]
  expect(input.scale).toBe(10)
  expect(input.wallThickness).toBe(2)
  expect(input.infill).toBe(0.35)
  expect(p).not.toHaveProperty('pattern')
  expect(p.summaries[1]).toBe('PETG, 35 %, 2 mm walls')
  expect(input.material).toEqual(new Float64Array([1600, 0.38, 1270e-12, 35, 20, 1.89, 1.37]))
  for (const [axis, value] of [9810, 0, 0].entries()) expect(input.gravity[axis]).toBeCloseTo(value)
  expect(input.fixedFaces).toEqual(new Uint32Array([0]))
  expect(input.fixedEdges).toEqual(new Uint32Array([2]))
  expect(input.fixedVertices).toEqual(new Uint32Array([3]))
  expect(input.restsOnFaces).toEqual(new Uint32Array([4, 2]))
  expect(input.liftFaces).toEqual(new Uint32Array([5, 3]))
  expect(input.loadIds).toEqual(new Uint32Array([1, 6, 7, 2, 3]))
  expect(input.loadOffsets).toEqual(new Uint32Array([0, 1, 2, 3]))
  const expectedLoads = [1, 19.62, 0, 0, 2, 10, 0, 0, 2.5, 3, -3, 2, 1, 5, 0, -0.1, 0, 0]
  for (const [index, value] of expectedLoads.entries())
    expect(input.loadValues[index]).toBeCloseTo(value)
  expect(p.field).toBe('stress')
  expect(p.step).toBe(4)
  expect(p.solve).toMatchObject({ running: false, progress: 1, stage: 'Done', error: '' })
  expect(isReactive(p.result)).toBe(false)
  expect(p.result).toMatchObject({
    maxDeformation: 6,
    maxDeformationAt: [3, 4, 5],
    maxVonMises: 4,
    maxVonMisesAt: [6, 7, 8],
    openFaces: new Uint32Array([4]),
  })
  expect(p.result!.fields.displacement).toEqual(
    new Float32Array([3, 0, -2, 6, 0, 0, 0, 0, 0, 0, 0, 0]),
  )
  expect(p.result!.volumeDisplacement).toEqual(
    new Float32Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
  )
  expect(p.result!.fields.deformation).toBe(returned.deformation)
  expect(p.result!.fields.stress).toBe(returned.stress)
  expect(p.result!.fields.permanentDisplacement).toEqual(new Float32Array([1, 2, 3, 4, 5, 6]))
  expect(p.summaries[4]).toBe('6 mm max deformation, 4 MPa max stress')
})

it('sends picked surface points as point loads and fixed points', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const base = p.part!.mesh.vertexPositions.length / 3
  p.addPoint([1, 2, 3])
  expect(p.selection).toEqual({ type: 'vertex', ids: [base] })
  p.addPoint([4, 5, 6])
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addSupport('fixed', { type: 'vertex', ids: [0, base] })
  p.addLoad('force', { type: 'vertex', ids: [base + 1, 0] })
  p.updateLoad(p.loads[0]!.id, { vector: [0, 0, -10], radius: 0.5 })
  core.meshPart.mockResolvedValue(generatedMesh())
  core.solvePart.mockResolvedValue(solution())

  await p.runSolve()

  const input = core.solvePart.mock.calls[0]![0]
  expect(input.fixedVertices).toEqual(new Uint32Array([0]))
  expect(input.fixedPoints).toEqual(new Float64Array([1, 2, 3]))
  expect(input.loadIds).toEqual(new Uint32Array([0]))
  expect(input.loadOffsets).toEqual(new Uint32Array([0, 1]))
  const expected = [3, 0, 0, -5, 0.5, 4, 0, 0, -5, 0.5, 4, 5, 6]
  expect(input.loadValues).toHaveLength(expected.length)
  for (const [index, value] of expected.entries())
    expect(input.loadValues[index]).toBeCloseTo(value)
})

it('sends support radii and resting and lifting points with the surface normal', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  p.unit = 'cm'
  const base = p.part!.mesh.vertexPositions.length / 3
  p.addPoint([0.5, 0.1, -1])
  p.addPoint([1, 0.2, 0.3])
  p.addSupport('fixed', { type: 'edge', ids: [0, 1] })
  p.addSupport('fixed', { type: 'vertex', ids: [base, 0] })
  p.addSupport('rests', { type: 'vertex', ids: [base] })
  p.addSupport('lift', { type: 'vertex', ids: [base + 1] })
  p.updateSupport(p.supports[0]!.id, { radius: 0.5 })
  p.updateSupport(p.supports[2]!.id, { radius: 0.25 })
  p.addLoad('force', { type: 'face', ids: [1] })
  core.meshPart.mockResolvedValue(generatedMesh())
  core.solvePart.mockResolvedValue(solution())

  await p.runSolve()

  const input = core.solvePart.mock.calls[0]![0]
  const fallback = p.supports[1]!.radius! * 10
  expect(fallback).toBeGreaterThan(0)
  expect(p.supports[3]!.radius).toBe(p.supports[1]!.radius)
  expect(Array.from(input.fixedRadii!)).toEqual([5, 5, fallback, fallback])
  for (const [actual, expected] of [
    [input.restPoints!, [5, 1, -10, 0, 0, -1, 2.5]],
    [input.liftPoints!, [10, 2, 3, 1, 0, 0, fallback]],
  ] as const) {
    expect(actual).toHaveLength(expected.length)
    for (const [index, value] of expected.entries()) expect(actual[index]).toBeCloseTo(value)
  }
})

it('orients support glyphs on a picked point with the surface normal there', () => {
  const mesh: PartMesh = {
    positions: new Float32Array([0, 0, 0, 0, 1, 0, 0, 0, 1, 5, 5, 0, 6, 5, 0, 5, 6, 0]),
    normals: new Float32Array([1, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 1]),
    indices: Uint32Array.from({ length: 6 }, (_, i) => i),
    faceIds: new Uint32Array(),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array([0, 1]),
    vertexPositions: new Float32Array([0, 0.25, 0.25]),
    faceCount: 2,
    edgeCount: 0,
  }
  const support: Support = { id: 1, kind: 'fixed', target: { type: 'vertex', ids: [0] } }
  const glyphs = supportGlyphs([support], mesh, 10)

  expect(Array.from(glyphs.slice(0, 3))).toEqual([0, 0.25, 0.25])
  expect(glyphs[3]).toBeCloseTo(0.64)
  expect(glyphs[4]).toBeCloseTo(0.25 - 0.32)
  expect(glyphs[5]).toBeCloseTo(0.25)
})

it('selects a picked point and removes points that are not selected or used', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const base = p.part!.mesh.vertexPositions.length / 3
  p.addPoint([1, 2, 3])
  expect(p.selection).toEqual({ type: 'vertex', ids: [base] })

  p.select(null)
  await nextTick()
  expect(p.points).toEqual([])

  p.addPoint([1, 2, 3])
  p.addPoint([4, 5, 6])
  p.addPoint([7, 8, 9])
  p.addSupport('fixed', { type: 'vertex', ids: [base + 2] })
  p.addLoad('force', { type: 'vertex', ids: [base + 1, 0] })
  await nextTick()
  expect(p.points).toEqual([4, 5, 6, 7, 8, 9])
  expect(p.supports[0]!.target.ids).toEqual([base + 1])
  expect(p.loads[0]!.target.ids).toEqual([base, 0])

  p.removeLoad(p.loads[0]!.id)
  await nextTick()
  expect(p.points).toEqual([7, 8, 9])
  expect(p.supports[0]!.target.ids).toEqual([base])

  p.addPoint([1, 1, 1])
  p.updateSupport(p.supports[0]!.id, { target: { type: 'vertex', ids: [base + 1] } })
  await nextTick()
  expect(p.points).toEqual([1, 1, 1])
  expect(p.selection).toEqual({ type: 'vertex', ids: [base] })
  expect(p.supports[0]!.target.ids).toEqual([base])

  p.select(null)
  p.removeSupport(p.supports[0]!.id)
  await nextTick()
  expect(p.points).toEqual([])
})

it('keeps mesh warnings non-blocking through a solve', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())

  await p.runSolve()

  expect(p.result?.warnings).toEqual(solution().warnings)
  expect(p.solve.error).toBe('')
  expect(p.step).toBe(4)
})

it('keeps solve progress at its maximum and resets it for each run', async () => {
  const p = await readyForSolve()
  core.solvePart.mockImplementation(async (_input, onProgress) => {
    expect(p.solve.progress).toBe(0)
    onProgress?.('Solve', 10, 0.1, 0.25)
    expect(p.solve.progress).toBe(0.25)
    onProgress?.('Solve', 20, 0.01, 0.75)
    expect(p.solve.progress).toBe(0.75)
    onProgress?.('Solve', 30, 0.001, 0.5)
    expect(p.solve.progress).toBe(0.75)
    onProgress?.('Solve', 40, 0.0001, 0.9)
    expect(p.solve.progress).toBe(0.9)
    return solution()
  })

  await p.runSolve()
  expect(p.solve.progress).toBe(1)
  await p.runSolve()
  expect(p.solve.progress).toBe(1)
})

it('computes layer and material failure from axial tension', () => {
  const stress: Parameters<typeof updateSafety>[0] = {
    mesh: generatedMesh(),
    stressComponents: new Float32Array([0, 0, 40, 0, 0, 0]),
    nodeRegions: new Uint8Array([0]),
    nodePositions: new Float32Array([1, 2, 3]),
    volumeDisplacement: new Float32Array(),
    surfaceNodes: new Uint32Array([0]),
    maxDeformation: 0,
    maxDeformationAt: [0, 0, 0],
    maxDeformationNode: 0,
    maxVonMises: 40,
    maxVonMisesAt: [0, 0, 0],
    loadFraction: 1,
    maxStrain: 0,
    warnings: [],
    maxPlasticStrain: 0,
    openFaces: new Uint32Array(),
    fields: {
      displacement: new Float32Array(),
      deformation: new Float32Array(),
      stress: new Float32Array(),
    },
  }

  const along = updateSafety(stress, [0, 0, 1], 50, 20, 12.8)
  expect(along.fi[0]).toBeCloseTo(2)
  expect(along.fields.safetyFactor[0]).toBeCloseTo(2)
  expect(along.fi[along.minSafetyFactorNode]).toBeCloseTo(1 / along.minSafetyFactor)
  expect(along.cause[0]).toBe(1)
  expect(along.minSafetyFactor).toBeCloseTo(0.5)
  expect(along.weakestCause).toBe('layers')

  const across = updateSafety(stress, [1, 0, 0], 50, 20, 12.8)
  expect(across.fi[0]).toBeCloseTo(0.8)
  expect(across.cause[0]).toBe(0)
  expect(across.minSafetyFactor).toBeCloseTo(1.25)
  expect(across.weakestCause).toBe('material')

  const layerFailure = (components: number[]) =>
    updateSafety(
      { ...stress, stressComponents: new Float32Array(components) },
      [0, 0, 1],
      1000,
      20,
      12.8,
    )
  const pureShear = layerFailure([0, 0, 0, 0, 10, 0])
  expect(pureShear.fi[0]).toBeCloseTo(10 / (0.64 * 20))
  expect(pureShear.cause[0]).toBe(1)

  const combined = layerFailure([0, 0, 20 / Math.sqrt(2), 0, (0.64 * 20) / Math.sqrt(2), 0])
  expect(combined.fi[0]).toBeCloseTo(1)
  expect(combined.cause[0]).toBe(1)

  const compression = layerFailure([0, 0, -20, 0, 10, 0])
  expect(compression.fi[0]).toBeCloseTo(10 / (0.64 * 20))
  expect(compression.cause[0]).toBe(1)

  const coreStrength = Math.min(1, 1.32 * 0.2 ** 1.89)
  const skin = updateSafety(
    { ...stress, nodeRegions: new Uint8Array([0]) },
    [0, 0, 1],
    50,
    20,
    12.8,
    0.2,
  )
  expect(skin.fi[0]).toBeCloseTo(2)
  expect(skin.weakestCause).toBe('layers')

  const wallWithInfill = updateSafety(
    {
      ...stress,
      coreStressComponents: new Float32Array([0, 0, 4, 0, 0, 0]),
      nodeRegions: new Uint8Array([0]),
    },
    [0, 0, 1],
    50,
    20,
    12.8,
    0.2,
  )
  expect(wallWithInfill.fi[0]).toBeCloseTo(0.2 / coreStrength)
  expect(wallWithInfill.weakestCause).toBe('infill')
  expect(wallWithInfill.fields.stressUsage?.[0]).toBeCloseTo(0.8)

  const infillNode = updateSafety(
    { ...stress, coreStressComponents: stress.stressComponents, nodeRegions: new Uint8Array([1]) },
    [0, 0, 1],
    50,
    20,
    12.8,
    0.2,
  )
  expect(infillNode.fi[0]).toBeCloseTo(2 / coreStrength)
  expect(infillNode.cause[0]).toBe(2)
  expect(infillNode.weakestCause).toBe('infill')
  expect(infillNode.fields.stressUsage?.[0]).toBeCloseTo(0.8 / coreStrength)
})

const failure = (components: number[], extra: Partial<Parameters<typeof updateSafety>[0]> = {}) =>
  updateSafety(
    {
      mesh: generatedMesh(),
      stressComponents: new Float32Array(components),
      nodeRegions: new Uint8Array([2]),
      nodePositions: new Float32Array(3),
      volumeDisplacement: new Float32Array(),
      surfaceNodes: new Uint32Array([0]),
      maxDeformation: 0,
      maxDeformationAt: [0, 0, 0],
      maxDeformationNode: 0,
      maxVonMises: 0,
      maxVonMisesAt: [0, 0, 0],
      loadFraction: 1,
      maxStrain: 0,
      warnings: [],
      maxPlasticStrain: 0,
      openFaces: new Uint32Array(),
      fields: {
        displacement: new Float32Array(),
        deformation: new Float32Array(),
        stress: new Float32Array(),
      },
      ...extra,
    },
    [0, 0, 1],
    50,
    20,
    8,
    extra.coreStressComponents ? 0.2 : 1,
  )
const causeOf = (result: ReturnType<typeof failure>) => [result.weakestCause, result.detail[0]]

it('uses shearZ in the layer rule and gives each cause its detail', () => {
  expect(failure([0, 0, 0, 0, 10, 0]).fi[0]).toBeCloseTo(10 / 8)
  expect(causeOf(failure([0, 0, 0, 0, 10, 0]))).toEqual(['layers', 1])
  expect(causeOf(failure([0, 0, 30, 0, 0, 0]))).toEqual(['layers', 0])
  expect(causeOf(failure([0, 0, 20, 0, 4, 0]))).toEqual(['layers', 0])
  expect(causeOf(failure([0, 0, 10, 0, 6, 0]))).toEqual(['layers', 1])
  expect(causeOf(failure([60, 0, 0, 0, 0, 0]))).toEqual(['material', 0])
  expect(causeOf(failure([-60, 0, 0, 0, 0, 0]))).toEqual(['material', 1])
  expect(causeOf(failure([0, 0, 0, 0, 0, 40]))).toEqual(['material', 2])
  expect(causeOf(failure([60, -20, 0, 0, 0, 0]))).toEqual(['material', 0])

  const infill = { coreStressComponents: new Float32Array([0, 0, 4, 0, 0, 0]) }
  const wall = failure([0, 0, 0, 0, 0, 0], { ...infill, nodeRegions: new Uint8Array([0]) })
  expect(causeOf(wall)).toEqual(['infill', 1])
  const coreNode = failure([0, 0, 4, 0, 0, 0], { ...infill, nodeRegions: new Uint8Array([1]) })
  expect(causeOf(coreNode)).toEqual(['infill', 0])
  expect(coreNode.fi[0]).toBeCloseTo(4 / (20 * Math.min(1, 1.32 * 0.2 ** 1.89)))
})

it('takes shearZ of the preset, else 0.64 strengthZ, for a study file without shearZ', () => {
  const values = {
    ...FILAMENTS[2]!,
    infillExponent: 1.89,
    infillModulusExponent: 1.37,
    shearZ: undefined,
    strengthZ: 30,
  }
  expect(storedMaterial('ABS', values).shearZ).toBe(18)
  expect(storedMaterial('Custom', values).shearZ).toBeCloseTo(0.64 * 30)
  expect(storedMaterial('Custom', { ...values, shearZ: 7 }).shearZ).toBe(7)
})

it('finds separate weak points sorted by failure index', () => {
  const positions = [0, 0, 0, 1, 0, 0, 5, 0, 0, 10, 0, 0, 5.5, 0, 0]
  const result = {
    nodePositions: new Float32Array(positions),
    fi: new Float32Array([0.5, 0.9, 0.4, 0.7, 2]),
    cause: new Uint8Array([0, 1, 0, 2, 1]),
    detail: new Uint8Array([0, 1, 2, 1, 0]),
  } as Result
  const points = findWeakPoints(result, 5, 2)
  expect(points.map((point) => point.node)).toEqual([4, 1, 3])
  expect(points.map((point) => point.safetyFactor)).toEqual([
    0.5,
    1 / Math.fround(0.9),
    1 / Math.fround(0.7),
  ])
  expect(points.map((point) => point.text)).toEqual([
    'layers pull apart',
    'layers shear apart',
    'infill fails at the walls',
  ])
  expect(points[0]!.at).toEqual([5.5, 0, 0])
  expect(findWeakPoints(result, 0, 2)).toEqual([])
  expect(findWeakPoints(result, 1, 2).map((point) => point.node)).toEqual([4])
})

it('shows the current weak point first and updates the points without a solve', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue({
    ...solution(),
    stressComponents: new Float32Array([
      0,
      0,
      0,
      0,
      40,
      0,
      0,
      0,
      20,
      0,
      0,
      0,
      ...new Float32Array(12),
    ]),
  })
  await p.runSolve()
  expect(p.weakPoints).toHaveLength(1)
  expect(p.weakPoints[0]!.node).toBe(p.result!.minSafetyFactorNode)
  expect(p.weakPoints[0]!.safetyFactor).toBeCloseTo(p.result!.minSafetyFactor)
  expect(p.failureText).toContain('the layers shear apart')

  p.weakPointCount = 0
  expect(p.weakPoints).toEqual([])
  p.weakPointCount = 1
  p.shearZ = 1000
  expect(p.weakPoints[0]!.text).toBe('layers shear apart')
  expect(p.outdated).toBe(true)
  expect(core.solvePart).toHaveBeenCalledTimes(1)
})

it('uses the tet deformation gradient for infill failure at a wall', () => {
  const components = new Float32Array([0, 0, 40, 0, 0, 0])
  const stress: Parameters<typeof updateSafety>[0] = {
    mesh: generatedMesh(),
    stressComponents: components,
    coreStressComponents: components,
    nodeRegions: new Uint8Array([0]),
    nodePositions: new Float32Array([1, 2, 3]),
    volumeDisplacement: new Float32Array(),
    surfaceNodes: new Uint32Array([0]),
    maxDeformation: 0,
    maxDeformationAt: [0, 0, 0],
    maxDeformationNode: 0,
    maxVonMises: 40,
    maxVonMisesAt: [0, 0, 0],
    loadFraction: 1,
    maxStrain: 0,
    warnings: [],
    maxPlasticStrain: 0,
    openFaces: new Uint32Array(),
    deformationGradients: new Float32Array([0, 0, 1, 0, 1, 0, -1, 0, 0]),
    coreDeformationGradients: new Float32Array([1, 0, 0, 0, 1, 0, 0, 0, 1]),
    fields: {
      displacement: new Float32Array(),
      deformation: new Float32Array(),
      stress: new Float32Array(),
    },
  }
  const coreStrength = Math.min(1, 1.32 * 0.2 ** 1.89)
  const result = updateSafety(stress, [0, 0, 1], 50, 20, 12.8, 0.2)
  expect(result.fi[0]).toBeCloseTo(2 / coreStrength)
  expect(result.cause[0]).toBe(2)
})

it.each([
  [0.5, 'Will break'],
  [1.5, 'Near the limit'],
  [3, 'Strong enough'],
])('reports the verdict for safety factor %s', (sf, text) => {
  expect(safetyVerdict(sf)).toBe(text)
})

it('keeps the solved safety after a direction change', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue({
    ...solution(),
    stressComponents: new Float32Array([0, 0, 40, 0, 0, 0, ...new Float32Array(18)]),
  })
  await p.runSolve()
  const previous = p.result
  const components = p.result!.stressComponents
  const previousField = p.result!.fields.safetyFactor

  expect(previousField[0]).toBeCloseTo(40 / 26)
  p.turnPrint(1, 90)

  expect(p.result).toBe(previous)
  expect(p.result!.stressComponents).toBe(components)
  expect(p.outdated).toBe(true)
  await p.restoreSolved()
  expect(p.outdated).toBe(false)
})

it('keeps results and solve input when the print pose spins on the plate', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  const input = core.solvePart.mock.calls[0]![0]
  const direction = [...p.printDirection]
  const study = p.study

  p.turnPrint(2, 90)
  expect(p.printDirection).toEqual(direction)
  expect(p.result).not.toBeNull()
  expect(p.study).toBe(study)

  p.setPrintFace(0)
  expect(p.result).not.toBeNull()
  await p.runSolve()
  expect(core.solvePart.mock.calls[1]![0]).toEqual(input)
})

it.each([
  ['E', 4000],
  ['nu', 0.3],
  ['density', 2000],
  ['yield', 60],
  ['hardening', 0],
] as const)('keeps results without asking after a %s edit', async (key, value) => {
  const p = await startedStudy()
  const result = p.result
  const study = p.study
  p.buckling = { factors: new Float64Array([2]), modes: new Float32Array(9) }
  const buckling = p.buckling
  const mesh = p.volumeMesh
  core.askConfirm.mockClear()

  p.editMaterial(key, value)

  expect(p.material[key]).toBe(value)
  expect(p.result).toBe(result)
  expect(p.study).toBe(study)
  expect(p.buckling).toBe(buckling)
  expect(p.volumeMesh).toBe(mesh)
  expect(core.askConfirm).not.toHaveBeenCalled()
})

it('keeps the solved safety factor field after a strength change', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue({
    ...solution(),
    stressComponents: new Float32Array([0, 0, 0, 0, 40, 0, ...new Float32Array(18)]),
  })
  await p.runSolve()
  const previous = p.result
  const previousField = p.result!.fields.safetyFactor

  p.shearZ = 20

  expect(p.result).toBe(previous)
  expect(p.result!.fields.safetyFactor).toBe(previousField)
  expect(p.outdated).toBe(true)
})

it('cancels a solve and ignores a late result from the cancelled request', async () => {
  const p = await readyForSolve()
  let finish!: (value: SolutionData) => void
  core.solvePart
    .mockImplementationOnce(
      () =>
        new Promise<SolutionData>((resolve) => {
          finish = resolve
        }),
    )
    .mockResolvedValueOnce(solution())
  const cancelled = p.runSolve()
  await vi.waitFor(() => expect(core.solvePart).toHaveBeenCalledTimes(1))
  p.stopSolve()
  expect(core.cancelSolve).toHaveBeenCalledTimes(1)
  expect(p.solve).toMatchObject({ running: false, progress: 0, stage: '', error: '' })

  await p.runSolve()
  const current = p.result
  expect(current?.maxDeformation).toBe(6)
  finish({ ...solution(), maxDeformation: 100 })
  await cancelled
  expect(p.result).toBe(current)
  expect(p.solve.error).toBe('')
})

function stoppedMesh() {
  return new Promise<GeneratedMesh>((_, reject) => {
    core.cancelSolve.mockImplementationOnce(() => {
      const error = new Error('The operation was cancelled.')
      error.name = 'AbortError'
      reject(error)
    })
  })
}

it('stops a mesh, puts the old mesh back and meshes again', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValueOnce(solution())
  await p.runSolve()
  const oldMesh = p.volumeMesh
  const oldResult = p.result
  core.meshPart.mockImplementationOnce(stoppedMesh)

  const request = p.generateMesh()
  expect(p.volumeMesh).toBeNull()
  p.stopSolve()
  await request
  expect(core.cancelSolve).toHaveBeenCalledOnce()
  expect([p.meshing, p.meshError, p.solve.error]).toEqual([false, '', ''])
  expect(p.volumeMesh).toBe(oldMesh)
  expect(p.result).toBe(oldResult)

  const newMesh = { ...generatedMesh(), nodeCount: 8 }
  core.meshPart.mockResolvedValueOnce(newMesh)
  await p.generateMesh()
  expect(p.volumeMesh).toBe(newMesh)
})

it('stops the first mesh and keeps no mesh', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  core.meshPart.mockImplementationOnce(stoppedMesh)

  const request = p.generateMesh()
  p.stopSolve()
  await request
  expect([p.meshing, p.meshError, p.volumeMesh]).toEqual([false, '', null])
})

it('stops a refinement mesh, keeps the old mesh and result, and refines again', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  const oldMesh = p.volumeMesh
  const oldResult = p.result
  core.refinePart.mockImplementationOnce(stoppedMesh)

  const request = p.refine()
  expect(p.solve).toMatchObject({ running: true, stage: 'Generate mesh' })
  p.stopSolve()
  await request
  expect([p.meshing, p.solve.running, p.outdated, p.meshError]).toEqual([false, false, false, ''])
  expect(p.volumeMesh).toBe(oldMesh)
  expect(p.result).toBe(oldResult)

  const refinedMesh = { ...generatedMesh(), nodeCount: 8 }
  core.refinePart.mockResolvedValueOnce(refinedMesh)
  await p.refine()
  expect(p.result?.mesh).toBe(refinedMesh)
  expect(p.refinedFrom).toBe(4)
})

it('reports solve errors and clears the busy state', async () => {
  const p = await readyForSolve()
  core.solvePart.mockRejectedValue(new Error('PCG did not converge'))
  await p.runSolve()
  expect(p.solve.running).toBe(false)
  expect(p.solve.error).toContain('PCG did not converge')
  expect(p.result).toBeNull()
  expect(p.step).not.toBe(4)
})

it('refines with the same setup and keeps the old result until the new solve succeeds', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValueOnce(solution())
  await p.runSolve()
  const supports = p.supports
  const loads = p.loads
  const oldResult = p.result
  const oldMesh = p.volumeMesh
  p.buckling = { factors: new Float64Array([2]), modes: new Float32Array([1, 2, 3]) }
  const buckling = p.buckling
  expect(oldResult?.mesh).toBe(oldMesh)
  const refinedMesh = { ...generatedMesh(), nodeCount: 8 }
  let finishRefine!: (mesh: GeneratedMesh) => void
  core.refinePart.mockImplementation(
    () =>
      new Promise<GeneratedMesh>((resolve) => {
        finishRefine = resolve
      }),
  )
  let finishSolve!: (value: SolutionData) => void
  core.solvePart.mockImplementationOnce(
    () =>
      new Promise<SolutionData>((resolve) => {
        finishSolve = resolve
      }),
  )

  const request = p.refine()
  expect(p.step).toBe(3)
  expect(p.buckling).toBe(buckling)
  expect(p.bucklingMode).toBe(0)
  expect(p.outdated).toBe(true)
  expect(p.result).toBe(oldResult)
  expect(p.volumeMesh).toBe(oldMesh)
  expect(p.summaries[4]).toBe('Outdated')
  expect(p.supports).toBe(supports)
  expect(p.loads).toBe(loads)

  finishRefine(refinedMesh)
  await vi.waitFor(() => expect(core.solvePart).toHaveBeenCalledTimes(2))
  expect(p.outdated).toBe(true)
  expect(p.result).toBe(oldResult)
  expect(p.result?.mesh).toBe(oldMesh)
  expect(p.volumeMesh).toBe(refinedMesh)
  finishSolve({ ...solution(), maxDeformation: 8 })
  await request

  expect(p.result?.maxDeformation).toBe(8)
  expect(p.result?.mesh).toBe(refinedMesh)
  expect(p.volumeMesh).toBe(refinedMesh)
  expect(p.outdated).toBe(false)
  expect(p.buckling).toBeNull()
  expect(p.bucklingMode).toBeNull()
  expect(p.refinedFrom).toBe(4)
  expect(p.step).toBe(4)
  expect(p.study).toHaveLength(2)
  expect(p.study.every((entry) => !('buckling' in entry))).toBe(true)
  expect(p.supports).toBe(supports)
  expect(p.loads).toBe(loads)
})

it('keeps the old result and clears outdated after refinement failures', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValueOnce(solution())
  await p.runSolve()
  const oldResult = p.result
  const oldMesh = p.volumeMesh
  core.refinePart.mockRejectedValueOnce(new Error('The size field failed'))

  await p.refine()
  expect(p.result).toBe(oldResult)
  expect(p.volumeMesh).toBe(oldMesh)
  expect(p.outdated).toBe(false)
  expect(p.meshError).toContain('The size field failed')
  expect(p.step).toBe(3)

  core.refinePart.mockResolvedValueOnce({ ...generatedMesh(), nodeCount: 8 })
  core.solvePart.mockRejectedValueOnce(new Error('PCG did not converge'))
  await p.refine()
  expect(p.result).toBe(oldResult)
  expect(p.volumeMesh).toBe(oldMesh)
  expect(p.outdated).toBe(false)
  expect(p.solve.error).toContain('PCG did not converge')
  expect(p.step).toBe(3)
})

it('records initial and refined results and detects a moved weak point', async () => {
  const p = await startedStudy()
  expect(p.studyStarted).toBe(true)
  expect(p.study.map((entry) => entry.elements)).toEqual([1, 5])
  expect(p.study.map((entry) => entry.nodes)).toEqual([4, 8])
  expect(p.study[0]).toMatchObject({
    stress: p.result!.minSafetyStress,
    at: [0, 0, 0],
    moved: false,
  })
  expect(p.study[0]!.safetyFactor).toBeCloseTo(45 / (40 * Math.sqrt(3)))
  expect(p.study[1]).toMatchObject({ at: [2, 0, 0], moved: true })

  core.refinePart.mockResolvedValueOnce({ ...generatedMesh(), nodeCount: 16, tetCount: 4 })
  await p.refine()
  expect(p.study).toHaveLength(3)
  expect(p.study.map((entry) => entry.elements)).toEqual([1, 5, 4])
  expect(p.study[2]).toMatchObject({
    stress: p.result!.minSafetyStress,
    moved: true,
  })
})

it('does not add a stopped refinement to the study', async () => {
  const p = await startedStudy()
  const entries = p.study.map((entry) => ({ ...entry }))
  const oldResult = p.result
  core.refinePart.mockResolvedValueOnce({ ...generatedMesh(), nodeCount: 16, tetCount: 4 })
  let finish!: (value: SolutionData) => void
  core.solvePart.mockImplementationOnce(
    () =>
      new Promise<SolutionData>((resolve) => {
        finish = resolve
      }),
  )

  const request = p.refine()
  await vi.waitFor(() => expect(core.solvePart).toHaveBeenCalledTimes(3))
  p.stopSolve()
  finish(solution())
  await request

  expect(p.study).toEqual(entries)
  expect(p.result).toBe(oldResult)
  expect(p.canCheckBuckling).toBe(false)
})

it('starts a new one-entry study when a solve generates a mesh', async () => {
  const p = await startedStudy()
  core.meshPart.mockResolvedValueOnce({ ...generatedMesh(), nodeCount: 28, tetCount: 7 })
  p.volumeMesh = null

  await p.runSolve()

  expect(core.askConfirm).not.toHaveBeenCalled()
  expect(p.studyStarted).toBe(false)
  expect(p.study).toHaveLength(1)
  expect(p.study[0]).toMatchObject({ elements: 7, nodes: 28 })
})

it('keeps the result and study when a parameter changes in Solve', async () => {
  const p = await startedStudy()
  const result = p.result
  const study = p.study
  const load = p.loads[0] as Extract<Load, { kind: 'force' }>
  const value = load.vector[2]!
  p.step = 3
  core.loadStl.mockClear()
  core.meshPart.mockClear()
  core.solvePart.mockClear()

  load.vector[2] = value + 2
  await nextTick()

  expect(p.loads[0]).toMatchObject({ vector: [0, 0, value + 2] })
  expect(p.result).toBe(result)
  expect(p.study).toBe(study)
  expect(core.askConfirm).not.toHaveBeenCalled()
  expect(core.loadStl).not.toHaveBeenCalled()
  expect(core.meshPart).not.toHaveBeenCalled()
  expect(core.solvePart).not.toHaveBeenCalled()

  await p.runSolve()
  expect(core.solvePart.mock.calls[0]![0].loadValues[3]).toBe(value + 2)
  const nextResult = p.result
  const nextStudy = p.study
  load.vector[2] = load.vector[2]! + 1
  await nextTick()
  expect(p.result).toBe(nextResult)
  expect(p.study).toBe(nextStudy)
  expect(core.askConfirm).not.toHaveBeenCalled()
})

it.each([
  ['largeRotation', 'largeRotation'],
  ['largeStrain', 'largeStrain'],
  ['arcLength', 'arcLength'],
  ['plasticity', 'plasticity'],
  ['buckling', 'bucklingEnabled'],
] as const)('sets %s without asking or clearing the result and study', async (mode, property) => {
  const p = await startedStudy()
  const result = p.result
  const study = p.study
  p.step = 3
  core.solvePart.mockClear()

  await p.setSolveMode(mode, true)

  expect(core.askConfirm).not.toHaveBeenCalled()
  expect(p[property]).toBe(true)
  expect(p.result).toBe(result)
  expect(p.study).toBe(study)
  expect(p.step).toBe(3)
  expect(core.solvePart).not.toHaveBeenCalled()
})

it('starts a large-rotation solve without asking to delete the study', async () => {
  const p = await startedStudy()
  core.solvePart.mockClear()

  expect(await p.runLargeRotationSolve()).toBe(true)

  expect(p.largeRotation).toBe(true)
  expect(core.askConfirm).not.toHaveBeenCalled()
  expect(core.solvePart).toHaveBeenCalledTimes(1)
})

it('leaves Results for Material without asking and keeps the result and study', async () => {
  const p = await startedStudy()
  const result = p.result
  const study = p.study
  p.buckling = { factors: new Float64Array([2]), modes: new Float32Array(9) }
  const buckling = p.buckling

  await p.goTo(1)

  expect(core.askConfirm).not.toHaveBeenCalled()
  expect(p.step).toBe(1)
  expect(p.result).toBe(result)
  expect(p.buckling).toBe(buckling)
  expect(p.study).toBe(study)
})

it('moves between Results and Solve without asking or clearing', async () => {
  const p = await startedStudy()
  const result = p.result
  const study = p.study

  await p.goTo(3)

  expect(p.step).toBe(3)
  expect(p.result).toBe(result)
  expect(p.study).toBe(study)
  await p.goTo(4)
  expect(p.step).toBe(4)
  expect(p.result).toBe(result)
  expect(p.study).toBe(study)
  expect(core.askConfirm).not.toHaveBeenCalled()
})

it('keeps the result, buckling and study when leaving Results for Supports', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  const result = p.result
  p.buckling = { factors: new Float64Array([2]), modes: new Float32Array(9) }
  const buckling = p.buckling

  await p.goTo(2)

  expect(p.step).toBe(2)
  expect(p.result).toBe(result)
  expect(p.study).toHaveLength(1)
  expect(p.buckling).toBe(buckling)
  expect(core.askConfirm).not.toHaveBeenCalled()
})

it('leaves Solve without asking when no study has started', async () => {
  const p = await readyForSolve()
  p.step = 3

  await p.goTo(1)

  expect(p.step).toBe(1)
  expect(p.result).toBeNull()
  expect(p.study).toEqual([])
  expect(core.askConfirm).not.toHaveBeenCalled()
})

it('keeps a running solve and its old result during backward navigation', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValueOnce(solution())
  await p.runSolve()
  const result = p.result
  p.buckling = { factors: new Float64Array([2]), modes: new Float32Array(9) }
  const buckling = p.buckling
  let finish!: (value: SolutionData) => void
  core.solvePart.mockImplementationOnce(
    () =>
      new Promise<SolutionData>((resolve) => {
        finish = resolve
      }),
  )

  const running = p.runSolve()
  await vi.waitFor(() => expect(core.solvePart).toHaveBeenCalledTimes(2))
  expect(p.result).toBe(result)
  expect(p.buckling).toBe(buckling)

  await p.goTo(2)

  expect(p.step).toBe(2)
  expect(p.solve.running).toBe(true)
  expect(core.cancelSolve).not.toHaveBeenCalled()
  expect(p.result).toBe(result)
  expect(p.buckling).toBe(buckling)
  expect(core.askConfirm).not.toHaveBeenCalled()

  finish({ ...solution(), maxDeformation: 8 })
  await running
  expect(p.result?.maxDeformation).toBe(8)
  expect(p.buckling).toBeNull()
})

it('regenerates the mesh without asking or clearing the result and study', async () => {
  const p = await startedStudy()
  const result = p.result
  const study = p.study
  const mesh = p.volumeMesh
  const nextMesh = { ...generatedMesh(), nodeCount: 8 }
  core.meshPart.mockClear()
  core.meshPart.mockResolvedValueOnce(nextMesh)

  await p.generateMesh()

  expect(core.meshPart).toHaveBeenCalledTimes(1)
  expect(core.askConfirm).not.toHaveBeenCalled()
  expect(p.meshing).toBe(false)
  expect(p.volumeMesh).toBe(nextMesh)
  expect(p.result).toBe(result)
  expect(p.result?.mesh).toBe(mesh)
  expect(p.study).toBe(study)
})

it('imports a replacement with no dialog and clears the old result and study', async () => {
  const p = await startedStudy()
  core.loadStl.mockClear()

  await p.importBytes('replacement.stl', cube())

  expect(core.askConfirm).not.toHaveBeenCalled()
  expect(core.loadStl).toHaveBeenCalledOnce()
  expect(p.part?.name).toBe('replacement.stl')
  expect(p.result).toBeNull()
  expect(p.study).toEqual([])
  expect(p.volumeMesh).toBeNull()
})

it('deletes faces after a confirm that deletes the result and the study', async () => {
  const p = await startedStudy()
  const result = p.result
  const study = p.study
  const oldMesh = p.part!.mesh
  const changed = { ...oldMesh, positions: oldMesh.positions.map((value) => value + 1) }
  core.deleteFaces.mockResolvedValueOnce(changed)
  core.askConfirm.mockResolvedValueOnce(false)

  await p.deleteFaces([0])

  expect(core.deleteFaces).not.toHaveBeenCalled()
  expect(p.result).toBe(result)
  expect(p.study).toBe(study)

  core.askConfirm.mockResolvedValueOnce(true)
  await p.deleteFaces([0])

  expect(core.askConfirm).toHaveBeenLastCalledWith({
    title: 'Delete the result',
    text: 'This change deletes the result and the convergence study (2 meshes).',
    confirm: 'Delete the result',
    danger: true,
  })
  expect(core.deleteFaces).toHaveBeenCalledTimes(1)
  expect(p.part!.mesh).toBe(changed)
  expect(p.volumeMesh).toBeNull()
  expect(p.result).toBeNull()
  expect(p.study).toEqual([])
})

it('sends picked points and support and load zones to the mesher', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const base = p.part!.mesh.vertexPositions.length / 3
  p.addPoint([0.3, -0.4, 1])
  p.addPoint([0.5, 0.1, -1])
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addSupport('fixed', { type: 'vertex', ids: [base, 2] })
  p.addSupport('rests', { type: 'vertex', ids: [base + 1] })
  p.addSupport('fixed', { type: 'edge', ids: [0, 1] })
  p.addLoad('force', { type: 'vertex', ids: [3] })
  p.addLoad('pressure', { type: 'face', ids: [1] })
  p.updateSupport(p.supports[1]!.id, { radius: undefined })
  p.updateSupport(p.supports[2]!.id, { radius: 0.25 })
  p.updateSupport(p.supports[3]!.id, { radius: 0.5 })
  p.updateLoad(p.loads[0]!.id, { radius: 0.4 })
  core.meshPart.mockResolvedValue(generatedMesh())

  await p.generateMesh()

  const constraints = core.meshPart.mock.calls[0]![3]!
  expect(constraints.points).toEqual(new Float64Array([0.3, -0.4, 1]))
  expect(constraints.zones).toEqual(
    new Float64Array([2, 0, 0.25, 3, 0.5, 0.1, -1, 0, 0, 0.5, 2, 0, 1, 1, 0, 0.4, 1, 3]),
  )
})

it('marks the mesh stale only when a support or load zone changes', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const base = p.part!.mesh.vertexPositions.length / 3
  p.addPoint([0.3, -0.4, 1])
  p.addSupport('fixed', { type: 'vertex', ids: [base] })
  p.addLoad('force', { type: 'edge', ids: [0] })
  p.updateLoad(p.loads[0]!.id, { radius: 0.4 })
  core.meshPart.mockResolvedValue(generatedMesh())
  const meshed = async () => {
    await p.generateMesh()
    expect(p.volumeMesh).not.toBeNull()
  }

  await meshed()
  p.updateLoad(p.loads[0]!.id, { vector: [0, 0, -50] })
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addLoad('pressure', { type: 'face', ids: [1] })
  expect(p.volumeMesh).not.toBeNull()

  p.updateLoad(p.loads[0]!.id, { radius: 0.6 })
  expect(p.volumeMesh).toBeNull()
  await meshed()
  p.updateLoad(p.loads[0]!.id, { target: { type: 'edge', ids: [1] } })
  expect(p.volumeMesh).toBeNull()
  await meshed()
  p.addPoint([0.5, 0.1, -1])
  p.updateSupport(p.supports[0]!.id, { target: { type: 'vertex', ids: [base + 1] } })
  expect(p.volumeMesh).toBeNull()
  await nextTick()
  await meshed()
  p.addSupport('fixed', { type: 'edge', ids: [2] })
  expect(p.volumeMesh).toBeNull()
  await meshed()
  p.removeLoad(p.loads[0]!.id)
  expect(p.volumeMesh).toBeNull()
})

it('remeshes on a support kind change only when the face clips its zone', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const base = p.part!.mesh.vertexPositions.length / 3
  p.addPoint([0, 0, 1])
  p.addPoint([0.9, 0, 1])
  p.addSupport('rests', { type: 'vertex', ids: [base] })
  p.addSupport('rests', { type: 'vertex', ids: [base + 1] })
  p.updateSupport(p.supports[0]!.id, { radius: 0.5 })
  p.updateSupport(p.supports[1]!.id, { radius: 0.5 })
  core.meshPart.mockResolvedValue(generatedMesh())
  await p.generateMesh()

  p.updateSupport(p.supports[0]!.id, { kind: 'fixed' })
  expect(p.volumeMesh).not.toBeNull()
  p.updateSupport(p.supports[1]!.id, { kind: 'fixed' })
  expect(p.volumeMesh).toBeNull()
})

it('solves with the GPU plan and on the CPU when the GPU does not start', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  core.initGpu.mockResolvedValue('adapter')
  Object.assign(p.gpu, { enabled: true, error: '', tangent: 'f32', solver: 'mixed' })
  p.plasticity = true

  core.solvePart.mockResolvedValueOnce({
    ...solution(),
    gpu: { tangent: 'f32', solver: 'mixed', fallback: 'Reason.' },
  })
  await p.runSolve()
  expect(core.initGpu).toHaveBeenCalledOnce()
  expect(core.solvePart.mock.calls[0]![0]).toMatchObject({ tangent: 'f32', solver: 'mixed' })
  expect(p.solve.gpu).toEqual({ tangent: 'f32', solver: 'mixed', fallback: 'Reason.' })

  core.initGpu.mockRejectedValue(new Error('Device lost.'))
  await p.runSolve()
  expect(core.solvePart.mock.calls[1]![0].tangent).toBeUndefined()
  expect(p.solve.gpu).toBeNull()
  expect(p.gpu.error).toBe('The GPU did not start (Device lost).')
})

it('takes the slice range from the volume mesh in the Solve step', () => {
  const p = useProjectStore()
  p.volumeMesh = { positions: new Float32Array([0, 0, 0, 4, 2, 6]) } as GeneratedMesh
  expect(p.sliceRange).toBeNull()
  p.step = 3
  expect(p.sliceRange).toEqual([0, 4])
  expect(p.slice.offset).toBe(2)
  p.slice.axis = 'z'
  expect(p.sliceRange).toEqual([0, 6])
})

it('optimizes the solved part with the options, solves it again, closes the subsection and restores the original part without a solve', async () => {
  const p = await readyForSolve()
  core.meshPart.mockResolvedValue({
    ...generatedMesh(),
    prismCount: 1,
    wallVolume: 1,
    coreVolume: 4,
  })
  await p.generateMesh()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  const original = p.part!.mesh
  expect(p.canOptimize).toBe(true)
  const scale = UNITS[p.unit]
  const limit = Math.max(2 * (2 * p.wallThickness + p.lineWidth), (Math.cbrt(5) / 10) * scale)
  expect(p.detailSize).toBeNull()
  expect(p.defaultDetailSize).toBeCloseTo(Math.min(p.part!.mesh.defaultMeshSize! * scale, limit))
  p.meshSize = limit / 2
  expect(p.defaultDetailSize).toBeCloseTo(limit / 2)
  p.meshSize = null
  p.result = { ...p.result!, mesh: { ...p.result!.mesh, prismCount: 0 } }
  expect(p.defaultDetailSize).toBeNull()
  p.detailSize = 2
  expect(p.optimizeVolume).toBe(70)
  expect(p.symmetry).toBe('none')
  expect(p.lockedFeatures).toEqual([
    { type: 'face', id: 0 },
    { type: 'face', id: 1 },
  ])
  p.toggleFrozen({ type: 'face', id: 0 })
  p.toggleFrozen({ type: 'edge', id: 3 })
  p.toggleFrozen({ type: 'vertex', id: 2 })
  p.toggleFrozen({ type: 'vertex', id: 2 })
  expect(p.frozen).toEqual([{ type: 'edge', id: 3 }])
  p.optimizeVolume = 60
  p.symmetry = 'x'

  const optimizedMesh = { ...original }
  core.optimizePart.mockImplementation(async (_, onProgress) => {
    onProgress?.(3, 0.8)
    expect(p.solve).toMatchObject({ running: true, stage: 'Optimize iteration 3, volume 80 %' })
    expect(p.optimizing).toBe(true)
    return { mesh: optimizedMesh, fraction: 0.65 }
  })
  core.meshPart.mockResolvedValue({ ...generatedMesh(), wallVolume: 0.9, coreVolume: 2 })
  p.optimizeOpen = true
  localStorage.setItem('feather-fold-optimize', 'open')
  await p.optimize()
  expect(p.optimizeOpen).toBe(false)
  expect(localStorage.getItem('feather-fold-optimize')).toBe('closed')
  const input = core.optimizePart.mock.calls[0]![0]
  expect(input).toMatchObject({
    volumeFraction: 0.6,
    frozenFaces: new Uint32Array(),
    frozenEdges: Uint32Array.from([3]),
    frozenVertices: new Uint32Array(),
    detailSize: 2 / scale,
  })
  expect(Array.from(input.plane!).slice(3)).toEqual([1, 0, 0])
  expect(p.part!.mesh).toBe(optimizedMesh)
  expect(p.frozen).toEqual([{ type: 'edge', id: 3 }])
  expect(p.supports).toHaveLength(1)
  expect(p.result!.mesh.wallVolume).toBe(0.9)
  expect(p.step).toBe(4)
  expect(JSON.parse(p.solvedSetup!).part.optimized).toEqual({
    wallVolume: 1,
    coreVolume: 4,
    infill: p.infill / 100,
    target: 0.6,
    reached: 0.65,
  })
  const report = p.optimizeResult!
  expect(report).toMatchObject({ target: 0.6, reached: 0.65 })
  expect(report.volumeAfter / report.volumeBefore).toBeCloseTo(2.9 / 5)
  expect(report.massAfter / report.massBefore).toBeCloseTo(1.3 / 1.8)
  expect(report.sameMassInfill).toBeCloseTo(0.3 / 4)

  core.askConfirm.mockResolvedValue(false)
  await p.restoreOriginal()
  expect(p.optimized).not.toBeNull()
  core.askConfirm.mockResolvedValue(true)
  core.restoreGeometry.mockResolvedValue(original)
  const solves = core.solvePart.mock.calls.length
  await p.restoreOriginal()
  expect(core.askConfirm.mock.calls[1]![0].text).toBe(
    'This deletes the optimized shape and its result. The supports and the loads stay. Then run the simulation again.',
  )
  expect(p.part!.mesh).toBe(original)
  expect(p.optimized).toBeNull()
  expect(p.supports).toHaveLength(1)
  expect(core.solvePart).toHaveBeenCalledTimes(solves)
  expect(p.result).toBeNull()
  expect(p.volumeMesh).toBeNull()
  expect(p.step).toBe(3)
  expect(p.stepState(3)).toBe('not-done')
  expect(p.canSolve).toBe(true)
  expect(p.optimizeResult).toBeNull()
})

it('optimizes with a load on an edge and a support at a picked point, and moves the point after the new vertices', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const base = p.part!.mesh.vertexPositions.length / 3
  p.addSupport('fixed', { type: 'face', ids: [0] })
  p.addLoad('force', { type: 'edge', ids: [1] })
  p.addPoint([1, 2, 3])
  p.addSupport('fixed', { type: 'vertex', ids: [base] })
  core.meshPart.mockResolvedValue(generatedMesh())
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  expect(p.canOptimize).toBe(true)
  const original = p.part!.mesh
  const { points, zones } = core.meshPart.mock.calls[0]![3]!
  expect(zones.length).toBeGreaterThan(0)
  const optimizedMesh = {
    ...original,
    vertexPositions: Float32Array.from([...original.vertexPositions, 7, 8, 9]),
  }
  core.optimizePart.mockResolvedValue({ mesh: optimizedMesh, fraction: 0.7 })
  await p.optimize()
  expect(core.optimizePart.mock.calls[0]![0]).toMatchObject({ points, zones })
  expect(p.supports[1]!.target.ids).toEqual([base + 1])
  expect(core.meshPart.mock.lastCall![3]).toEqual({ points, zones })
  core.askConfirm.mockResolvedValue(true)
  core.restoreGeometry.mockResolvedValue(original)
  await p.restoreOriginal()
  expect(p.supports[1]!.target.ids).toEqual([base])
})

it('lets material come back only in a run on an optimized part that is not simplified, and keeps the volumes of the original part', async () => {
  const p = await readyForSolve()
  core.meshPart.mockResolvedValue({ ...generatedMesh(), wallVolume: 1, coreVolume: 4 })
  await p.generateMesh()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  expect(p.allowRegrow).toBe(true)
  expect(p.canRegrow).toBe(false)
  core.optimizePart.mockImplementation(async () => ({ mesh: { ...p.part!.mesh }, fraction: 0.7 }))
  core.meshPart.mockResolvedValue({ ...generatedMesh(), wallVolume: 0.9, coreVolume: 2 })
  await p.optimize()
  expect(core.optimizePart.mock.lastCall![0].regrow).toBe(false)
  expect(p.canRegrow).toBe(true)
  await p.optimize()
  expect(core.optimizePart.mock.lastCall![0].regrow).toBe(true)
  expect(p.optimized).toMatchObject({ wallVolume: 1, coreVolume: 4, reached: 0.7 })
  p.allowRegrow = false
  await p.optimize()
  expect(core.optimizePart.mock.lastCall![0].regrow).toBe(false)
  p.allowRegrow = true
  p.geometryEdited = true
  expect(p.canRegrow).toBe(false)
  await p.optimize()
  expect(core.optimizePart.mock.lastCall![0].regrow).toBe(false)
})

it('keeps the last preview of the optimization while it runs and clears it at the end', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  const preview = new Float32Array(9)
  for (const outcome of ['done', 'failed'])
    core.optimizePart.mockImplementationOnce(async (_, onProgress) => {
      onProgress?.(5, 0.9, preview)
      onProgress?.(6, 0.85)
      expect(p.optimizePreview).toBe(preview)
      if (outcome === 'failed') throw new Error('The optimization was stopped.')
      return { mesh: { ...p.part!.mesh }, fraction: 0.7 }
    })
  await p.optimize()
  expect(p.optimizePreview).toBeNull()
  core.solvePart.mockResolvedValue(solution())
  await p.optimize()
  expect(p.optimizePreview).toBeNull()
  expect(core.optimizePart).toHaveBeenCalledTimes(2)
})

it('keeps the part when the optimization stops or fails, and keeps the optimized part when the mesh fails', async () => {
  const p = await readyForSolve()
  core.solvePart.mockResolvedValue(solution())
  await p.runSolve()
  const original = p.part!.mesh
  const solved = p.result
  core.optimizePart.mockImplementation(
    () =>
      new Promise((_, reject) =>
        core.cancelSolve.mockImplementation(() =>
          reject(Object.assign(new Error('cancelled'), { name: 'AbortError' })),
        ),
      ),
  )
  const run = p.optimize()
  expect(p.solve.running).toBe(true)
  p.stopSolve()
  await run
  expect(p.part!.mesh).toBe(original)
  expect(p.result).toBe(solved)
  expect(p.solve).toMatchObject({ running: false, error: '' })
  expect(p.optimizing).toBe(false)

  core.optimizePart.mockRejectedValue(new Error('All the part is near a support.'))
  await p.optimize()
  expect(p.solve.error).toBe('The optimization failed: All the part is near a support.')
  expect(p.part!.mesh).toBe(original)
  expect(p.optimized).toBeNull()

  const optimizedMesh = { ...original }
  core.optimizePart.mockResolvedValue({ mesh: optimizedMesh, fraction: 0.7 })
  core.meshPart.mockRejectedValue(new Error('A gap is too narrow'))
  p.optimizeOpen = true
  await p.optimize()
  expect(p.optimizeOpen).toBe(true)
  expect(p.part!.mesh).toBe(optimizedMesh)
  expect(p.optimized).toMatchObject({ reached: 0.7 })
  expect(p.result).toBeNull()
  expect(p.meshError).toBe('The mesh cannot be made: A gap is too narrow.')
})
