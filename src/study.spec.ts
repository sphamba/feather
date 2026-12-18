import { readFileSync } from 'node:fs'
import { isDeepStrictEqual } from 'node:util'
import { initSync, type Part } from '@wasm'
import { createPinia, getActivePinia, setActivePinia } from 'pinia'
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest'
import { createApp, nextTick } from 'vue'
import { beamStl, BOX, BOX_TRIANGLES, GROOVE, GROOVE_TRIANGLES } from './beam.fixture'
import type { SolutionData, StoredMesh, StoredPart } from './core'
import type { StudyRecord } from './storage'
import { useProjectStore } from './stores/project'
import { unzipSync as unzip, zipSync as zip } from 'fflate'
import SaveStatus from './components/SaveStatus.vue'
import ViewPort from './components/ViewPort.vue'
import { historyCurves } from './stores/history'
import { dataArray } from './vtu'
import { autoDeformationScale } from './viewer/result'
import schema from '../docs/reference/fea-format/study.schema.json'
import { FORMAT_VERSION, MIGRATIONS, validateStudy } from '../docs/reference/fea-format/validate.js'

type Core = ReturnType<typeof import('./core').createCore>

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

const view = vi.hoisted(() => ({
  mesh: null as unknown,
  fields: null as unknown,
  slice: null as unknown,
  maximum: 0,
}))
vi.mock('@/viewer/viewer', () => ({
  MESH_UPLOAD_SPINNER_TRIANGLES: 100_000,
  normalizedBucklingMode: () => null,
  highlightCenter: () => null,
  Viewer: function () {
    const calls: Record<string, (...values: unknown[]) => void> = {
      setMesh: () => Object.assign(view, { mesh: null, fields: null }),
      setVolumeMesh: (mesh) => Object.assign(view, { mesh, fields: null }),
      setResult: (fields) => (view.fields = fields),
      setSlice: (_, result) => (view.slice = result),
      setField: (_, maximum) => (view.maximum = maximum as number),
    }
    return new Proxy({}, { get: (_, key: string) => calls[key] ?? (() => {}) })
  },
}))
vi.mock('@/dialog', () => ({ askConfirm: vi.fn<() => Promise<boolean>>(async () => true) }))
const db = vi.hoisted(() => ({
  legacy: undefined as Uint8Array | undefined,
  records: new Map<string, StudyRecord>(),
  files: new Map<string, Uint8Array>(),
  open: null as string | null,
  edits: new Map<string, string>(),
}))
vi.mock('@/storage', async (original) => ({
  storedGpu: (await original<typeof import('@/storage')>()).storedGpu,
  setStoredGpu: () => {},
  closeFold: () => {},
  loadLegacyStudy: vi.fn<() => Promise<Uint8Array | undefined>>(async () => db.legacy),
  listStudies: vi.fn<() => Promise<StudyRecord[]>>(async () => [...db.records.values()]),
  loadStudy: vi.fn<(id: string) => Promise<Uint8Array | undefined>>(async (id: string) =>
    db.files.get(id),
  ),
  saveStudy: vi.fn<(record: StudyRecord, bytes?: Uint8Array, legacy?: boolean) => Promise<void>>(
    async (record: StudyRecord, bytes?: Uint8Array, legacy = false) => {
      db.records.set(record.id, structuredClone(record))
      if (bytes) db.files.set(record.id, bytes)
      if (legacy) db.legacy = undefined
    },
  ),
  removeStudy: vi.fn<(id: string) => Promise<void>>(async (id: string) => {
    db.records.delete(id)
    db.files.delete(id)
  }),
  openStudyId: () => db.open,
  setOpenStudyId: (id: string | null) => (db.open = id),
  storedEdits: (id: string) => db.edits.get(id) ?? null,
  setStoredEdits: (id: string, edits: string | null) =>
    edits === null ? db.edits.delete(id) : db.edits.set(id, edits),
}))
vi.mock('@/core', async () => {
  const wasm = await import('@wasm')
  const mesh = await import('./mesh')
  const api = {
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
    meshPart: vi.fn<Core['meshPart']>(async (_, wall, infill, constraints, follow, size) => {
      core.part!.setMeshSize(size ?? 0)
      return mesh.toVolumeMesh(
        core.part!.mesh(wall, infill, undefined, constraints?.points, constraints?.zones, follow),
      )
    }),
    solvePart: vi.fn<Core['solvePart']>(async (input) => {
      core.part!.setSolveTolerances(input.linearTolerance ?? 0, input.newtonTolerance ?? 0)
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
          input.layered,
          input.contacts,
          input.displacements,
          input.arcLength ?? false,
          input.plasticUnload ?? true,
          input.supportItems,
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
    checkModal: vi.fn<Core['checkModal']>(async (modes: number) =>
      core.plain(core.part!.checkModal(modes, undefined)),
    ),
    faceSizes: vi.fn<Core['faceSizes']>(async () => core.part!.faceSizes()),
    deleteFaces: vi.fn<Core['deleteFaces']>(async (faces: number[]) => {
      core.part!.deleteFaces(Uint32Array.from(faces))
      return mesh.toMesh(core.part!, false)
    }),
    restoreGeometry: vi.fn<Core['restoreGeometry']>(async () => {
      core.part!.restoreOriginal()
      return mesh.toMesh(core.part!, false)
    }),
    refinePart: vi.fn<Core['refinePart']>(async (_, wall, infill, constraints, follow, size) => {
      core.part!.setMeshSize(size ?? 0)
      return mesh.toVolumeMesh(
        core.part!.refine(wall, infill, undefined, constraints?.points, constraints?.zones, follow),
      )
    }),
    cancelSolve: vi.fn<Core['cancelSolve']>(),
    cancelBuckling: vi.fn<Core['cancelBuckling']>(),
    dispose: vi.fn<Core['dispose']>(),
  }
  return { createCore: () => api }
})

const mocked = vi.mocked((await import('./core')).createCore())
const storage = vi.mocked(await import('./storage'))

beforeAll(() => initSync({ module: readFileSync('crates/core/pkg/feather_core_bg.wasm') }))
beforeEach(() => {
  setActivePinia(createPinia())
  Object.assign(db, { legacy: undefined, open: null })
  db.records.clear()
  db.files.clear()
  db.edits.clear()
  storage.saveStudy.mockClear()
})
afterEach(() => vi.useRealTimers())

const SETTINGS = [
  'unit',
  'geometryEdited',
  'smallFacesT',
  'rotation',
  'printRotation',
  'filament',
  'material',
  'layered',
  'infill',
  'walls',
  'lineWidth',
  'followCurvature',
  'meshSize',
  'points',
  'supports',
  'loads',
  'selfWeight',
  'largeRotation',
  'largeStrain',
  'arcLength',
  'plasticity',
  'plasticUnload',
  'linearTolerance',
  'newtonTolerance',
  'bucklingEnabled',
  'modalEnabled',
  'bucklingModes',
  'modalModes',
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
    modal: store.modal,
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

async function validate(bytes: Uint8Array) {
  const { errors, warnings } = await validateStudy(unzip(bytes), schema)
  return { errors, warnings }
}

const VALID = { errors: [], warnings: [] }
const half = (values: Float32Array) => values.map((value) => value / 2)

async function open(bytes: Uint8Array) {
  setActivePinia(createPinia())
  const store = useProjectStore()
  await store.importFile(new File([bytes as Uint8Array<ArrayBuffer>], 'part.fea'))
  return store
}

it.each([
  [
    'tet-only beam',
    BOX,
    BOX_TRIANGLES,
    { infill: 100, plasticity: true, meshSize: 20, newtonTolerance: 1e-7 },
  ],
  ['beam with walls', GROOVE, GROOVE_TRIANGLES, { infill: 20, walls: 5, lineWidth: 0.4 }],
])(
  'saves and opens the %s with the same state',
  async (_, section, triangles, setup) => {
    const store = await solved('beam.stl', beamStl(section, triangles), setup)
    const before = state(store)
    const bytes = (await store.exportStudy())!
    expect(await validate(bytes)).toEqual(VALID)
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

it('opens an old study with the isotropic solve and the preset or isotropic layer values', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), {
    infill: 100,
    plasticUnload: false,
    meshSize: 20,
    linearTolerance: 1e-6,
    newtonTolerance: 1e-7,
  })
  const files = unzip((await store.exportStudy())!)
  const json = JSON.parse(new TextDecoder().decode(files['study.json']))
  expect(json.solve.plasticUnload).toBe(false)
  expect([json.print.meshSize, json.solve.linearTolerance, json.solve.newtonTolerance]).toEqual([
    20, 1e-6, 1e-7,
  ])
  delete json.material.layered
  delete json.print.meshSize
  for (const key of [
    'modal',
    'bucklingModes',
    'modalModes',
    'plasticUnload',
    'linearTolerance',
    'newtonTolerance',
  ])
    delete json.solve[key]
  delete json.modal
  for (const key of ['Ez', 'nuZ', 'Gxz']) delete json.material.values[key]
  for (const [preset, layer] of [
    ['PLA', { Ez: 2500, nuZ: 0.36, Gxz: 920 }],
    ['Custom', { Ez: 2900, nuZ: 0.36, Gxz: 2900 / (2 * (1 + 0.36)) }],
  ] as const) {
    json.material.preset = preset
    const opened = await open(
      zip({ ...files, 'study.json': new TextEncoder().encode(JSON.stringify(json)) }),
    )
    expect(opened.error).toBe('')
    expect(opened.layered).toBe(false)
    expect(opened.result).not.toBeNull()
    expect(opened.material).toMatchObject(layer)
    expect([opened.modalEnabled, opened.bucklingModes, opened.modalModes]).toEqual([false, 3, 3])
    expect(opened.plasticUnload).toBe(true)
    expect([opened.meshSize, opened.linearTolerance, opened.newtonTolerance]).toEqual([
      null,
      null,
      null,
    ])
    expect(opened.modal).toBeNull()
  }
}, 300_000)

it('saves and opens a thin plate with quadrilateral boundary faces', async () => {
  const plate = BOX.map(([y, z]) => [y!, z! / 5])
  const store = await solved('plate.stl', beamStl(plate, BOX_TRIANGLES), { infill: 100 })
  expect(store.volumeMesh!.boundaryQuads.length).toBeGreaterThan(0)
  const before = state(store)
  const bytes = (await store.exportStudy())!
  expect(await validate(bytes)).toEqual(VALID)
  expect(differences(state(await open(bytes)), before)).toEqual([])
  expect((await validate(edit(bytes, () => {}, withoutArray('boundary_quad_id')))).errors).toEqual([
    'results.vtu FieldData: boundary_quads and boundary_quad_id do not have the same number of tuples',
  ])
}, 300_000)

it('saves and opens a study with the displacement and support reactions, and opens 1.9.0 and 1.1.0 files', async () => {
  const store = useProjectStore()
  await store.importBytes('beam.stl', beamStl(BOX, BOX_TRIANGLES))
  store.infill = 100
  const [fixed, moved] = endFaces(store)
  store.addSupport('fixed', { type: 'face', ids: [fixed!] })
  store.addLoad('displacement', { type: 'face', ids: [moved!] })
  store.updateLoad(store.loads[0]!.id, { others: 'fixed' })
  await store.runSolve()
  expect(store.solve.error).toBe('')
  const [reaction, support] = store.result!.reactions!
  expect(reaction!.id).toBe(store.loads[0]!.id)
  expect(reaction!.force[2]).toBeLessThan(0)
  expect(support!.id).toBe(store.supports[0]!.id)
  expect(support!.force[2]).toBeCloseTo(-reaction!.force[2], 3)
  expect(store.result!.maxDeformation).toBeCloseTo(1, 3)

  const before = state(store)
  const bytes = (await store.exportStudy())!
  const json = studyJson(bytes)
  expect(json.formatVersion).toBe(FORMAT_VERSION)
  expect(json.loads[0]).toMatchObject({ kind: 'displacement', unit: 'mm', others: 'fixed' })
  expect(json.results.reactions).toEqual([reaction, support])
  expect(json.results.history.supports).toEqual(store.result!.history!.supports)
  const [curve] = historyCurves(store.result!.history!, store.result!.loadFraction)
  expect(curve!.reaction).toBe(true)
  expect(curve!.points[0]).toEqual([0, 0])
  expect(curve!.points[1]![0]).toBeCloseTo(1, 9)
  expect(curve!.points[1]![1]).toBeCloseTo(-reaction!.force[2], 6)
  expect(json.results.history.scalars).toHaveLength(8)
  expect(await validate(bytes)).toEqual(VALID)
  expect(differences(state(await open(bytes)), before)).toEqual([])

  const withoutSupports = edit(bytes, (study) => {
    study.formatVersion = '1.9.0'
    study.results.reactions = [reaction]
    delete study.results.history.supports
  })
  expect(await validate(withoutSupports)).toEqual(VALID)
  const old = await open(withoutSupports)
  expect(old.result!.reactions).toEqual([reaction])
  expect(old.result!.history!.supports).toBeUndefined()

  const older = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
  const oldBytes = edit(
    (await older.exportStudy())!,
    (study) => {
      study.formatVersion = '1.1.0'
      delete study.results.history
    },
    (text) => text.replace(/<DataArray[^>]*Name="history_[^>]*>[^<]*<\/DataArray>\n/g, ''),
  )
  expect(unzip(oldBytes)['results.vtu']!.length).toBeLessThan(
    unzip((await older.exportStudy())!)['results.vtu']!.length,
  )
  expect(await validate(oldBytes)).toEqual(VALID)
  const opened = await open(oldBytes)
  expect(opened.error).toBe('')
  expect(opened.studyNote).toBe('')
  expect(opened.loads.map((load) => load.kind)).toEqual(['force'])
  expect(opened.result!.history).toBeUndefined()
  expect(opened.shownResult).toBe(opened.result)
}, 300_000)

it('saves and opens a study with deleted faces with the same geometry, and restores the part', async () => {
  const store = useProjectStore()
  await store.importBytes('beam.stl', beamStl(BOX, BOX_TRIANGLES))
  const original = store.part!.mesh
  await store.deleteFaces([endFaces(store)[0]!])
  expect(store.simplifyError).toBe('')
  const edited = store.part!.mesh
  expect(new Set(edited.faceIds).size).toBe(new Set(original.faceIds).size - 1)
  const bytes = (await store.exportStudy())!
  expect(await validate(bytes)).toEqual(VALID)

  const opened = await open(bytes)
  expect(opened.error).toBe('')
  expect(opened.geometryEdited).toBe(true)
  expect([...opened.part!.mesh.faceIds]).toEqual([...edited.faceIds])
  expect(differences(opened.part!.mesh.positions, edited.positions)).toEqual([])
  await opened.restoreGeometry()
  expect(opened.geometryEdited).toBe(false)
  expect([...opened.part!.mesh.faceIds]).toEqual([...original.faceIds])
}, 300_000)

it('saves and opens a part with an edge and a vertex that the shape optimization removed', async () => {
  const store = useProjectStore()
  await store.importBytes('beam.stl', beamStl(BOX, BOX_TRIANGLES))
  await store.deleteFaces([endFaces(store)[0]!])
  const mesh = store.part!.mesh
  const vertexPositions = mesh.vertexPositions.slice().fill(NaN, 0, 3)
  const kept = Array.from({ length: mesh.edgeIds.length / 2 }, (_, at) => at).filter(
    (at) => mesh.edgeIds[at * 2] !== 0,
  )
  store.part!.mesh = {
    ...mesh,
    vertexPositions,
    edgeIds: Uint32Array.from(kept.flatMap((at) => [...mesh.edgeIds.subarray(at * 2, at * 2 + 2)])),
    edgePositions: Float32Array.from(
      kept.flatMap((at) => [...mesh.edgePositions.subarray(at * 6, at * 6 + 6)]),
    ),
  }
  const bytes = (await store.exportStudy())!
  expect(await validate(bytes)).toEqual(VALID)

  const opened = await open(bytes)
  expect(opened.error).toBe('')
  const reopened = opened.part!.mesh
  expect(reopened.edgeCount).toBe(mesh.edgeCount)
  expect(reopened.edgeIds.includes(0)).toBe(false)
  expect([...reopened.vertexPositions.subarray(0, 3)]).toEqual([NaN, NaN, NaN])
  expect(
    differences(reopened.vertexPositions.subarray(3), mesh.vertexPositions.subarray(3)),
  ).toEqual([])
}, 300_000)

it('opens an old study with a simplified geometry', async () => {
  const store = useProjectStore()
  await store.importBytes('beam.stl', beamStl(BOX, BOX_TRIANGLES))
  await store.deleteFaces([endFaces(store)[0]!])
  const edited = store.part!.mesh
  const files = unzip((await store.exportStudy())!)
  const json = JSON.parse(new TextDecoder().decode(files['study.json']))
  json.part.simplify = { enabled: true, t: 0.3 }
  const opened = await open(
    zip({ ...files, 'study.json': new TextEncoder().encode(JSON.stringify(json)) }),
  )
  expect(opened.error).toBe('')
  expect(opened.geometryEdited).toBe(true)
  expect(opened.smallFacesT).toBe(0.3)
  expect([...opened.part!.mesh.faceIds]).toEqual([...edited.faceIds])
}, 300_000)

it('opens an optimized part with the values of its mass text', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 30 })
  const optimization = { wallVolume: 2, coreVolume: 5, infill: 0.3, target: 0.7, reached: 0.71 }
  const bytes = edit((await store.exportStudy())!, (study) => {
    study.part.optimized = optimization
  })
  expect(await validate(bytes)).toEqual(VALID)
  const opened = await open(bytes)
  expect(opened.error).toBe('')
  expect(opened.optimized).toEqual(optimization)
  expect(opened.optimizeResult).toMatchObject({ target: 0.7, reached: 0.71 })
}, 300_000)

it('saves and opens the bracket with buckling and vibration modes', async () => {
  const store = await solved('bracket.stl', new Uint8Array(readFileSync('assets/bracket.stl')), {
    bucklingEnabled: true,
    bucklingModes: 4,
    modalEnabled: true,
    modalModes: 2,
  })
  expect(store.buckling?.factors.length).toBe(4)
  expect(store.modal?.frequencies.length).toBe(2)
  expect(store.modal!.modes.length).toBe(2 * store.result!.surfaceNodes.length * 3)
  const before = state(store)
  const bytes = (await store.exportStudy())!
  expect(await validate(bytes)).toEqual(VALID)
  const opened = await open(bytes)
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
    'This study was saved by a newer version of FEAther (format 2.0.0). Open it in the newest version of the app.',
  ],
  [
    'a support on a face that does not exist',
    async (bytes: Uint8Array) => edit(bytes, (json) => (json.supports[0].target.ids = [9999])),
    'study.json /supports/0/target/ids: item 0 is not a face of part.vtp',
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
  expect(view).toMatchObject({ mesh: store.result!.mesh, fields: store.result!.fields })
  const scale = store.scale
  expect(scale).toBe(
    autoDeformationScale(store.result!.mesh.positions, store.result!.fields.displacement),
  )
  store.scale = scale === 20 ? 19 : scale + 1
  await store.importFile(
    new File([(await store.exportStudy()) as Uint8Array<ArrayBuffer>], 'part.fea'),
  )
  await nextTick()
  expect(store.step).toBe(4)
  expect(view.mesh).toBe(store.result!.mesh)
  expect(view.fields).toBe(store.result!.fields)
  expect(store.scale).toBe(scale)
  app.unmount()
}, 300_000)

it('moves the view, the slice and the weak points with the time bar, but not the color scale and the verdict', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
  store.slice.on = true
  store.field = 'deformation'
  const app = createApp(ViewPort).use(getActivePinia()!)
  app.mount(document.createElement('div'))
  const result = store.result!
  await nextTick()
  expect(view.slice).toBe(result)
  expect(view.maximum).toBe(result.maxDeformation)
  expect(store.time).toBe(1)
  expect(store.shownResult).toBe(result)
  const [verdict, failure, weak] = [store.verdict, store.failureText, store.weakPoints[0]!]
  store.time = 0.5
  await nextTick()
  const shown = store.shownResult!
  expect(view.fields).toBe(shown.fields)
  expect(view.slice).toBe(shown)
  expect(view.maximum).toBe(result.maxDeformation)
  expect(differences(shown.volumeDisplacement, half(result.volumeDisplacement))).toEqual([])
  expect(differences(shown.stressComponents, half(result.stressComponents))).toEqual([])
  expect(shown.maxDeformation).toBeCloseTo(result.maxDeformation / 2, 9)
  expect(shown.maxVonMises).toBeCloseTo(result.maxVonMises / 2, 9)
  expect(differences(shown.fields.displacement, half(result.fields.displacement))).toEqual([])
  expect(store.weakPoints[0]!.safetyFactor).toBeGreaterThanOrEqual(2 * weak.safetyFactor * 0.9999)
  expect([store.verdict, store.failureText]).toEqual([verdict, failure])
  expect(store.result).toBe(result)
  store.time = 1
  await nextTick()
  expect(view.fields).toBe(result.fields)
  expect(view.slice).toBe(result)

  const old = edit((await store.exportStudy())!, (study) => (study.formatVersion = '1.4.0'))
  expect(await validate(old)).toEqual(VALID)
  await store.importFile(new File([old as Uint8Array<ArrayBuffer>], 'part.fea'))
  expect(store.result!.history!.surface).toBe(true)
  store.field = 'deformation'
  store.time = 0.5
  await nextTick()
  expect(store.shownResult).not.toBe(store.result)
  expect(view.fields).toBe(store.shownResult!.fields)
  expect(view.slice).toBe(store.result)
  expect(view.maximum).toBe(store.result!.maxDeformation)
  app.unmount()
}, 300_000)

it('refines an opened study to the same mesh as before the save', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
  const bytes = (await store.exportStudy())!
  await store.refine()
  expect(store.meshError).toBe('')
  const { volumeMesh, study } = store
  expect(study).toHaveLength(2)
  const opened = await open(bytes)
  await opened.refine()
  expect(opened.meshError).toBe('')
  expect(opened.solve.error).toBe('')
  expect(opened.refinedFrom).toBe(store.refinedFrom)
  expect(differences(opened.volumeMesh, volumeMesh)).toEqual([])
  expect(differences(opened.study, study)).toEqual([])
}, 300_000)

it('refines after a stopped refine', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
  mocked.solvePart.mockRejectedValueOnce(Object.assign(new Error(), { name: 'AbortError' }))
  await store.refine()
  expect(store.volumeMesh).toBe(store.result!.mesh)
  await store.refine()
  expect(store.meshError).toBe('')
  expect(store.solve.error).toBe('')
  expect(store.study).toHaveLength(2)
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

it('keeps a part named NaN, and reads NaN numbers', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
  const entries = unzip((await store.exportStudy())!)
  const json = JSON.parse(new TextDecoder().decode(entries['study.json']))
  json.part.name = 'NaN'
  json.results.maxStrain = 'NaN'
  const opened = await open(
    zip({ ...entries, 'study.json': new TextEncoder().encode(JSON.stringify(json)) }),
  )
  expect(opened.error).toBe('')
  expect(opened.part!.name).toBe('NaN')
  expect(opened.result!.maxStrain).toBeNaN()
}, 300_000)

function setUp(store: Store) {
  const [fixed, loaded] = endFaces(store)
  store.addSupport('fixed', { type: 'face', ids: [fixed!] })
  store.addLoad('force', { type: 'face', ids: [loaded!] })
}

it.each<[string, (store: Store) => Promise<unknown> | void, number]>([
  ['a part only', () => {}, 0],
  ['a setup with no mesh', setUp, 2],
  [
    'a contact pair',
    (store) => {
      setUp(store)
      const [a, b] = endFaces(store)
      store.addSupport('contact', { type: 'face', ids: [a!] })
      store.updateSupport(store.supports[1]!.id, { bFaces: [b!] })
    },
    2,
  ],
  ['a mesh with no result', (store) => (setUp(store), store.generateMesh()), 3],
  [
    'a convergence study',
    async (store) => {
      setUp(store)
      await store.runSolve()
      await store.runSolve(true)
    },
    4,
  ],
])(
  'saves and opens %s with the same state',
  async (_, prepare, step) => {
    const store = useProjectStore()
    await store.importBytes('beam.stl', beamStl(BOX, BOX_TRIANGLES))
    store.infill = 100
    await prepare(store)
    const before = state(store)
    before.settings.step = step
    const bytes = (await store.exportStudy())!
    expect('results.vtu' in unzip(bytes)).toBe(!!(store.volumeMesh ?? store.result))
    expect(await validate(bytes)).toEqual(VALID)
    const opened = await open(bytes)
    expect(opened.error).toBe('')
    expect(differences(state(opened), before)).toEqual([])
    if (!store.canSolve) return

    mocked.meshPart.mockClear()
    await opened.runSolve()
    expect(mocked.meshPart).toHaveBeenCalledTimes(before.volumeMesh ? 0 : 1)
    await store.runSolve()
    expect(differences(opened.result?.fields, store.result?.fields)).toEqual([])
  },
  300_000,
)

type Json = Record<string, any>

function edit(bytes: Uint8Array, change: (json: Json) => unknown, vtu?: (text: string) => string) {
  const entries = unzip(bytes)
  const json = JSON.parse(new TextDecoder().decode(entries['study.json']))
  change(json)
  entries['study.json'] = new TextEncoder().encode(JSON.stringify(json))
  if (vtu)
    entries['results.vtu'] = new TextEncoder().encode(
      vtu(new TextDecoder().decode(entries['results.vtu'])),
    )
  return zip(entries)
}

const studyJson = (bytes: Uint8Array) =>
  JSON.parse(new TextDecoder().decode(unzip(bytes)['study.json']))

const withoutArray = (name: string) => (text: string) =>
  text.replace(new RegExp(`<DataArray[^>]*Name="${name}"[^>]*>[^<]*</DataArray>\\n`), '')

it('gives errors for damaged files, and warnings only for extra data', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
  const bytes = (await store.exportStudy())!
  const errors = async (damaged: Uint8Array) => (await validate(damaged)).errors
  const { 'part.vtp': _, ...noPart } = unzip(bytes)
  expect(await errors(zip(noPart))).toEqual(['the study has no part.vtp'])
  expect(await errors(edit(bytes, (json) => (json.print.infill = 'full')))).toEqual([
    'study.json /print/infill: the value is not of type number',
  ])
  expect(await errors(edit(bytes, (json) => delete json.solve))).toEqual([
    'study.json /: the required property solve is missing',
  ])
  expect(await errors(edit(bytes, (json) => (json.loads[0].vector = [1, 2])))).toEqual([
    'study.json /loads/0/vector: the array has fewer than 3 items',
  ])
  expect(await errors(edit(bytes, (json) => (json.supports[0].kind = 'contact')))).toEqual([
    'study.json /supports/0/bFaces: a contact needs side B faces',
  ])
  expect(await errors(edit(bytes, (json) => (json.mesh = null)))).toEqual([
    'study.json /results: a result needs a mesh',
  ])
  expect(await errors(edit(bytes, () => {}, withoutArray('stress')))).toEqual([
    'results.vtu: the array PointData stress is missing',
  ])
  const short = await dataArray('displacement', 'Float32', 3, new Float32Array(3))
  expect(
    await errors(
      edit(
        bytes,
        () => {},
        (text) =>
          withoutArray('displacement')(text).replace('</PointData>', `${short}</PointData>`),
      ),
    ),
  ).toEqual([
    'results.vtu PointData displacement: the number of tuples is not the number of points',
  ])
  expect(
    await errors(
      edit(
        bytes,
        () => {},
        (text) => text.replace('vtkZLibDataCompressor', 'vtkLZ4DataCompressor'),
      ),
    ),
  ).toEqual(['results.vtu: compressor is not vtkZLibDataCompressor'])

  const temperature = await dataArray(
    'temperature',
    'Float32',
    1,
    new Float32Array(store.result!.mesh.nodeCount),
  )
  const extra = edit(
    bytes,
    (json) => ((json.comment = 'from another tool'), (json.print.nozzle = 0.4)),
    (text) => text.replace('</PointData>', `${temperature}</PointData>`),
  )
  const entries = { ...unzip(extra), 'notes.txt': new TextEncoder().encode('hello') }
  expect(await validate(zip(entries))).toEqual({
    errors: [],
    warnings: [
      'notes.txt: FEAther does not use this entry',
      'study.json /print/nozzle: FEAther does not use this property',
      'study.json /comment: FEAther does not use this property',
      'results.vtu PointData temperature: FEAther does not use this array',
    ],
  })
  const opened = await open(zip(entries))
  expect(opened.error).toBe('')
  expect(opened.step).toBe(4)
}, 300_000)

it('migrates an older format version, and opens a newer minor version with a note', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
  const before = state(store)
  const bytes = (await store.exportStudy())!
  const older = edit(bytes, (json) => {
    json.formatVersion = '0.9.0'
    json.part.units = json.part.unit
    delete json.part.unit
  })
  expect((await validate(older)).errors).toEqual([
    'study.json: FEAther cannot read format version 0.9.0',
  ])
  MIGRATIONS['0.9.0'] = ({ part: { units, ...part }, ...json }) => ({
    ...json,
    formatVersion: FORMAT_VERSION,
    part: { ...part, unit: units },
  })
  try {
    expect(await validate(older)).toEqual(VALID)
    const opened = await open(older)
    expect(opened.error).toBe('')
    expect(opened.studyNote).toBe('')
    expect(differences(state(opened), before)).toEqual([])
  } finally {
    delete MIGRATIONS['0.9.0']
  }

  const note =
    'This study was saved by a newer version of FEAther (format 1.99.0). FEAther ignores the data that it does not know.'
  const newer = edit(bytes, (json) => ((json.formatVersion = '1.99.0'), (json.future = true)))
  expect(await validate(newer)).toEqual({
    errors: [],
    warnings: [note, 'study.json /future: FEAther does not use this property'],
  })
  const opened = await open(newer)
  expect(opened.error).toBe('')
  expect(opened.studyNote).toBe(note)
  expect(differences(state(opened), before)).toEqual([])
}, 300_000)

it('marks the results of another solver version as outdated, and keeps that version at the save', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
  const bytes = (await store.exportStudy())!
  expect(studyJson(bytes).app).toEqual({ version: __APP_VERSION__ })
  expect(studyJson(bytes).results.solver).toBe(__SOLVER_VERSION__)
  expect((await open(bytes)).outdated).toBe(false)

  for (const [change, solver] of [
    [(study: Json) => (study.results.solver = '0.0.1'), '0.0.1'],
    [
      (study: Json) => {
        study.formatVersion = '1.0.0'
        delete study.app
        delete study.results.solver
      },
      '',
    ],
  ] as const) {
    const older = edit(bytes, change)
    expect(await validate(older)).toEqual(VALID)
    const opened = await open(older)
    expect(opened.error).toBe('')
    expect(opened.outdated).toBe(true)
    expect(opened.result!.solver).toBe(solver)
    expect(studyJson((await opened.exportStudy())!).results.solver).toBe(solver)
    await opened.runSolve()
    expect(opened.outdated).toBe(false)
    expect(studyJson((await opened.exportStudy())!).results.solver).toBe(__SOLVER_VERSION__)
  }
}, 300_000)

const saved = () => vi.waitUntil(() => storage.saveStudy.mock.lastCall?.[1], { timeout: 60_000 })

it('saves the solved settings in the study and the later changes in the browser', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const store = useProjectStore()
  await store.restoreStudy()
  await store.importBytes('beam.stl', beamStl(BOX, BOX_TRIANGLES))
  store.infill = 100
  setUp(store)
  storage.saveStudy.mockClear()
  await store.runSolve()
  await saved()
  const id = store.studyId!
  const before = state(store)
  const summary = db.records.get(id)!.summary
  expect(summary.safety).toBeGreaterThan(0)
  storage.saveStudy.mockClear()
  store.followCurvature = true
  store.infill = 50
  await saved()
  expect(store.saveStatus).toBe('saved')
  expect(db.edits.has(id)).toBe(true)
  expect(db.records.get(id)!.summary).toEqual(summary)
  vi.clearAllTimers()
  store.$dispose()

  setActivePinia(createPinia())
  const reopened = useProjectStore()
  await reopened.restoreStudy()
  expect([reopened.studyId, reopened.followCurvature, reopened.infill, reopened.outdated]).toEqual([
    id,
    true,
    50,
    true,
  ])
  expect(differences(reopened.result, before.result)).toEqual([])
  expect(reopened.volumeMesh).toBeNull()

  storage.saveStudy.mockClear()
  await reopened.restoreSolved()
  expect(differences(state(reopened), before)).toEqual([])
  await saved()
  expect(db.edits.has(id)).toBe(false)
  expect((await open(db.files.get(id)!)).followCurvature).toBe(false)
}, 300_000)

it('moves the old single record into the list, and keeps a record that cannot be opened', async () => {
  const store = await solved('beam.stl', beamStl(BOX, BOX_TRIANGLES), { infill: 100 })
  const before = state(store)
  const legacy = (await store.exportStudy())!
  for (const record of [
    new Uint8Array([1, 2, 3]),
    zip({
      ...unzip(legacy),
      'study.json': new TextEncoder().encode('{"formatVersion":"0.1.0"}'),
    }),
  ]) {
    db.legacy = record
    setActivePinia(createPinia())
    const broken = useProjectStore()
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    await broken.restoreStudy()
    expect(db.legacy).toBe(record)
    expect(db.records.size).toBe(0)
    expect(broken.part).toBeNull()
    expect(broken.error).toBe('')
    expect(logged).toHaveBeenCalledWith('The saved study cannot be opened', expect.any(Error))
    logged.mockRestore()
  }

  db.legacy = legacy
  setActivePinia(createPinia())
  const restored = useProjectStore()
  await restored.restoreStudy()
  expect(restored.error).toBe('')
  expect(differences(state(restored), before)).toEqual([])
  expect(db.legacy).toBeUndefined()
  expect(db.open).toBe(restored.studyId)
  expect(restored.studies).toEqual([db.records.get(restored.studyId!)])
  expect(restored.studies[0]).toMatchObject({ name: 'beam', summary: { failed: false } })
  expect(restored.studies[0]!.summary.safety).toBeGreaterThan(0)
}, 300_000)

it('makes a study for each new part, saves to the open study only and opens the last study after a reload', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const store = useProjectStore()
  await store.restoreStudy()
  await store.importBytes('beam.stl', beamStl(BOX, BOX_TRIANGLES))
  await saved()
  const first = store.studyId!
  const beam = db.files.get(first)
  storage.saveStudy.mockClear()
  await store.importBytes('groove.stl', beamStl(GROOVE, GROOVE_TRIANGLES))
  await saved()
  const second = store.studyId!
  expect(second).not.toBe(first)
  expect(store.studies.map((study) => study.name)).toEqual(['groove', 'beam'])

  storage.saveStudy.mockClear()
  store.infill = 50
  await saved()
  expect(storage.saveStudy.mock.calls.map(([record]) => record.id)).toEqual([second])
  expect(db.files.get(first)).toBe(beam)
  expect((await open(db.files.get(second)!)).infill).toBe(50)

  const date = db.records.get(first)!.date
  storage.saveStudy.mockClear()
  await store.openStudy(first)
  await saved()
  expect([store.studyId, db.open, store.part!.name]).toEqual([first, first, 'beam.stl'])
  expect(db.records.get(first)!.date).toBe(date)
  expect(store.studies.map((study) => study.name)).toEqual(['beam', 'groove'])

  setActivePinia(createPinia())
  const reloaded = useProjectStore()
  await reloaded.restoreStudy()
  expect([reloaded.studyId, reloaded.part!.name]).toEqual([first, 'beam.stl'])
  expect(reloaded.studies).toHaveLength(2)
}, 300_000)

it('duplicates, renames and deletes studies, and closes the open study at its delete', async () => {
  const store = useProjectStore()
  await store.restoreStudy()
  await store.importBytes('beam.stl', beamStl(BOX, BOX_TRIANGLES))
  await saved()
  const id = store.studyId!

  await store.duplicateStudy(id)
  const copy = store.studies[0]!
  expect(copy).toMatchObject({ name: 'beam copy', summary: db.records.get(id)!.summary })
  expect(copy.id).not.toBe(id)
  expect(db.files.get(copy.id)).toBe(db.files.get(id))
  expect(store.studyId).toBe(id)

  await store.renameStudy(copy.id, '  bracket ')
  await store.renameStudy(copy.id, ' ')
  expect([store.studies[0]!.name, db.records.get(copy.id)!.name]).toEqual(['bracket', 'bracket'])

  await store.deleteStudy(copy.id)
  expect(db.records.has(copy.id) || db.files.has(copy.id)).toBe(false)
  expect([store.studyId, store.part!.name]).toEqual([id, 'beam.stl'])

  await store.deleteStudy(id)
  expect([store.studyId, store.part, db.open, store.studies, db.records.size]).toEqual([
    null,
    null,
    null,
    [],
    0,
  ])
}, 300_000)

it('saves 1 s after the last change, and not while a solve runs', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const store = useProjectStore()
  await store.restoreStudy()
  await store.importBytes('beam.stl', beamStl(BOX, BOX_TRIANGLES))
  expect((await open(await saved())).part!.name).toBe('beam.stl')

  storage.saveStudy.mockClear()
  store.infill = 50
  await vi.advanceTimersByTimeAsync(900)
  store.walls = 4
  await vi.advanceTimersByTimeAsync(900)
  expect(vi.getTimerCount()).toBe(1)
  expect(storage.saveStudy).not.toHaveBeenCalled()
  const settings = await open(await saved())
  expect([settings.infill, settings.walls]).toEqual([50, 4])
  expect(storage.saveStudy).toHaveBeenCalledOnce()

  storage.saveStudy.mockClear()
  setUp(store)
  let release!: () => void
  const gate = new Promise<void>((resolve) => (release = resolve))
  const solve = mocked.solvePart.getMockImplementation()!
  mocked.solvePart.mockImplementationOnce(async (...args) => (await gate, solve(...args)))
  const solving = store.runSolve()
  await vi.advanceTimersByTimeAsync(2000)
  expect(store.solve.running).toBe(true)
  expect(storage.saveStudy).not.toHaveBeenCalled()
  release()
  await solving
  const result = await open(await saved())
  expect(result.step).toBe(4)
  expect(result.result).not.toBeNull()
}, 300_000)

it('shows the save status, and retries a failed save after 1 s, 2 s, then 1 s after a success', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const error = vi.spyOn(console, 'error').mockImplementation(() => {})
  const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
  URL.createObjectURL = () => 'blob:study'
  URL.revokeObjectURL = () => {}
  Object.defineProperty(navigator, 'storage', {
    configurable: true,
    value: { estimate: async () => ({ usage: 1_500_000, quota: 2e9 }) },
  })
  const store = useProjectStore()
  expect(store.saveStatus).toBe('idle')
  await store.restoreStudy()
  await store.importBytes('beam.stl', beamStl(BOX, BOX_TRIANGLES))
  await saved()
  await vi.waitUntil(() => store.saveStatus === 'saved')
  expect(store.savedSize).toBe(db.files.get(store.studyId!)!.length)

  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp(SaveStatus).use(getActivePinia()!)
  app.mount(host)
  const button = host.querySelector('button')!
  const info = document.getElementById(button.getAttribute('aria-describedby')!)!
  expect(host.querySelector('[role="status"]')!.textContent!.trim()).toBe('Saved')

  const full = new DOMException('The quota is full.', 'QuotaExceededError')
  const calls = () => storage.saveStudy.mock.calls.length
  /** Checks that the next try comes `seconds` after the failure, and waits for its result. */
  async function retry(seconds: number, expected: 'failed' | 'saved') {
    const before = calls()
    await vi.advanceTimersByTimeAsync(seconds * 1000 - 1)
    expect(calls()).toBe(before)
    await vi.advanceTimersByTimeAsync(1)
    await vi.waitUntil(() => calls() > before)
    await vi.waitUntil(
      () => store.saveStatus === expected && (expected === 'saved' || store.retryAt > 0),
      {
        timeout: 60_000,
      },
    )
  }

  storage.saveStudy.mockRejectedValueOnce(full).mockRejectedValueOnce(full)
  store.infill = 50
  await nextTick()
  expect([store.saveStatus, button.textContent!.trim()]).toEqual(['saving', 'Saving'])
  await vi.advanceTimersByTimeAsync(1000)
  await vi.waitUntil(() => store.saveStatus === 'failed', { timeout: 60_000 })
  await nextTick()
  expect([button.className, button.textContent!.trim()]).toEqual(['failed', 'Not saved'])

  button.focus()
  await vi.waitUntil(() => info.textContent!.includes('Browser storage'))
  expect(info.textContent).toContain('The quota is full.')
  expect(info.textContent).toContain('The next try is at')
  expect(info.textContent).toContain('1.5 MB of 2 GB')
  info.querySelector<HTMLButtonElement>('.download')!.click()
  await vi.waitUntil(() => click.mock.calls.length)
  expect((click.mock.contexts[0] as HTMLAnchorElement).download).toBe('beam.fea')

  await retry(1, 'failed')
  await retry(2, 'saved')
  expect((await open(db.files.get(store.studyId!)!)).infill).toBe(50)

  storage.saveStudy.mockRejectedValueOnce(full)
  store.walls = 4
  await vi.advanceTimersByTimeAsync(1000)
  await vi.waitUntil(() => error.mock.calls.length === 3, { timeout: 60_000 })
  await retry(1, 'saved')
  expect((await open(db.files.get(store.studyId!)!)).walls).toBe(4)
  app.unmount()
  host.remove()
}, 300_000)
