import { readFileSync } from 'node:fs'
import { isDeepStrictEqual } from 'node:util'
import { initSync, type Part } from '@wasm'
import { createPinia, getActivePinia, setActivePinia } from 'pinia'
import { beforeAll, beforeEach, expect, it, vi } from 'vitest'
import { createApp, nextTick } from 'vue'
import { beamStl, BOX, BOX_TRIANGLES, GROOVE, GROOVE_TRIANGLES } from './beam.fixture'
import type { SolutionData, StoredMesh, StoredPart } from './core'
import { useProjectStore } from './stores/project'
import { unzipSync as unzip, zipSync as zip } from 'fflate'
import ViewPort from './components/ViewPort.vue'

type Core = typeof import('./core')

const core = vi.hoisted(() => ({
  part: undefined as Part | undefined,
  plain: <T>(object: { free(): void }) => {
    const descriptors = Object.getOwnPropertyDescriptors(Object.getPrototypeOf(object))
    const out = Object.fromEntries(
      Object.entries(descriptors)
        .filter(([, descriptor]) => descriptor.get)
        .map(([key]) => [key, object[key as keyof typeof object]]),
    )
    object.free()
    return out as T
  },
}))

const view = vi.hoisted(() => ({ mesh: null as unknown, fields: null as unknown }))
vi.mock('@/viewer/viewer', () => ({
  normalizedBucklingMode: () => null,
  Viewer: function () {
    const calls: Record<string, (value: unknown) => void> = {
      setMesh: () => Object.assign(view, { mesh: null, fields: null }),
      setVolumeMesh: (mesh) => Object.assign(view, { mesh, fields: null }),
      setResult: (fields) => (view.fields = fields),
    }
    return new Proxy({}, { get: (_, key: string) => calls[key] ?? (() => {}) })
  },
}))
vi.mock('@/dialog', () => ({ askConfirm: vi.fn<() => Promise<boolean>>(async () => true) }))
vi.mock('@/core', async () => {
  const wasm = await import('@wasm')
  const mesh = await import('./mesh')
  return {
    loadStl: vi.fn<Core['loadStl']>(async (bytes: Uint8Array, stored?: StoredPart) => {
      const part = wasm.load_stl(bytes)
      const surface = stored ? mesh.restorePart(part, stored) : mesh.toMesh(part, false)
      core.part?.free()
      core.part = part
      return surface
    }),
    restoreMesh: vi.fn<Core['restoreMesh']>(async (stored: StoredMesh) =>
      mesh.restoreMesh(core.part!, stored),
    ),
    meshPart: vi.fn<Core['meshPart']>(async (_, wall, infill, constraints, follow) =>
      mesh.toVolumeMesh(
        core.part!.mesh(wall, infill, undefined, constraints?.points, constraints?.zones, follow),
      ),
    ),
    solvePart: vi.fn<Core['solvePart']>(async (input) => {
      const solution = core.plain<Record<string, unknown>>(
        core.part!.solve(
          input.material,
          input.gravity,
          input.scale,
          input.fixedFaces,
          input.fixedEdges,
          input.fixedVertices,
          input.restsOnFaces,
          input.liftFaces,
          input.loadIds,
          input.loadOffsets,
          input.loadValues,
          undefined,
          input.wallThickness,
          input.infill,
          input.largeRotation ?? false,
          input.largeStrain ?? false,
          input.plasticity ?? false,
          input.fixedPoints,
          input.fixedRadii,
          input.restPoints,
          input.liftPoints,
        ),
      )
      return {
        ...(solution as unknown as SolutionData),
        maxDeformationAt: [...(solution.maxDeformationAt as Float64Array)] as [
          number,
          number,
          number,
        ],
        maxVonMisesAt: [...(solution.maxVonMisesAt as Float64Array)] as [number, number, number],
      }
    }),
    checkBuckling: vi.fn<Core['checkBuckling']>(async (modes: number) =>
      core.plain(core.part!.checkBuckling(modes, undefined)),
    ),
    simplifyPart: vi.fn<Core['simplifyPart']>(),
    refinePart: vi.fn<Core['refinePart']>(),
    cancelSolve: vi.fn<Core['cancelSolve']>(),
    cancelBuckling: vi.fn<Core['cancelBuckling']>(),
    cancelSimplify: vi.fn<Core['cancelSimplify']>(),
  }
})

const mocked = vi.mocked(await import('./core'))

beforeAll(() => initSync({ module: readFileSync('crates/core/pkg/feather_core_bg.wasm') }))
beforeEach(() => setActivePinia(createPinia()))

const SETTINGS = [
  'unit',
  'simplify',
  'simplifyT',
  'rotation',
  'printRotation',
  'filament',
  'material',
  'infill',
  'walls',
  'lineWidth',
  'followCurvature',
  'points',
  'supports',
  'loads',
  'selfWeight',
  'largeRotation',
  'largeStrain',
  'plasticity',
  'bucklingEnabled',
  'study',
  'scale',
  'step',
] as const

type Store = ReturnType<typeof useProjectStore>

function state(store: Store) {
  return {
    settings: Object.fromEntries(SETTINGS.map((key) => [key, store[key]])),
    volumeMesh: store.volumeMesh,
    result: store.result,
    buckling: store.buckling,
  }
}

/** Paths where the values differ, with float arrays equal to Float32 precision (normals come from Float32 nodes). */
function differences(actual: unknown, expected: unknown, path = 'state'): string[] {
  if (expected instanceof Float32Array || expected instanceof Float64Array) {
    const values = actual as Float32Array
    if (!(actual instanceof expected.constructor) || values.length !== expected.length)
      return [path]
    let size = 0
    for (const value of expected) size = Math.max(size, Math.abs(value))
    const tolerance = (path.endsWith('normals') ? 1e-4 : 1e-5) * size
    const i = expected.findIndex((value, at) => Math.abs(values[at]! - value) > tolerance)
    return i < 0 ? [] : [`${path}[${i}]: ${values[i]} is not ${expected[i]}`]
  }
  if (ArrayBuffer.isView(expected) || typeof expected !== 'object' || expected === null)
    return isDeepStrictEqual(actual, expected) ? [] : [path]
  return [...new Set([...Object.keys(expected), ...Object.keys(actual as object)])].flatMap((key) =>
    differences(
      (actual as Record<string, unknown>)[key],
      (expected as Record<string, unknown>)[key],
      `${path}.${key}`,
    ),
  )
}

/** Faces with the lowest and the highest center along the longest axis. */
function endFaces(store: Store) {
  const { positions, faceIds } = store.part!.mesh
  const sizes = store.part!.size
  const axis = sizes.indexOf(Math.max(...sizes))
  const sums = new Map<number, [number, number]>()
  faceIds.forEach((face, vertex) => {
    const [sum, count] = sums.get(face) ?? [0, 0]
    sums.set(face, [sum + positions[vertex * 3 + axis]!, count + 1])
  })
  const centers = [...sums].map(([face, [sum, count]]) => [face, sum / count] as const)
  centers.sort((a, b) => a[1] - b[1])
  return [centers[0]![0], centers[centers.length - 1]![0]]
}

async function solved(name: string, bytes: Uint8Array, setup: Partial<Store>) {
  const store = useProjectStore()
  await store.importBytes(name, bytes)
  Object.assign(store, setup)
  const [fixed, loaded] = endFaces(store)
  store.addSupport('fixed', { type: 'face', ids: [fixed!] })
  store.addLoad('force', { type: 'face', ids: [loaded!] })
  await store.runSolve()
  expect(store.solve.error).toBe('')
  expect(store.result).not.toBeNull()
  return store
}

async function open(bytes: Uint8Array) {
  setActivePinia(createPinia())
  const store = useProjectStore()
  await store.importFile(new File([bytes as Uint8Array<ArrayBuffer>], 'part.fea'))
  return store
}

it.each([
  ['tet-only beam', BOX, BOX_TRIANGLES, { infill: 100, plasticity: true }],
  ['beam with walls', GROOVE, GROOVE_TRIANGLES, { infill: 20, walls: 5, lineWidth: 0.4 }],
])(
  'saves and opens the %s with the same state',
  async (_, section, triangles, setup) => {
    const store = await solved('beam.stl', beamStl(section, triangles), setup)
    const before = state(store)
    const bytes = (await store.exportStudy())!
    const opened = await open(bytes)
    expect(opened.error).toBe('')
    expect(opened.step).toBe(4)
    expect(opened.part!.name).toBe('beam.stl')
    expect([...opened.part!.bytes]).toEqual([...store.part!.bytes])
    expect(differences(state(opened), before)).toEqual([])

    mocked.meshPart.mockClear()
    await opened.runSolve()
    expect(mocked.meshPart).not.toHaveBeenCalled()
    const fields = ({ volumeDisplacement, fields }: NonNullable<Store['result']>) => ({
      volumeDisplacement,
      displacement: fields.displacement,
      stress: fields.stress,
    })
    expect(opened.result!.mesh).toBe(opened.volumeMesh)
    expect(differences(fields(opened.result!), fields(before.result!))).toEqual([])
  },
  300_000,
)

it('saves and opens the bracket with buckling modes', async () => {
  const store = await solved('bracket.stl', new Uint8Array(readFileSync('assets/bracket.stl')), {
    bucklingEnabled: true,
  })
  expect(store.buckling?.modes.length).toBeGreaterThan(0)
  const before = state(store)
  const opened = await open((await store.exportStudy())!)
  expect(opened.error).toBe('')
  expect(differences(state(opened), before)).toEqual([])
}, 300_000)

it.each([
  ['a damaged zip', async () => new Uint8Array([80, 75, 3, 4, 1, 2, 3]), 'not a FEAther study'],
  [
    'a zip from another app',
    async () => zip({ 'readme.txt': new TextEncoder().encode('hello') }),
    'the study has no study.json',
  ],
  [
    'a missing entry',
    async (bytes: Uint8Array) => {
      const { 'results.vtu': _, ...entries } = unzip(bytes)
      return zip(entries)
    },
    'the study has no results.vtu',
  ],
  [
    'a newer format version',
    async (bytes: Uint8Array) => {
      const entries = unzip(bytes)
      const json = JSON.parse(new TextDecoder().decode(entries['study.json']))
      json.formatVersion = '2.0.0'
      return zip({ ...entries, 'study.json': new TextEncoder().encode(JSON.stringify(json)) })
    },
    'format version 2.0.0',
  ],
])(
  'shows an error for %s and keeps the current study',
  async (_, broken, message) => {
    const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
    const before = state(store)
    const part = store.part
    await store.importFile(
      new File(
        [(await broken((await store.exportStudy())!)) as Uint8Array<ArrayBuffer>],
        'part.fea',
      ),
    )
    expect(store.error).toContain(message)
    expect(store.part).toBe(part)
    expect(differences(state(store), before)).toEqual([])
  },
  300_000,
)

it('shows the deformed mesh and the field after an open over a solved study', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
  const app = createApp(ViewPort).use(getActivePinia()!)
  app.mount(document.createElement('div'))
  expect(view).toEqual({ mesh: store.result!.mesh, fields: store.result!.fields })
  await store.importFile(
    new File([(await store.exportStudy()) as Uint8Array<ArrayBuffer>], 'part.fea'),
  )
  await nextTick()
  expect(store.step).toBe(4)
  expect(view.mesh).toBe(store.result!.mesh)
  expect(view.fields).toBe(store.result!.fields)
  app.unmount()
}, 300_000)

it('opens an incomplete setup at the supports and loads step', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
  const entries = unzip((await store.exportStudy())!)
  const json = JSON.parse(new TextDecoder().decode(entries['study.json']))
  json.supports = []
  const opened = await open(
    zip({ ...entries, 'study.json': new TextEncoder().encode(JSON.stringify(json)) }),
  )
  expect(opened.error).toBe('')
  expect(opened.result).not.toBeNull()
  expect(opened.step).toBe(2)
}, 300_000)
