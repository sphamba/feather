import { defineStore } from 'pinia'
import { computed, markRaw, reactive, ref, watch } from 'vue'
import { loadStl, meshPart, type GeneratedMesh, type PartMesh } from '@/core'
import { bounds, faceAreas, faceSamples, type FaceSample } from '@/mesh'
import { checkRigidBody } from '@/rigid'

export const STEPS = ['Part', 'Material & print', 'Supports & loads', 'Check & solve', 'Results']

export const UNITS = { mm: 1, cm: 10, m: 1000, inch: 25.4 }
export type Unit = keyof typeof UNITS

export const FILAMENTS = [
  { id: 'PLA', color: '#2f9e8f', note: 'Stiff and easy to print. It gets soft above 55 °C.' },
  { id: 'PETG', color: '#5aa9e6', note: 'Tougher than PLA. Good layer adhesion.' },
  { id: 'ABS', color: '#e0e3e6', note: 'Resists heat up to 90 °C. Can warp during the print.' },
  { id: 'Nylon', color: '#efe6cf', note: 'Tough and flexible. Absorbs water from the air.' },
  { id: 'PC', color: '#cfe3f2', note: 'Very strong and resists heat. Difficult to print.' },
  { id: 'TPU', color: '#f05d8a', note: 'Rubber-like. Bends a lot before it breaks.' },
]
export const DIRECTIONS = ['+Z', '−Z', '+X', '−X', '+Y', '−Y']
export const PATTERNS = ['Gyroid', 'Grid', 'Cubic', 'Triangles', 'Lines']
export const SUPPORT_KINDS = { fixed: 'Fixed', rests: 'Rests on' }
export const LOAD_KINDS = {
  force: { label: 'Force', unit: 'N', value: 10 },
  pressure: { label: 'Pressure', unit: 'kPa', value: 100 },
}
export const ACCURACIES = { quick: 'Quick', normal: 'Normal', accurate: 'Accurate' }

export type SupportKind = keyof typeof SUPPORT_KINDS
export type LoadKind = keyof typeof LOAD_KINDS
export type Accuracy = keyof typeof ACCURACIES
export interface SupportTarget {
  type: 'face' | 'edge' | 'vertex'
  ids: number[]
}
export interface Support {
  id: number
  kind: SupportKind
  target: SupportTarget
}
export type Load = {
  id: number
  value: number
  faceIds: number[]
} & (
  | { kind: 'pressure'; unit: 'kPa' | 'MPa'; sense: 'push' | 'pull' }
  | { kind: 'force'; unit: 'N' | 'kg'; direction: [number, number, number] }
)
export interface Result {
  safetyFactor: number
  maxBend: number
  maxVonMises: number
  weakest: string
  cause: string
}

export function loadResultant(
  load: Load,
  mesh: PartMesh | null,
  axes: number[],
  unit: Unit,
): [number, number, number] {
  if (load.kind === 'force') {
    const magnitude = Math.hypot(...load.direction)
    if (magnitude === 0) return [0, 0, 0]
    const force = load.value * (load.unit === 'kg' ? 9.81 : 1)
    return load.direction.map((n) => (n / magnitude) * force) as [number, number, number]
  }

  const vector: [number, number, number] = [0, 0, 0]
  if (mesh) {
    const areas = faceAreas(mesh)
    const pressure =
      load.value *
      (load.unit === 'kPa' ? 0.001 : 1) *
      (load.sense === 'push' ? -1 : 1) *
      UNITS[unit] ** 2
    for (const id of load.faceIds) {
      const face = areas[id]
      if (!face) continue
      for (let i = 0; i < 3; i++) vector[i] = vector[i]! + face.vector[i]! * pressure
    }
  }
  return axes.map((i) => vector[i]!) as [number, number, number]
}

export function usageToPart(
  direction: [number, number, number],
  axes: number[],
): [number, number, number] {
  const vector: [number, number, number] = [0, 0, 0]
  for (let usageAxis = 0; usageAxis < 3; usageAxis++)
    vector[axes[usageAxis]!] = direction[usageAxis]!
  return vector
}

export function loadArrows(
  loads: Load[],
  mesh: PartMesh,
  axes: number[],
  unit: Unit,
  radius: number,
): Float32Array {
  const samples = faceSamples(mesh)
  const areas = faceAreas(mesh)
  const raw: { sample: FaceSample; direction: [number, number, number]; magnitude: number }[] = []
  for (const load of loads) {
    const faceIds = new Set(load.faceIds)
    const selected = samples.filter((sample) => faceIds.has(sample.faceId))
    const area = [...faceIds].reduce((sum, id) => sum + (areas[id]?.area ?? 0), 0)
    if (load.kind === 'force') {
      const direction = usageToPart(load.direction, axes)
      const magnitude = Math.hypot(...direction)
      if (!Number.isFinite(magnitude) || magnitude === 0 || area === 0) continue
      const force = load.value * (load.unit === 'kg' ? 9.81 : 1)
      for (const sample of selected)
        raw.push({
          sample,
          direction: direction.map((n) => n / magnitude) as [number, number, number],
          magnitude: Math.abs(force / area),
        })
    } else {
      const pressure = load.value * (load.unit === 'kPa' ? 0.001 : 1) * UNITS[unit] ** 2
      for (const sample of selected)
        raw.push({
          sample,
          direction: sample.normal.map((n) => (load.sense === 'push' ? -n : n)) as [
            number,
            number,
            number,
          ],
          magnitude: Math.abs(pressure),
        })
    }
  }

  const max = raw.reduce(
    (peak, arrow) => (Number.isFinite(arrow.magnitude) ? Math.max(peak, arrow.magnitude) : peak),
    0,
  )
  if (max === 0) return new Float32Array()
  const arrows = new Float32Array(raw.length * 6)
  for (const [i, { sample, direction, magnitude }] of raw.entries()) {
    if (!Number.isFinite(magnitude) || magnitude <= 0) continue
    const length = (radius * 0.4 * magnitude) / max
    const inward = direction.reduce((dot, n, axis) => dot + n * sample.normal[axis]!, 0) < 0
    for (let axis = 0; axis < 3; axis++) {
      const surface = sample.position[axis]! + sample.normal[axis]! * length * 0.01
      const tail = inward ? surface - direction[axis]! * length : surface
      arrows[i * 6 + axis] = tail
      arrows[i * 6 + 3 + axis] = inward ? surface : tail + direction[axis]! * length
    }
  }
  return arrows
}

export const fmt = (n: number) => n.toLocaleString('en', { maximumFractionDigits: 1 })
export const plural = (n: number, word: string) =>
  `${n} ${n === 1 ? word : word === 'vertex' ? 'vertices' : `${word}s`}`

export function validateSupportOrLoad(item: Support | Load): string {
  if ('target' in item) {
    const { kind, target } = item
    if (target.ids.length === 0) return 'Select at least one entity.'
    if (kind === 'rests' && (target.type !== 'face' || target.ids.length !== 1))
      return 'Select exactly one face.'
    return ''
  }
  if (item.faceIds.length === 0) return 'Select at least one face.'
  if (!Number.isFinite(item.value) || item.value <= 0) return 'Enter a value greater than zero.'
  if (
    item.kind === 'force' &&
    (!item.direction.every(Number.isFinite) || !item.direction.some((n) => n !== 0))
  )
    return 'Set a force direction that is not zero.'
  return ''
}

export const useProjectStore = defineStore('project', () => {
  const step = ref(0)

  const part = ref<{ name: string; triangles: number; size: number[]; mesh: PartMesh } | null>(null)
  const error = ref('')
  const unit = ref<Unit>('mm')
  const axes = ref([0, 1, 2])

  const filament = ref('PLA')
  const direction = ref('+Z')
  const infill = ref(20)
  const pattern = ref('Gyroid')
  const walls = ref(3)
  const lineWidth = ref(0.4)

  const supports = ref<Support[]>([])
  const loads = ref<Load[]>([])
  const selection = ref<SupportTarget>({ type: 'face', ids: [] })
  const selfWeight = ref(false)
  let nextId = 1
  let importId = 0
  let meshId = 0

  const accuracy = ref<Accuracy>('normal')
  const volumeMesh = ref<GeneratedMesh | null>(null)
  const meshing = ref(false)
  const meshStage = ref('')
  const meshPass = ref(0)
  const meshError = ref('')
  const showMeshLines = ref(true)
  const meshWarnings = computed(() => volumeMesh.value?.warnings ?? [])
  const solve = reactive({ running: false, progress: 0, stage: '' })
  const result = ref<Result | null>(null)
  const field = ref<'weak' | 'bend'>('weak')
  const scale = ref(5)

  const sizeMm = computed(
    () => part.value && axes.value.map((i) => part.value!.size[i]! * UNITS[unit.value]),
  )
  const wallThickness = computed(() => walls.value * lineWidth.value)
  const verdict = computed(() => {
    const sf = result.value?.safetyFactor
    return sf === undefined
      ? ''
      : sf >= 1.5
        ? 'Strong enough'
        : sf >= 1
          ? 'Near the limit'
          : 'Will break'
  })
  const loadText = (l: Load) => `${LOAD_KINDS[l.kind].label}, ${fmt(l.value)} ${l.unit}`
  const resultant = (load: Load) =>
    loadResultant(load, part.value?.mesh ?? null, axes.value, unit.value)
  const totalLoad = computed<[number, number, number]>(() => {
    const total: [number, number, number] = [0, 0, 0]
    for (const load of loads.value) {
      const force = resultant(load)
      for (let i = 0; i < 3; i++) total[i] = total[i]! + force[i]!
    }
    return total
  })

  const checks = computed(() => {
    const size = sizeMm.value ?? []
    return [
      {
        ok: size.length > 0 && Math.min(...size) >= 1 && Math.max(...size) <= 2000,
        text: 'The size is between 1 mm and 2 m.',
      },
    ]
  })
  const supportChecks = computed(() => {
    const itemChecks = [...supports.value, ...loads.value].map((item) => {
      const problem = validateSupportOrLoad(item)
      const name =
        'target' in item
          ? `${SUPPORT_KINDS[item.kind]} support`
          : `${LOAD_KINDS[item.kind].label} load`
      return { ok: !problem, text: problem ? `${name}: ${problem}` : `${name} is valid.` }
    })
    const rigid = part.value ? checkRigidBody(part.value.mesh, supports.value, axes.value) : null
    const fixedFaces = new Set(
      supports.value
        .filter((support) => support.kind === 'fixed' && support.target.type === 'face')
        .flatMap((support) => support.target.ids),
    )
    const loadOnFixedFace = loads.value.some((load) =>
      load.faceIds.some((id) => fixedFaces.has(id)),
    )
    return [
      { ok: supports.value.length > 0, text: 'The part is held.' },
      { ok: loads.value.length > 0 || selfWeight.value, text: 'At least one load is set.' },
      {
        ok: rigid?.held ?? false,
        text: rigid?.message ?? 'Add supports to prevent all rigid-body motions.',
      },
      {
        ok: !loadOnFixedFace,
        text: loadOnFixedFace ? 'A load is on a fixed face.' : 'No load is on a fixed face.',
      },
      ...itemChecks,
    ]
  })
  const canSolve = computed(
    () =>
      !!part.value &&
      checks.value.every((check) => check.ok) &&
      supportChecks.value.every((check) => check.ok),
  )
  const canGo = (i: number) =>
    i === 0 ||
    (!!part.value &&
      (i < 3 || supportChecks.value.every((check) => check.ok)) &&
      (i < 4 || !!result.value))

  const summaries = computed(() => [
    part.value ? `${part.value.name}, ${sizeMm.value!.map(fmt).join(' × ')} mm` : '',
    `${filament.value}, ${infill.value} % ${pattern.value.toLowerCase()}, ${fmt(wallThickness.value)} mm walls`,
    `${plural(supports.value.length, 'support')}, ${plural(loads.value.length, 'load')}`,
    `${ACCURACIES[accuracy.value]} accuracy`,
    verdict.value,
  ])
  const details = computed<[string, string][][]>(() => [
    part.value
      ? [
          ['File', part.value.name],
          ['Triangles', fmt(part.value.triangles)],
          ['Size', `${sizeMm.value!.map(fmt).join(' × ')} mm`],
        ]
      : [],
    [
      ['Filament', filament.value],
      ['Print direction', direction.value],
      ['Infill', `${infill.value} %, ${pattern.value.toLowerCase()}`],
      ['Walls', `${walls.value} × ${fmt(lineWidth.value)} mm = ${fmt(wallThickness.value)} mm`],
    ],
    [
      ['Supports', supports.value.map((s) => SUPPORT_KINDS[s.kind]).join(', ') || 'None'],
      ['Loads', loads.value.map(loadText).join('; ') || 'None'],
      ['Self-weight', selfWeight.value ? 'On' : 'Off'],
    ],
    [['Accuracy', ACCURACIES[accuracy.value]]],
    [],
  ])

  function clearVolumeMesh() {
    meshId++
    volumeMesh.value = null
    meshing.value = false
    meshStage.value = ''
    meshPass.value = 0
    meshError.value = ''
  }

  async function generateMesh() {
    if (!part.value || meshing.value) return
    const id = ++meshId
    volumeMesh.value = null
    meshError.value = ''
    meshStage.value = ''
    meshPass.value = 0
    meshing.value = true
    try {
      const mesh = await meshPart((stage, pass) => {
        if (id !== meshId) return
        meshStage.value = stage
        meshPass.value = pass
      })
      if (id !== meshId) return
      volumeMesh.value = markRaw(mesh)
    } catch (e) {
      if (id === meshId)
        meshError.value = `The mesh cannot be made: ${e instanceof Error ? e.message : e}.`
    } finally {
      if (id === meshId) meshing.value = false
    }
  }

  async function importBytes(name: string, bytes: Uint8Array) {
    const id = ++importId
    try {
      const mesh = await loadStl(bytes)
      if (id !== importId) return
      const [lo, hi] = bounds(mesh.positions)
      const size = hi.map((h, i) => h - lo[i]!)
      part.value = { name, triangles: mesh.indices.length / 3, size, mesh: markRaw(mesh) }
      clearVolumeMesh()
      supports.value = []
      loads.value = []
      selection.value = { type: 'face', ids: [] }
      axes.value = [0, 1, 2]
      error.value = ''
    } catch (e) {
      if (id === importId)
        error.value = `This file cannot be read: ${e instanceof Error ? e.message : e}.`
    }
  }
  const importFile = async (file: File) =>
    importBytes(file.name, new Uint8Array(await file.arrayBuffer()))

  function turn(axis: 0 | 1 | 2) {
    const [i, j] = [0, 1, 2].filter((k) => k !== axis) as [number, number]
    const a = [...axes.value]
    ;[a[i], a[j]] = [a[j]!, a[i]!]
    axes.value = a
  }

  function select(target: { type: SupportTarget['type']; id: number } | null, toggle = false) {
    if (target === null) {
      selection.value = { ...selection.value, ids: [] }
      return
    }
    const selected = selection.value.type === target.type ? selection.value.ids : []
    const ids = toggle
      ? selected.includes(target.id)
        ? selected.filter((id) => id !== target.id)
        : [...selected, target.id]
      : [target.id]
    selection.value = { type: target.type, ids }
  }
  function addSupport(kind: SupportKind, target: SupportTarget) {
    supports.value.push({ id: nextId++, kind, target })
  }
  function addLoad(kind: LoadKind, faceIds: number[]) {
    const base = { id: nextId, faceIds }
    const load: Load =
      kind === 'pressure'
        ? { ...base, kind, value: LOAD_KINDS.pressure.value, unit: 'kPa', sense: 'push' }
        : { ...base, kind, value: LOAD_KINDS.force.value, unit: 'N', direction: [0, 0, -1] }
    nextId++
    loads.value.push(load)
  }
  const removeSupport = (id: number) => (supports.value = supports.value.filter((s) => s.id !== id))
  const removeLoad = (id: number) => (loads.value = loads.value.filter((l) => l.id !== id))
  function updateSupport(id: number, update: Partial<Omit<Support, 'id'>>) {
    const support = supports.value.find((s) => s.id === id)
    if (support) Object.assign(support, update)
  }
  function updateLoad(id: number, update: Partial<Load>) {
    const load = loads.value.find((l) => l.id === id)
    if (load) Object.assign(load, update, { id })
  }

  // Placeholder solve with fixed results. Replace with the WebAssembly solver in a Web Worker.
  function runSolve() {
    const stages = ['Making the mesh', 'Load step 1 of 8', 'Load step 4 of 8', 'Load step 8 of 8']
    Object.assign(solve, { running: true, progress: 0, stage: stages[0] })
    let i = 0
    const timer = setInterval(() => {
      i++
      Object.assign(solve, { progress: i / stages.length, stage: stages[i] ?? 'Done' })
      if (i < stages.length) return
      clearInterval(timer)
      solve.running = false
      result.value = {
        safetyFactor: 1.2,
        maxBend: 0.9,
        maxVonMises: 24.1,
        weakest: 'Inner corner',
        cause: 'Layer adhesion',
      }
      step.value = 4
    }, 400)
  }

  watch(supportChecks, (current) => {
    if (step.value > 2 && current.some((check) => !check.ok)) step.value = 2
  })

  watch(
    [
      part,
      unit,
      axes,
      filament,
      direction,
      infill,
      pattern,
      walls,
      lineWidth,
      supports,
      loads,
      selfWeight,
      accuracy,
    ],
    () => (result.value = null),
    {
      deep: true,
    },
  )

  return {
    step,
    part,
    error,
    unit,
    axes,
    filament,
    direction,
    infill,
    pattern,
    walls,
    lineWidth,
    supports,
    loads,
    selection,
    selfWeight,
    accuracy,
    volumeMesh,
    meshing,
    meshStage,
    meshPass,
    meshError,
    showMeshLines,
    meshWarnings,
    solve,
    result,
    field,
    scale,
    sizeMm,
    wallThickness,
    verdict,
    checks,
    supportChecks,
    canSolve,
    canGo,
    summaries,
    details,
    loadText,
    resultant,
    totalLoad,
    importBytes,
    importFile,
    generateMesh,
    turn,
    select,
    addSupport,
    addLoad,
    removeSupport,
    removeLoad,
    updateSupport,
    updateLoad,
    runSolve,
  }
})
