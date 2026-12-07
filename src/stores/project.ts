import { defineStore } from 'pinia'
import { computed, markRaw, onScopeDispose, reactive, ref, toRaw, watch } from 'vue'
import {
  createCore,
  type BucklingData,
  type GeneratedMesh,
  type MeshConstraints,
  type PartMesh,
  type SolveInput,
} from '@/core'
import { bounds, faceAreas, meanNormal, storedMesh, surfaceVolume } from '@/mesh'
import {
  identityRotation,
  multiply,
  partToUsage,
  rotationBetween,
  turnRotation,
  usageBounds,
  usageToPart,
  type Rotation,
} from '@/orientation'
import { checkRigidBody } from '@/rigid'
import { localizedLoadRegion, rayHit, regionSamples, surfaceNormal } from '@/viewer/load-region'
import { askConfirm } from '@/dialog'
import { FORMAT_VERSION, readStudy, restoreResult, writeStudy, type OpenedStudy } from '@/study'
import { download } from '@/files'
import {
  listStudies,
  loadLegacyStudy,
  loadStudy,
  openStudyId,
  removeStudy,
  saveStudy,
  setOpenStudyId,
  type StudyRecord,
  type StudySummary,
} from '@/storage'
import type { ResultField } from '@/viewer/result'

export { usageToPart } from '@/orientation'

export const STEPS = ['Part', 'Material & print', 'Supports & loads', 'Solve', 'Results']

export type SliceAxis = 'x' | 'y' | 'z'
export const UNITS = { mm: 1, cm: 10, m: 1000, inch: 25.4 }
export type Unit = keyof typeof UNITS

export interface MaterialValues {
  E: number
  nu: number
  /** Young's modulus across the layers. */
  Ez: number
  /** Poisson's ratio nu_zx: the contraction in the layer plane for a load across the layers. */
  nuZ: number
  /** Shear modulus of the planes that contain the print direction. */
  Gxz: number
  density: number
  yield: number
  hardening: number
  strengthXY: number
  strengthZ: number
  shearZ: number
  infillExponent: number
  infillModulusExponent: number
}
export type MaterialKey = keyof MaterialValues

export const INFILL_EXPONENT = 1.89
export const INFILL_MODULUS_EXPONENT = 1.37
// crypto.randomUUID exists only in secure contexts (HTTPS or localhost), not on a LAN address over HTTP.
const newId = () =>
  Array.from(crypto.getRandomValues(new Uint32Array(4)), (n) =>
    n.toString(16).padStart(8, '0'),
  ).join('')
const valuesOf = (
  value: Omit<MaterialValues, 'infillExponent' | 'infillModulusExponent'>,
): MaterialValues => ({
  ...value,
  infillExponent: INFILL_EXPONENT,
  infillModulusExponent: INFILL_MODULUS_EXPONENT,
})

/** Study files without `shearZ` get the preset value, else the lowest published ratio to `strengthZ`. */
export const storedMaterial = (
  preset: string,
  values: Omit<MaterialValues, 'shearZ'> & { shearZ?: number },
): MaterialValues => ({
  ...values,
  shearZ:
    values.shearZ ??
    FILAMENTS.find((item) => item.id === preset)?.shearZ ??
    0.64 * values.strengthZ,
})

export const FILAMENTS = [
  {
    id: 'PLA',
    color: '#2f9e8f',
    note: 'Stiff and easy to print. It gets soft above 55 °C.',
    E: 2900,
    nu: 0.36,
    Ez: 2500,
    nuZ: 0.36,
    Gxz: 920,
    density: 1240,
    yield: 45,
    hardening: 20,
    plasticitySource: 'docs/reference/materials/pla.md section 6',
    strengthXY: 45,
    strengthZ: 26,
    shearZ: 14,
    source: 'docs/reference/materials/pla.md section 6',
  },
  {
    id: 'PETG',
    color: '#5aa9e6',
    note: 'Tougher than PLA. Good layer adhesion.',
    E: 1600,
    nu: 0.38,
    Ez: 1400,
    nuZ: 0.38,
    Gxz: 500,
    density: 1270,
    yield: 35,
    hardening: 20,
    plasticitySource: 'docs/reference/materials/petg.md section 6',
    strengthXY: 38,
    strengthZ: 25,
    shearZ: 14,
    source: 'docs/reference/materials/petg.md section 6',
  },
  {
    id: 'ABS',
    color: '#e0e3e6',
    note: 'Resists heat up to 90 °C. Can warp during the print.',
    E: 1900,
    nu: 0.35,
    Ez: 1600,
    nuZ: 0.32,
    Gxz: 600,
    density: 1040,
    yield: 29,
    hardening: 50,
    plasticitySource: 'docs/reference/materials/abs.md section 6',
    strengthXY: 31,
    strengthZ: 21,
    shearZ: 18,
    source: 'docs/reference/materials/abs.md section 6',
  },
  {
    id: 'Nylon',
    color: '#efe6cf',
    note: 'Tough and flexible. Absorbs water from the air.',
    E: 1200,
    nu: 0.4,
    Ez: 950,
    nuZ: 0.4,
    Gxz: 340,
    density: 1040,
    yield: 40,
    hardening: 150,
    plasticitySource: 'docs/reference/materials/nylon.md section 6',
    strengthXY: 42,
    strengthZ: 22,
    shearZ: 13,
    source: 'docs/reference/materials/nylon.md section 6',
  },
  {
    id: 'PC',
    color: '#cfe3f2',
    note: 'Very strong and resists heat. Difficult to print.',
    E: 2000,
    nu: 0.37,
    Ez: 1600,
    nuZ: 0.33,
    Gxz: 600,
    density: 1200,
    yield: 45,
    hardening: 200,
    plasticitySource: 'docs/reference/materials/pc.md section 6',
    strengthXY: 52,
    strengthZ: 30,
    shearZ: 16,
    source: 'docs/reference/materials/pc.md section 6',
  },
  {
    id: 'TPU',
    color: '#f05d8a',
    note: 'Rubber-like. Deforms a lot before it breaks.',
    E: 30,
    nu: 0.49,
    Ez: 24,
    nuZ: 0.39,
    Gxz: 10,
    density: 1220,
    yield: 6.75,
    hardening: 5,
    plasticitySource: 'docs/reference/materials/tpu.md section 6, low-strain approximation',
    strengthXY: 25,
    strengthZ: 9,
    shearZ: 5,
    source: 'docs/reference/materials/tpu.md section 6',
  },
]
export const SUPPORT_KINDS = {
  fixed: 'Fixed',
  rests: 'Resting',
  lift: 'Resting (can lift)',
  contact: 'Contact',
}
export const LOAD_KINDS = {
  force: { label: 'Force', unit: 'N', value: 10 },
  pressure: { label: 'Pressure', unit: 'kPa', value: 100 },
}

const MESH_STAGES = [
  'size field',
  'feature nodes',
  'surface remeshing',
  'boundary recovery',
  'refinement',
  'quality',
  'feature separation',
  'tags and checks',
]
const MAX_MESH_PASSES = 1

function meshFraction(stage: string, pass: number) {
  const index = MESH_STAGES.indexOf(stage.toLowerCase())
  if (index < 0) return 0
  return Math.min(
    1,
    (index + Math.max(0, Math.min(pass, MAX_MESH_PASSES))) /
      (MESH_STAGES.length - 1 + MAX_MESH_PASSES),
  )
}

export type SupportKind = keyof typeof SUPPORT_KINDS
export type LoadKind = keyof typeof LOAD_KINDS
export interface SupportTarget {
  type: 'face' | 'edge' | 'vertex'
  ids: number[]
}
export interface PickHit {
  point: number[] | null
  screen: [number, number]
}
export interface PickState {
  point: number[] | null
  screen: [number, number] | null
  choice: 'support' | 'load' | null
  addMore: boolean
  /** Clicks pick the side B faces of the open contact. */
  sideB?: boolean
}
export interface Support {
  id: number
  kind: SupportKind
  target: SupportTarget
  radius?: number
  /** Side B faces of a contact pair. */
  bFaces?: number[]
}
export type Load = {
  id: number
  target: SupportTarget
} & (
  | {
      kind: 'pressure'
      value: number
      unit: 'kPa' | 'MPa'
      sense: 'push' | 'pull'
    }
  | {
      kind: 'force'
      unit: 'N' | 'kg'
      vector: [number, number, number]
      radius?: number
    }
)
export interface ResultFields {
  displacement: Float32Array
  deformation: Float32Array
  stress: Float32Array
  stressUsage?: Float32Array
  safetyFactor: Float32Array
  plasticStrain?: Float32Array
  permanentDisplacement?: Float32Array
}
export interface StudyEntry {
  elements: number
  nodes: number
  stress: number
  safetyFactor: number
  at: [number, number, number]
  moved?: boolean
}

export interface Result {
  mesh: GeneratedMesh
  stressComponents: Float32Array
  coreStressComponents?: Float32Array
  wallStressUsage?: Float32Array
  coreStressUsage?: Float32Array
  nodeRegions: Uint8Array
  nodePositions: Float32Array
  volumeDisplacement: Float32Array
  volumePermanentDisplacement?: Float32Array
  surfaceNodes: Uint32Array
  fi: Float32Array
  wallFI: Float32Array
  coreFI: Float32Array
  cause: Uint8Array
  detail: Uint8Array
  minSafetyFactor: number
  minSafetyFactorAt: [number, number, number]
  minSafetyFactorNode: number
  minSafetyStress: number
  weakestCause: 'material' | 'layers' | 'infill'
  maxDeformation: number
  maxDeformationAt: [number, number, number]
  maxDeformationNode: number
  maxVonMises: number
  maxVonMisesAt: [number, number, number]
  loadFraction: number
  note?: string
  warnings: string[]
  maxStrain: number
  maxPlasticStrain: number
  openFaces: Uint32Array
  volumePlasticStrain?: Float32Array
  deformationGradients?: Float32Array
  coreDeformationGradients?: Float32Array
  fields: ResultFields
}

export type StressResult = Omit<
  Result,
  | 'fi'
  | 'wallFI'
  | 'coreFI'
  | 'cause'
  | 'detail'
  | 'minSafetyFactor'
  | 'minSafetyFactorAt'
  | 'minSafetyFactorNode'
  | 'minSafetyStress'
  | 'weakestCause'
  | 'fields'
> & { fields: Omit<ResultFields, 'safetyFactor'> }

export function loadResultant(
  load: Load,
  mesh: PartMesh | null,
  rotation: Rotation,
  unit: Unit,
): [number, number, number] {
  if (load.kind === 'force')
    return usageToPart(
      load.vector.map((value) => value * (load.unit === 'kg' ? 9.81 : 1)) as [
        number,
        number,
        number,
      ],
      rotation,
    )

  const vector: [number, number, number] = [0, 0, 0]
  if (mesh) {
    const areas = faceAreas(mesh)
    const pressure =
      load.value *
      (load.unit === 'kPa' ? 0.001 : 1) *
      (load.sense === 'push' ? -1 : 1) *
      UNITS[unit] ** 2
    for (const id of load.target.ids) {
      const face = areas[id]
      if (!face) continue
      for (let i = 0; i < 3; i++) vector[i] = vector[i]! + face.vector[i]! * pressure
    }
  }
  return vector
}

const FAILURE_TEXT = {
  material: [
    'material yields in tension',
    'material yields in compression',
    'material yields in shear',
  ],
  layers: ['layers pull apart', 'layers shear apart'],
  infill: ['infill fails in the core', 'infill fails at the walls'],
}
const CAUSES = ['material', 'layers', 'infill'] as const

/** The failure text of a cause and its detail, for example "layers pull apart". */
export const failureMode = (cause: Result['weakestCause'], detail: number) =>
  FAILURE_TEXT[cause][detail] ?? FAILURE_TEXT[cause][0]!

/**
 * 0 tension, 1 compression or 2 shear, from the largest and smallest principal stresses.
 * Shear when they have opposite signs and the smaller magnitude is at least half of the larger.
 */
export function stressState(
  xx: number,
  yy: number,
  zz: number,
  yz: number,
  zx: number,
  xy: number,
) {
  const mean = (xx + yy + zz) / 3
  const p = Math.sqrt(
    ((xx - mean) ** 2 + (yy - mean) ** 2 + (zz - mean) ** 2 + 2 * (xy ** 2 + yz ** 2 + zx ** 2)) /
      6,
  )
  let s1 = mean
  let s3 = mean
  if (p > 0) {
    const [a, b, c, d, e, f] = [
      (xx - mean) / p,
      (yy - mean) / p,
      (zz - mean) / p,
      xy / p,
      yz / p,
      zx / p,
    ]
    const r = (a * (b * c - e * e) - d * (d * c - e * f) + f * (d * e - b * f)) / 2
    const phi = Math.acos(Math.min(1, Math.max(-1, r))) / 3
    s1 = mean + 2 * p * Math.cos(phi)
    s3 = mean + 2 * p * Math.cos(phi + (2 * Math.PI) / 3)
  }
  if (s1 > 0 && s3 < 0 && Math.min(s1, -s3) >= 0.5 * Math.max(s1, -s3)) return 2
  return s1 >= -s3 ? 0 : 1
}

export function safetyVerdict(sf: number) {
  return sf >= 2 ? 'Strong enough' : sf >= 1 ? 'Near the limit' : 'Will break'
}

function nodeFailure(
  stress: Float32Array,
  node: number,
  d: [number, number, number],
  strengthXY: number,
  strengthZ: number,
  shearZ: number,
): [number, number, number, number] {
  const i = node * 6
  const [xx, yy, zz, yz, zx, xy] = [
    stress[i]!,
    stress[i + 1]!,
    stress[i + 2]!,
    stress[i + 3]!,
    stress[i + 4]!,
    stress[i + 5]!,
  ]
  const sd = [
    xx * d[0] + xy * d[1] + zx * d[2],
    xy * d[0] + yy * d[1] + yz * d[2],
    zx * d[0] + yz * d[1] + zz * d[2],
  ]
  const normal = d[0] * sd[0]! + d[1] * sd[1]! + d[2] * sd[2]!
  const shear = Math.hypot(...sd.map((value, axis) => value - normal * d[axis]!))
  const vm = Math.sqrt(
    0.5 * ((xx - yy) ** 2 + (yy - zz) ** 2 + (zz - xx) ** 2) + 3 * (yz ** 2 + zx ** 2 + xy ** 2),
  )
  const material = vm / strengthXY
  const pull = Math.max(normal, 0) / strengthZ
  const layers = Math.hypot(pull, shear / shearZ)
  return layers > material
    ? [layers, 1, vm, Number(shear / shearZ > pull)]
    : [material, 0, vm, stressState(xx, yy, zz, yz, zx, xy)]
}

export const infillStrength = (infill: number, exponent: number) =>
  Math.min(1, 1.32 * infill ** exponent)

export function updateSafety(
  result: StressResult,
  d: [number, number, number],
  strengthXY: number,
  strengthZ: number,
  shearZ: number,
  infill = 1,
  infillExponent = INFILL_EXPONENT,
): Result {
  const coreStrength = infillStrength(infill, infillExponent)
  const count = result.stressComponents.length / 6
  const regional = infill < 1 && result.coreStressComponents !== undefined
  const wallStressUsage = regional ? new Float32Array(count) : undefined
  const coreStressUsage = regional ? new Float32Array(count) : undefined
  const allFI = new Float32Array(count)
  const allWallFI = new Float32Array(count)
  const allCoreFI = new Float32Array(count)
  const allCause = new Uint8Array(count)
  const allDetail = new Uint8Array(count)
  let maxFI = 0
  let weakest = 0
  let weakestStress = 0
  for (let node = 0; node < count; node++) {
    const gradients = result.deformationGradients
    let nodeDirection = d
    if (gradients?.length === count * 9) {
      const offset = node * 9
      const mapped = [0, 1, 2].map((row) =>
        d.reduce((sum, value, column) => sum + gradients[offset + row * 3 + column]! * value, 0),
      )
      const length = Math.hypot(...mapped)
      if (length > 0)
        nodeDirection = mapped.map((value) => value / length) as [number, number, number]
    }
    const [solidFI, solidCause, vm, solidDetail] = nodeFailure(
      result.stressComponents,
      node,
      nodeDirection,
      strengthXY,
      strengthZ,
      shearZ,
    )
    const coreGradients = result.coreDeformationGradients
    let coreNodeDirection = nodeDirection
    if (coreGradients?.length === count * 9) {
      const offset = node * 9
      const mapped = [0, 1, 2].map((row) =>
        d.reduce(
          (sum, value, column) => sum + coreGradients[offset + row * 3 + column]! * value,
          0,
        ),
      )
      const length = Math.hypot(...mapped)
      if (length > 0)
        coreNodeDirection = mapped.map((value) => value / length) as [number, number, number]
    }
    const [coreFI, , coreVm] = nodeFailure(
      result.coreStressComponents ?? result.stressComponents,
      node,
      coreNodeDirection,
      strengthXY * coreStrength,
      strengthZ * coreStrength,
      shearZ * coreStrength,
    )
    const core = result.nodeRegions[node] === 1
    const wall = result.nodeRegions[node] === 0 && result.coreStressComponents !== undefined
    if (wallStressUsage && coreStressUsage) {
      wallStressUsage[node] = vm / strengthXY
      coreStressUsage[node] = coreVm / (strengthXY * coreStrength)
    }
    const infillFails = (core || wall) && coreFI > solidFI
    const fi = core ? coreFI : wall ? Math.max(solidFI, coreFI) : solidFI
    const cause = infillFails || core ? 2 : solidCause
    allFI[node] = fi
    allWallFI[node] = solidFI
    allCoreFI[node] = coreFI
    allCause[node] = cause
    allDetail[node] = cause === 2 ? Number(!core) : solidDetail
    if (fi > maxFI) {
      maxFI = fi
      weakest = node
      weakestStress = infillFails ? coreVm : vm
    }
  }
  const safetyFactor = new Float32Array(result.surfaceNodes.length)
  const stressUsage =
    wallStressUsage && coreStressUsage ? new Float32Array(result.surfaceNodes.length) : undefined
  result.surfaceNodes.forEach((node, index) => {
    safetyFactor[index] = allFI[node]!
    if (stressUsage && wallStressUsage && coreStressUsage)
      stressUsage[index] =
        result.nodeRegions[node] === 1 ? coreStressUsage[node]! : wallStressUsage[node]!
  })
  return {
    ...result,
    wallStressUsage,
    coreStressUsage,
    fi: allFI,
    wallFI: allWallFI,
    coreFI: allCoreFI,
    cause: allCause,
    detail: allDetail,
    fields: { ...result.fields, safetyFactor, stressUsage },
    minSafetyFactor: 1 / maxFI,
    minSafetyFactorAt: Array.from(result.nodePositions.subarray(weakest * 3, weakest * 3 + 3)) as [
      number,
      number,
      number,
    ],
    minSafetyFactorNode: weakest,
    minSafetyStress: weakestStress,
    weakestCause: CAUSES[allCause[weakest]!]!,
  }
}

export interface WeakPoint {
  node: number
  at: [number, number, number]
  safetyFactor: number
  text: string
}

/**
 * The `count` most critical separate regions: the node of the highest `FI`, then the next highest
 * `FI` farther than `spacing` from all the points before it.
 */
export function findWeakPoints(result: Result, count: number, spacing: number): WeakPoint[] {
  const positions = result.nodePositions
  const at = (node: number) =>
    Array.from(positions.subarray(node * 3, node * 3 + 3)) as [number, number, number]
  const kept: number[] = []
  const far = (node: number) =>
    kept.every(
      (other) =>
        Math.hypot(
          positions[node * 3]! - positions[other * 3]!,
          positions[node * 3 + 1]! - positions[other * 3 + 1]!,
          positions[node * 3 + 2]! - positions[other * 3 + 2]!,
        ) > spacing,
    )
  while (kept.length < count) {
    let best = -1
    for (let node = 0; node < result.fi.length; node++)
      if ((best < 0 || result.fi[node]! > result.fi[best]!) && far(node)) best = node
    if (best < 0) break
    kept.push(best)
  }
  return kept.map((node) => ({
    node,
    at: at(node),
    safetyFactor: 1 / result.fi[node]!,
    text: failureMode(CAUSES[result.cause[node]!]!, result.detail[node]!),
  }))
}

const ARROW_CAP = 16
const arrowSampleCache = new WeakMap<PartMesh, Map<string, ReturnType<typeof regionSamples>>>()

function targetSamples(
  { type, ids }: SupportTarget,
  radius: number | undefined,
  clip: boolean,
  mesh: PartMesh,
  spacing: number,
) {
  if (type !== 'face' && !(radius && Number.isFinite(radius)))
    return { samples: [], area: 0, normal: [0, 0, 0] }
  let cache = arrowSampleCache.get(mesh)
  if (!cache) arrowSampleCache.set(mesh, (cache = new Map()))
  const key = `${type}:${ids.join(',')}:${radius}:${clip}:${spacing}`
  const cached = cache.get(key)
  if (cached) return cached
  let triangles: number[]
  let region: { segments: Float32Array; radius: number } | undefined
  if (type === 'face') {
    const targetIds = new Set(ids)
    triangles = [...mesh.triangleFace.keys()].filter((t) => targetIds.has(mesh.triangleFace[t]!))
  } else {
    const { mask, segments } = localizedLoadRegion(mesh, { type, ids, radius: radius!, clip })
    triangles = [...mask.keys()].filter((t) => mask[t])
    region = { segments, radius: radius! }
  }
  const result = regionSamples(mesh, triangles, spacing, ARROW_CAP, region)
  cache.set(key, result)
  return result
}

export function loadArrows(
  loads: Load[],
  mesh: PartMesh,
  rotation: Rotation,
  unit: Unit,
  radius: number,
): Float32Array {
  const raw: {
    sample: { position: number[]; normal: number[] }
    direction: Vector
    magnitude: number
    inward: boolean
  }[] = []
  for (const load of loads) {
    const {
      samples: selected,
      area,
      normal,
    } = targetSamples(
      load.target,
      load.kind === 'force' && load.target.type !== 'face' ? load.radius : undefined,
      false,
      mesh,
      radius * 0.05,
    )
    if (load.kind === 'force') {
      const resultant = loadResultant(load, null, rotation, unit)
      const magnitude = Math.hypot(...resultant)
      if (!Number.isFinite(magnitude) || magnitude === 0 || area === 0) continue
      const direction = resultant.map((n) => n / magnitude) as Vector
      const inward = direction.reduce((dot, n, axis) => dot + n * normal[axis]!, 0) <= area * 0.1
      for (const sample of selected)
        raw.push({ sample, direction, magnitude: magnitude / area, inward })
    } else {
      const pressure = load.value * (load.unit === 'kPa' ? 0.001 : 1) * UNITS[unit] ** 2
      for (const sample of selected)
        raw.push({
          sample,
          direction: sample.normal.map((n) => (load.sense === 'push' ? -n : n)) as Vector,
          magnitude: Math.abs(pressure),
          inward: load.sense === 'push',
        })
    }
  }

  const max = raw.reduce(
    (peak, arrow) => (Number.isFinite(arrow.magnitude) ? Math.max(peak, arrow.magnitude) : peak),
    0,
  )
  if (max === 0) return new Float32Array()
  const arrows: number[] = []
  for (const { sample, direction, magnitude, inward } of raw) {
    if (!Number.isFinite(magnitude) || magnitude <= 0) continue
    const full = (radius * 0.4 * magnitude) / max
    const surface = sample.position.map((value, axis) => value + sample.normal[axis]! * full * 0.01)
    const free = direction.map((n) => (inward ? -n : n))
    const hit = rayHit(mesh.positions, mesh.indices, surface, free)
    const length = Math.min(
      full,
      hit ? Math.hypot(...hit.map((value, axis) => value - surface[axis]!)) * 0.9 : full,
    )
    if (length < full * 0.05) continue
    const tail = inward ? surface.map((value, axis) => value - direction[axis]! * length) : surface
    arrows.push(...tail, ...tail.map((value, axis) => value + direction[axis]! * length))
  }
  return new Float32Array(arrows)
}

type Vector = [number, number, number]

const positionAt = (positions: Float32Array, offset: number): Vector => [
  positions[offset]!,
  positions[offset + 1]!,
  positions[offset + 2]!,
]

export function supportGlyphs(supports: Support[], mesh: PartMesh, radius: number): Float32Array {
  const unit = (vector: Vector): Vector => {
    const length = Math.hypot(...vector)
    return length > 0 ? (vector.map((value) => value / length) as Vector) : [0, 0, 1]
  }
  const normals = new Map<string, Vector>()
  for (let offset = 0; offset + 2 < mesh.positions.length; offset += 3) {
    const key = positionAt(mesh.positions, offset).join(',')
    const normal = positionAt(mesh.normals, offset)
    const sum = normals.get(key) ?? [0, 0, 0]
    for (let axis = 0; axis < 3; axis++) sum[axis] = sum[axis]! + normal[axis]!
    normals.set(key, sum)
  }
  const normalAt = (position: Vector): Vector => unit(normals.get(position.join(',')) ?? [0, 0, 1])
  const samples: { position: Vector; normal: Vector; kind: SupportKind }[] = []
  for (const support of supports) {
    if (support.kind === 'contact') continue
    const ids = new Set(support.target.ids)
    const zone =
      support.target.type === 'face' || support.radius! > 0
        ? targetSamples(
            support.target,
            support.radius,
            support.kind !== 'fixed',
            mesh,
            radius * 0.05,
          ).samples
        : []
    if (zone.length) {
      for (const { position, normal } of zone)
        samples.push({ position: position as Vector, normal: normal as Vector, kind: support.kind })
    } else if (support.target.type === 'vertex') {
      for (const id of ids) {
        if ((id + 1) * 3 > mesh.vertexPositions.length) continue
        const position = positionAt(mesh.vertexPositions, id * 3)
        const normal = normals.has(position.join(','))
          ? normalAt(position)
          : (surfaceNormal(mesh, position) as Vector)
        samples.push({ position, normal, kind: support.kind })
      }
    } else {
      for (const id of ids) {
        const edges: { a: Vector; b: Vector; length: number }[] = []
        for (let offset = 0; offset + 5 < mesh.edgePositions.length; offset += 6) {
          if (mesh.edgeIds[offset / 3] !== id) continue
          const a = positionAt(mesh.edgePositions, offset)
          const b = positionAt(mesh.edgePositions, offset + 3)
          const length = Math.hypot(...a.map((value, axis) => b[axis]! - value))
          edges.push({ a, b, length })
        }
        const total = edges.reduce((sum, edge) => sum + edge.length, 0)
        const count = Math.min(ARROW_CAP, Math.max(1, Math.floor(total / (radius * 0.05))))
        for (let k = 0; k < count; k++) {
          let distance = ((k + 0.5) * total) / count
          for (const edge of edges) {
            if (distance > edge.length) {
              distance -= edge.length
              continue
            }
            const fraction = edge.length > 0 ? distance / edge.length : 0
            const position = edge.a.map(
              (value, axis) => value + fraction * (edge.b[axis]! - value),
            ) as Vector
            const normalA = normalAt(edge.a)
            const normalB = normalAt(edge.b)
            const normal = normalA.map((value, axis) => value + normalB[axis]!) as Vector
            samples.push({ position, normal: unit(normal), kind: support.kind })
            break
          }
        }
      }
    }
  }

  const segments: number[] = []
  const line = (a: Vector, b: Vector) => segments.push(...a, ...b)
  const length = radius * 0.16
  for (const { position, normal, kind } of samples) {
    const reference: Vector = Math.abs(normal[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]
    const projection = reference.reduce((sum, value, axis) => sum + value * normal[axis]!, 0)
    const tangent = unit(
      reference.map((value, axis) => value - projection * normal[axis]!) as Vector,
    )
    const point = (x: number, z: number): Vector =>
      position.map((value, axis) => value + tangent[axis]! * x + normal[axis]! * z) as Vector
    const gap = kind === 'lift' ? length * 0.1 : 0
    const tip = point(0, gap)
    const left = point(-length * 0.2, gap + length * 0.4)
    const right = point(length * 0.2, gap + length * 0.4)
    line(tip, left)
    line(tip, right)
    line(left, right)
    if (kind === 'fixed') {
      for (const x of [-0.2, 0, 0.2])
        line(point(x * length, length * 0.4), point((x - 0.1) * length, length * 0.6))
      continue
    }
    for (const center of [-0.1, 0.1]) {
      for (let k = 0; k < 8; k++) {
        const a = (k * Math.PI) / 4
        const b = ((k + 1) * Math.PI) / 4
        line(
          point((center + 0.1 * Math.cos(a)) * length, gap + (0.5 + 0.1 * Math.sin(a)) * length),
          point((center + 0.1 * Math.cos(b)) * length, gap + (0.5 + 0.1 * Math.sin(b)) * length),
        )
      }
    }
    if (kind === 'lift') {
      const arrowTip = point(0, length)
      line(point(0, length * 0.75), arrowTip)
      line(arrowTip, point(-length * 0.08, length * 0.9))
      line(arrowTip, point(length * 0.08, length * 0.9))
    }
  }
  return new Float32Array(segments)
}

export const fmt = (n: number) => n.toLocaleString('en', { maximumFractionDigits: 1 })
const PLURALS: Record<string, string> = {
  vertex: 'vertices',
  tetrahedron: 'tetrahedra',
  pass: 'passes',
}
export const plural = (n: number, word: string) =>
  `${fmt(n)} ${n === 1 ? word : (PLURALS[word] ?? `${word}s`)}`

function isSupport(item: Support | Load): item is Support {
  return item.kind in SUPPORT_KINDS
}

const validRadius = (radius: number | undefined) => Number.isFinite(radius) && radius! > 0

export function valueText(item: Support | Load) {
  if (isSupport(item)) return SUPPORT_KINDS[item.kind]
  return `${fmt(item.kind === 'force' ? Math.hypot(...item.vector) : item.value)} ${item.unit}`
}

export function targetText(target: SupportTarget, baseVertices = Infinity) {
  if (target.type !== 'vertex') return plural(target.ids.length, target.type)
  const points = target.ids.filter((id) => id >= baseVertices).length
  const own = target.ids.length - points
  if (!points) return plural(own, 'vertex')
  return own ? `${plural(own, 'vertex')}, ${plural(points, 'point')}` : plural(points, 'point')
}

export function validateSupportOrLoad(item: Support | Load, baseVertices = Infinity): string {
  if (isSupport(item)) {
    const { kind, target } = item
    if (target.ids.length === 0) return 'Select at least one entity.'
    if (kind === 'contact') {
      if (target.type === 'vertex' && target.ids.some((id) => id >= baseVertices))
        return 'Contact side A cannot use picked points.'
      if (!item.bFaces?.length) return 'Select at least one face for contact side B.'
      return ''
    }
    if (
      (kind === 'rests' || kind === 'lift') &&
      !(target.type === 'face' && target.ids.length === 1) &&
      !(target.type === 'vertex' && target.ids.every((id) => id >= baseVertices))
    )
      return 'Select exactly one face or picked points.'
    if (
      target.type !== 'face' &&
      item.radius !== undefined &&
      !(Number.isFinite(item.radius) && item.radius >= 0)
    )
      return 'Enter a radius of zero or more.'
    return ''
  }
  if (item.target.ids.length === 0)
    return item.target.type === 'face' ? 'Select at least one face.' : 'Select at least one entity.'
  if (item.kind === 'pressure') {
    if (item.target.type !== 'face') return 'Pressure can be applied to faces only.'
    if (!Number.isFinite(item.value) || item.value <= 0) return 'Enter a value greater than zero.'
    return ''
  }
  if (!item.vector.every(Number.isFinite) || !item.vector.some((value) => value !== 0))
    return 'Set a force vector that is not zero.'
  if (item.target.type !== 'face' && !validRadius(item.radius))
    return 'Enter a radius greater than zero.'
  return ''
}

export function meshConstraints(
  supports: Support[],
  loads: Load[],
  baseVertices: number,
  points: number[],
  mesh?: PartMesh,
): MeshConstraints {
  const nodes: number[] = []
  const zones: number[] = []
  const items = [
    ...supports.map((s) => ({ ...s, clip: s.kind !== 'fixed' })),
    ...loads.map((l) => ({ ...l, radius: l.kind === 'force' ? l.radius : 0, clip: false })),
  ]
  const clips = (type: 'edge' | 'vertex', ids: number[], radius: number) => {
    if (!mesh) return 1
    const inside = localizedLoadRegion(mesh, { type, ids, radius, clip: true }).mask
    const free = localizedLoadRegion(mesh, { type, ids, radius, clip: false }).mask
    return +inside.some((value, triangle) => value !== free[triangle])
  }
  for (const { target, radius, clip } of items) {
    const zone = validRadius(radius)
    const flag = (ids: number[]) => +(clip && clips(target.type as 'edge' | 'vertex', ids, radius!))
    if (target.type === 'edge' && zone)
      zones.push(0, flag(target.ids), radius!, target.ids.length, ...target.ids)
    if (target.type !== 'vertex') continue
    for (const id of target.ids) {
      const at = points.slice((id - baseVertices) * 3, (id - baseVertices) * 3 + 3)
      if (id < baseVertices) {
        if (zone) zones.push(1, flag([id]), radius!, 1, id)
      } else if (at.length < 3) continue
      else if (zone) zones.push(2, flag([id]), radius!, 3, ...at)
      else nodes.push(...at)
    }
  }
  const tangent = mesh?.tangentEdges ?? []
  const targets = (type: SupportTarget['type'], id: number) =>
    items.some(({ target }) => target.type === type && target.ids.includes(id))
  const edges: number[] = []
  for (let i = 0; i < tangent.length; i += 5) {
    const [edge, ...ids] = tangent.slice(i, i + 5)
    if (targets('edge', edge!) || ids.some((id, k) => targets(k < 2 ? 'face' : 'vertex', id)))
      edges.push(edge!)
  }
  if (edges.length) zones.push(3, 0, 0, edges.length, ...edges)
  return { points: new Float64Array(nodes), zones: new Float64Array(zones) }
}

function makeSolveInput(
  supports: Support[],
  loads: Load[],
  rotation: Rotation,
  unit: Unit,
  values: MaterialValues,
  printDirection: number[] | null,
  selfWeight: boolean,
  wallThickness: number,
  infill: number,
  largeRotation: boolean,
  largeStrain: boolean,
  plasticity: boolean,
  baseVertices = Infinity,
  points: number[] = [],
  mesh: PartMesh | null = null,
): SolveInput {
  const isPoint = (type: SupportTarget['type'], id: number) =>
    type === 'vertex' && id >= baseVertices
  const rawPointAt = (id: number) =>
    points.slice((id - baseVertices) * 3, (id - baseVertices) * 3 + 3)
  const pointAt = (id: number) => rawPointAt(id).map((v) => v * UNITS[unit])
  const supportsOf = (kind: SupportKind, type: SupportTarget['type']) =>
    supports.filter((support) => support.kind === kind && support.target.type === type)
  const supportIds = (kind: SupportKind, type: SupportTarget['type']) =>
    supportsOf(kind, type).flatMap((support) => support.target.ids)
  const radiusOf = (support: Support) => (support.radius ?? 0) * UNITS[unit]
  const surfacePoints = (kind: SupportKind) =>
    new Float64Array(
      supportsOf(kind, 'vertex').flatMap((support) =>
        support.target.ids.flatMap((id) => [
          ...pointAt(id),
          ...(mesh ? surfaceNormal(mesh, rawPointAt(id)) : [0, 0, 1]),
          radiusOf(support),
        ]),
      ),
    )
  const fixedRadii = [
    ...supportsOf('fixed', 'edge').flatMap((s) => s.target.ids.map(() => radiusOf(s))),
    ...[false, true].flatMap((points) =>
      supportsOf('fixed', 'vertex').flatMap((s) =>
        s.target.ids.filter((id) => isPoint('vertex', id) === points).map(() => radiusOf(s)),
      ),
    ),
  ]
  const loadIds: number[] = []
  const loadOffsets: number[] = []
  const loadValues: number[] = []
  const pushLoad = (ids: number[], values: number[]) => {
    loadOffsets.push(loadIds.length)
    loadIds.push(...ids)
    loadValues.push(...values)
  }
  for (const load of loads) {
    const { type, ids } = load.target
    if (load.kind === 'pressure') {
      const pressure =
        load.value * (load.unit === 'kPa' ? 0.001 : 1) * (load.sense === 'push' ? -1 : 1)
      pushLoad(ids, [0, pressure, 0, 0])
      continue
    }
    const resultant = loadResultant(load, null, rotation, unit)
    if (type === 'face') {
      pushLoad(ids, [1, ...resultant])
      continue
    }
    const radius = (load.radius ?? 0) * UNITS[unit]
    const share = (count: number) => resultant.map((value) => (value * count) / ids.length)
    const own = ids.filter((id) => !isPoint(type, id))
    if (own.length) pushLoad(own, [type === 'edge' ? 2 : 3, ...share(own.length), radius])
    for (const id of ids.filter((id) => isPoint(type, id)))
      pushLoad([], [4, ...share(1), radius, ...pointAt(id)])
  }
  const fixedVertices = supportIds('fixed', 'vertex')
  return {
    material: new Float64Array([
      values.E,
      values.nu,
      values.density * 1e-12,
      values.yield,
      values.hardening,
      values.infillExponent,
      values.infillModulusExponent,
    ]),
    gravity: new Float64Array(selfWeight ? usageToPart([0, 0, -9810], rotation) : [0, 0, 0]),
    scale: UNITS[unit],
    fixedFaces: new Uint32Array(supportIds('fixed', 'face')),
    fixedEdges: new Uint32Array(supportIds('fixed', 'edge')),
    fixedVertices: new Uint32Array(fixedVertices.filter((id) => !isPoint('vertex', id))),
    fixedPoints: new Float64Array(
      fixedVertices.filter((id) => isPoint('vertex', id)).flatMap(pointAt),
    ),
    restsOnFaces: new Uint32Array(supportIds('rests', 'face')),
    liftFaces: new Uint32Array(supportIds('lift', 'face')),
    fixedRadii: new Float64Array(fixedRadii.some((radius) => radius > 0) ? fixedRadii : []),
    restPoints: surfacePoints('rests'),
    liftPoints: surfacePoints('lift'),
    contacts: new Uint32Array(
      supports
        .filter((support) => support.kind === 'contact')
        .flatMap(({ target, bFaces = [] }) => [
          ['face', 'edge', 'vertex'].indexOf(target.type),
          target.ids.length,
          ...target.ids,
          bFaces.length,
          ...bFaces,
        ]),
    ),
    loadIds: new Uint32Array(loadIds),
    loadOffsets: new Uint32Array(loadOffsets),
    loadValues: new Float64Array(loadValues),
    wallThickness,
    infill,
    largeRotation: largeRotation || largeStrain,
    largeStrain,
    plasticity,
    ...(printDirection && {
      layered: new Float64Array([values.Ez, values.nuZ, values.Gxz, ...printDirection]),
    }),
  }
}

export const useProjectStore = defineStore('project', () => {
  const {
    cancelBuckling,
    cancelSimplify,
    cancelSolve,
    checkBuckling: checkBucklingPart,
    dispose,
    loadStl,
    meshPart,
    refinePart,
    restoreMesh,
    simplifyPart,
    solvePart,
  } = createCore()
  onScopeDispose(dispose)
  const step = ref(0)

  const part = ref<{
    name: string
    triangles: number
    size: number[]
    mesh: PartMesh
    bytes: Uint8Array
  } | null>(null)
  const error = ref('')
  const studies = ref<StudyRecord[]>([])
  const studiesLoading = ref(true)
  const studyId = ref<string | null>(null)
  const simplify = ref(false)
  const simplifyT = ref(0.1)
  const simplifying = ref(false)
  const simplifyError = ref('')
  const unit = ref<Unit>('mm')
  const rotation = ref<Rotation>(identityRotation())

  const filament = ref('PLA')
  const layered = ref(true)
  const active = reactive<MaterialValues>(valuesOf(FILAMENTS[0]!))
  const custom = reactive<MaterialValues>(valuesOf(FILAMENTS[0]!))
  const material = computed<MaterialValues>(() => ({ ...active }))

  function editMaterial(key: MaterialKey, value: number) {
    if (!Number.isFinite(value)) return
    if (filament.value !== 'Custom') {
      Object.assign(custom, active)
      filament.value = 'Custom'
    }
    active[key] = value
    custom[key] = value
  }

  const strengthXY = computed({
    get: () => active.strengthXY,
    set: (value: number) => editMaterial('strengthXY', value),
  })
  const strengthZ = computed({
    get: () => active.strengthZ,
    set: (value: number) => editMaterial('strengthZ', value),
  })
  const shearZ = computed({
    get: () => active.shearZ,
    set: (value: number) => editMaterial('shearZ', value),
  })
  const printRotation = ref<Rotation>(identityRotation())
  const printDirection = computed(() => usageToPart([0, 0, 1], printRotation.value))
  const printFace = ref<number | null>(null)
  const infill = ref(100)
  const coreStrength = computed(() => infillStrength(infill.value / 100, active.infillExponent))
  const walls = ref(3)
  const followCurvature = ref(false)
  const lineWidth = ref(0.4)

  const supports = ref<Support[]>([])
  const loads = ref<Load[]>([])
  const selection = ref<SupportTarget>({ type: 'face', ids: [] })
  const openId = ref<number | null>(null)
  const hoverId = ref<number | null>(null)
  const pick = ref<PickState | null>(null)
  const points = ref<number[]>([])
  const selfWeight = ref(false)
  const largeRotation = ref(false)
  const largeStrain = ref(false)
  const plasticity = ref(false)
  const bucklingEnabled = ref(false)
  let nextId = 1
  let importId = 0
  let importing = false
  const reading = ref(0)
  const loading = computed(() => reading.value > 0)
  let simplifyId = 0
  let meshId = 0
  let solveId = 0
  let bucklingId = 0
  const defaultSetup = JSON.stringify(setup())

  const volumeMesh = ref<GeneratedMesh | null>(null)
  const meshing = ref(false)
  const meshStage = ref('')
  const meshPass = ref(0)
  const meshProgress = ref(0)
  const meshError = ref('')
  const showMeshLines = ref(true)
  const showInitialShape = ref(true)
  const showResultMeshLines = ref(false)
  const meshWarnings = computed(() => volumeMesh.value?.warnings ?? [])
  const solve = reactive({ running: false, progress: 0, stage: '', error: '' })
  const result = ref<Result | null>(null)
  const workerHasResult = ref(false)
  const buckling = ref<BucklingData | null>(null)
  const bucklingMode = ref<number | null>(null)
  watch(
    buckling,
    (value) => {
      const selected = bucklingMode.value
      if (
        value?.modes.length &&
        selected !== null &&
        Number.isFinite(value.factors[selected]) &&
        value.factors[selected]! > 0
      )
        return
      const index = value?.modes.length
        ? value.factors.findIndex((factor) => Number.isFinite(factor) && factor > 0)
        : -1
      bucklingMode.value = index < 0 ? null : index
    },
    { immediate: true, flush: 'sync' },
  )
  const bucklingCheck = reactive({ running: false, progress: 0, stage: '', error: '' })
  const canCheckBuckling = computed(
    () =>
      result.value !== null &&
      workerHasResult.value &&
      !outdated.value &&
      !meshing.value &&
      !bucklingCheck.running,
  )
  const study = ref<StudyEntry[]>([])
  const studyStarted = computed(() => study.value.length >= 2)
  const outdated = ref(false)
  const refinedFrom = ref<number | null>(null)
  const field = ref<ResultField>('stress')
  const bands = ref(0)
  const weakPointCount = ref(1)
  const weakPointSpacing = computed(() =>
    part.value ? Math.hypot(...part.value.size) * 0.1 : Infinity,
  )
  const weakPoints = computed(() =>
    result.value ? findWeakPoints(result.value, weakPointCount.value, weakPointSpacing.value) : [],
  )
  const scale = ref(5)
  const slice = reactive({ on: false, axis: 'x' as SliceAxis, offset: 0, flip: false })
  const resultBounds = (value: Result | null) =>
    value?.mesh ? usageBounds(value.mesh.positions, rotation.value) : null
  const sliceRange = computed<[number, number] | null>(() => {
    const box = resultBounds(result.value)
    if (!box) return null
    const axis = 'xyz'.indexOf(slice.axis)
    return [box[0][axis]!, box[1][axis]!]
  })

  const sizeMm = computed(() => {
    if (!part.value) return null
    const [lo, hi] = usageBounds(part.value.mesh.positions, rotation.value)
    return lo.map((value, axis) => (hi[axis]! - value) * UNITS[unit.value])
  })
  const wallThickness = computed(() => walls.value * lineWidth.value)
  const fileWallThickness = computed(() => wallThickness.value / UNITS[unit.value])
  const verdict = computed(() => (result.value ? safetyVerdict(result.value.minSafetyFactor) : ''))
  const failureText = computed(() => {
    if (!result.value) return ''
    const lambda = buckling.value?.factors[0]
    if (lambda !== undefined && lambda > 0 && lambda < result.value.minSafetyFactor)
      return `. At ${fmt(lambda)}× the load, the part buckles first.`
    const mode = `the ${failureMode(
      result.value.weakestCause,
      result.value.detail[result.value.minSafetyFactorNode]!,
    )}`
    return result.value.minSafetyFactor < 1
      ? `: ${mode}.`
      : `. At ${fmt(result.value.minSafetyFactor)}× the load, ${mode} first.`
  })
  const partVolume = computed(
    () => (part.value ? surfaceVolume(part.value.mesh) : 0) * UNITS[unit.value] ** 3,
  )
  const partWeight = computed(() => {
    const fraction = infill.value / 100
    const mesh = volumeMesh.value ?? result.value?.mesh
    const area = part.value
      ? faceAreas(part.value.mesh).reduce((sum, face) => sum + face.area, 0) *
        UNITS[unit.value] ** 2
      : 0
    const volume = mesh
      ? (mesh.wallVolume + fraction * mesh.coreVolume) * UNITS[unit.value] ** 3
      : fraction * partVolume.value + (1 - fraction) * wallThickness.value * area
    return active.density * volume * 1e-9 * 9.81
  })
  const resultant = (load: Load) =>
    loadResultant(load, part.value?.mesh ?? null, rotation.value, unit.value)
  const totalLoad = computed<[number, number, number]>(() => {
    const total: [number, number, number] = [0, 0, 0]
    for (const load of loads.value) {
      const force = resultant(load)
      const usage = partToUsage(force, rotation.value)
      for (let i = 0; i < 3; i++) total[i] = total[i]! + usage[i]!
    }
    if (selfWeight.value) total[2] -= partWeight.value
    return total
  })

  const rigidMesh = computed(() =>
    part.value && points.value.length
      ? {
          ...part.value.mesh,
          vertexPositions: new Float32Array([...part.value.mesh.vertexPositions, ...points.value]),
        }
      : part.value?.mesh,
  )

  const rigidBody = computed(() =>
    rigidMesh.value ? checkRigidBody(rigidMesh.value, supports.value, rotation.value) : null,
  )
  const freeMode = computed(() =>
    rigidBody.value && !rigidBody.value.held && supports.value.length
      ? { vector: rigidBody.value.eigenvectors[0]!, center: rigidBody.value.center }
      : null,
  )
  const supportChecks = computed(() => {
    const itemChecks = [...supports.value, ...loads.value].map((item) => {
      const problem = validateSupportOrLoad(
        item,
        part.value ? part.value.mesh.vertexPositions.length / 3 : Infinity,
      )
      const name = isSupport(item)
        ? `${SUPPORT_KINDS[item.kind]} support`
        : `${LOAD_KINDS[item.kind].label} load`
      return {
        ok: !problem,
        text: problem ? `${name}: ${problem}` : `${name} is valid.`,
        id: item.id,
      }
    })
    const rigid = rigidBody.value
    const fixedFaces = new Set(
      supports.value
        .filter((support) => support.kind === 'fixed' && support.target.type === 'face')
        .flatMap((support) => support.target.ids),
    )
    const loadOnFixedFace = loads.value.some(
      (load) => load.target.type === 'face' && load.target.ids.some((id) => fixedFaces.has(id)),
    )
    return [
      { ok: supports.value.length > 0, text: 'At least one support is set.' },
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
  const itemErrors = computed(
    () =>
      new Map(
        supportChecks.value.flatMap((check) =>
          'id' in check && !check.ok ? [[check.id, check.text] as const] : [],
        ),
      ),
  )
  const canSolve = computed(() => !!part.value && supportChecks.value.every((check) => check.ok))
  const studySummary = computed<StudySummary>(() => {
    const solved = outdated.value ? null : result.value
    const blocked = supportChecks.value.findIndex((check) => !check.ok)
    const mode =
      solved?.weakestCause === 'infill'
        ? 'infill fails'
        : solved?.weakestCause === 'layers'
          ? 'layers separate'
          : 'material yields'
    const failed = !!solved && solved.minSafetyFactor < 1
    return {
      meta: `${filament.value} · ${infill.value === 100 ? '' : `${walls.value} walls, `}${infill.value} % infill`,
      supports: plural(supports.value.length, 'support'),
      loads:
        loads.value.length || selfWeight.value
          ? `${fmt(Math.hypot(...totalLoad.value))} N`
          : 'No load',
      cause:
        blocked === 0
          ? 'Add a support to solve'
          : blocked === 1
            ? 'Add a load to solve'
            : blocked > 1
              ? supportChecks.value[blocked]!.text.replace(/\.$/, '')
              : !solved
                ? ''
                : failed
                  ? `The ${mode}`
                  : `${mode[0]!.toUpperCase()}${mode.slice(1)} first`,
      failed,
      safety: solved?.minSafetyFactor ?? null,
    }
  })
  const canGo = (i: number) =>
    i === 0 ||
    (!!part.value &&
      (i < 3 || supportChecks.value.every((check) => check.ok)) &&
      (i < 4 || !!result.value))

  function stepState(i: number): 'done' | 'failed' | 'not-done' {
    if (i < 2) return i < step.value ? 'done' : 'not-done'
    if (i === 2) {
      if (canGo(3)) return 'done'
      const [, , rigid, fixedFace, ...items] = supportChecks.value
      if (
        (supports.value.length > 0 && rigid?.ok === false) ||
        fixedFace?.ok === false ||
        items.some((check) => !check.ok)
      )
        return 'failed'
    }
    if (i === 3) {
      if (meshing.value || solve.running) return 'not-done'
      if (solve.error) return 'failed'
      return result.value ? 'done' : 'not-done'
    }
    if (i === 4) {
      if (solve.error || outdated.value) return 'failed'
      return result.value ? 'done' : 'not-done'
    }
    return 'not-done'
  }

  const summaries = computed(() => [
    part.value ? `${part.value.name}, ${sizeMm.value!.map(fmt).join(' × ')} mm` : '',
    `${filament.value}, ${infill.value} %, ${fmt(wallThickness.value)} mm walls`,
    `${plural(supports.value.length, 'support')}, ${plural(loads.value.length, 'load')}`,
    meshing.value
      ? `Generating mesh, ${Math.round(meshProgress.value * 100)} %`
      : solve.running
        ? `Solving, ${Math.round(solve.progress * 100)} %`
        : '',
    result.value
      ? outdated.value
        ? 'Outdated'
        : `${fmt(result.value.maxDeformation)} mm max deformation, ${fmt(result.value.maxVonMises)} MPa max stress`
      : '',
  ])
  const constraints = computed(() =>
    part.value
      ? meshConstraints(
          supports.value,
          loads.value,
          part.value.mesh.vertexPositions.length / 3,
          points.value,
          rigidMesh.value,
        )
      : undefined,
  )
  watch(
    () => constraints.value && `${constraints.value.points}|${constraints.value.zones}`,
    () => clearVolumeMesh(),
    { flush: 'sync' },
  )

  function clearVolumeMesh() {
    meshId++
    volumeMesh.value = null
    meshing.value = false
    meshStage.value = ''
    meshPass.value = 0
    meshProgress.value = 0
    meshError.value = ''
    refinedFrom.value = null
  }

  function confirmStudyDelete() {
    return askConfirm({
      title: 'Delete convergence study',
      text: `This change deletes the convergence study (${study.value.length} meshes).`,
      confirm: 'Delete study',
      danger: true,
    })
  }

  function clearBuckling() {
    bucklingId++
    buckling.value = null
    bucklingMode.value = null
    if (bucklingCheck.running) {
      workerHasResult.value = false
      cancelBuckling()
    }
    Object.assign(bucklingCheck, { running: false, progress: 0, stage: '', error: '' })
  }

  function clearResultAndStudy() {
    result.value = null
    clearBuckling()
    study.value = []
    outdated.value = false
    refinedFrom.value = null
    solveId++
    if (solve.running) {
      workerHasResult.value = false
      cancelSolve()
      Object.assign(solve, { running: false, progress: 0, stage: '', error: '' })
    }
  }

  async function goTo(target: number) {
    if (step.value >= 3 && target < 3) {
      if (studyStarted.value && !(await confirmStudyDelete())) return
      study.value = []
      refinedFrom.value = null
    }
    step.value = target
  }

  function studyEntry(solved: Result, previous?: StudyEntry): StudyEntry {
    const moved =
      previous !== undefined &&
      Math.hypot(...solved.minSafetyFactorAt.map((value, axis) => value - previous.at[axis]!)) >
        weakPointSpacing.value
    return {
      elements: solved.mesh.tetCount + solved.mesh.prismCount + solved.mesh.pyramidCount,
      nodes: solved.mesh.nodeCount,
      stress: solved.minSafetyStress,
      safetyFactor: solved.minSafetyFactor,
      at: solved.minSafetyFactorAt,
      moved,
    }
  }

  async function generateMesh(onProgress?: ((stage: string, pass: number) => void) | PointerEvent) {
    if (!part.value || meshing.value) return
    const reportProgress = typeof onProgress === 'function' ? onProgress : undefined
    const id = ++meshId
    volumeMesh.value = null
    meshError.value = ''
    meshStage.value = ''
    meshPass.value = 0
    meshProgress.value = 0
    meshing.value = true
    try {
      const mesh = await meshPart(
        (stage, pass) => {
          if (id !== meshId) return
          meshStage.value = stage
          meshPass.value = pass
          meshProgress.value = Math.max(meshProgress.value, meshFraction(stage, pass))
          reportProgress?.(stage, pass)
        },
        fileWallThickness.value,
        infill.value / 100,
        constraints.value,
        followCurvature.value,
      )
      if (id !== meshId) return
      volumeMesh.value = markRaw(mesh)
      workerHasResult.value = false
      meshProgress.value = 1
      refinedFrom.value = null
    } catch (e) {
      if (id === meshId && !(e instanceof Error && e.name === 'AbortError'))
        meshError.value = `The mesh cannot be made: ${e instanceof Error ? e.message : e}.`
    } finally {
      if (id === meshId) meshing.value = false
    }
  }

  async function applySimplify() {
    if (!part.value) return
    const id = ++simplifyId
    const size = simplify.value ? simplifyT.value ** 2 : 0
    if (simplifying.value) {
      workerHasResult.value = false
      cancelSimplify()
    }
    clearVolumeMesh()
    supports.value = []
    loads.value = []
    points.value = []
    selection.value = { type: 'face', ids: [] }
    openId.value = null
    pick.value = null
    simplifying.value = true
    simplifyError.value = ''
    try {
      const mesh = await simplifyPart(size)
      if (id !== simplifyId) return
      part.value.mesh = markRaw(mesh)
    } catch (e) {
      if (id === simplifyId && !(e instanceof Error && e.name === 'AbortError'))
        simplifyError.value = `The geometry cannot be simplified: ${e instanceof Error ? e.message : e}.`
    } finally {
      if (id === simplifyId) simplifying.value = false
    }
  }

  /** Opens a part or a study file. With `id`, it opens that study of the list, else it makes a new study. */
  async function importBytes(name: string, bytes: Uint8Array, opened?: OpenedStudy, id?: string) {
    if (saveTimer !== undefined) await writeNow()
    clearResultAndStudy()
    studyId.value = null
    const request = ++importId
    importing = true
    openId.value = null
    const retainedBytes = bytes.slice()
    simplifyId++
    simplifying.value = false
    try {
      const mesh = await loadStl(bytes, opened?.part)
      if (request !== importId) return
      const [lo, hi] = bounds(mesh.positions)
      const size = hi.map((h, i) => h - lo[i]!)
      part.value = {
        name,
        triangles: mesh.indices.length / 3,
        size,
        mesh: markRaw(mesh),
        bytes: markRaw(retainedBytes),
      }
      clearVolumeMesh()
      selection.value = { type: 'face', ids: [] }
      openId.value = null
      pick.value = null
      simplifyError.value = ''
      error.value = ''
      field.value = 'stress'
      slice.on = false
      step.value = 0
      applySetup(opened?.json ?? JSON.parse(defaultSetup))
      if (opened) await applyStudy(opened, request)
      if (request !== importId) return
      studyId.value = id ?? newId()
      setOpenStudyId(studyId.value)
    } catch (e) {
      if (request === importId && !(e instanceof Error && e.name === 'AbortError')) {
        error.value = `This file cannot be read: ${e instanceof Error ? e.message : e}.`
        part.value = null
      }
    } finally {
      if (request === importId) {
        importing = false
        autosave(true)
        touched = !id
      }
    }
  }
  async function importFile(file: File) {
    reading.value++
    try {
      const bytes = new Uint8Array(await file.arrayBuffer())
      if (!/\.fea$/i.test(file.name)) return await importBytes(file.name, bytes)
      let opened: OpenedStudy
      try {
        opened = await readStudy(bytes, UNITS)
      } catch (e) {
        error.value = `This file cannot be read: ${e instanceof Error ? e.message : e}.`
        return
      }
      await importBytes(opened.json.part.name, opened.stl, opened)
    } finally {
      reading.value--
    }
  }

  function applySetup(json: ReturnType<typeof setup>) {
    unit.value = json.part.unit
    simplify.value = json.part.simplify.enabled
    simplifyT.value = json.part.simplify.t
    rotation.value = json.orientation.rotation
    printRotation.value = json.orientation.printRotation
    printFace.value = json.orientation.printFace
    const values = storedMaterial(json.material.preset, json.material.values)
    const preset = FILAMENTS.find((item) => item.id === json.material.preset)
    const transverse = preset
      ? { Ez: preset.Ez, nuZ: preset.nuZ, Gxz: preset.Gxz }
      : { Ez: values.E, nuZ: values.nu, Gxz: values.E / (2 * (1 + values.nu)) }
    Object.assign(custom, transverse, values)
    filament.value = json.material.preset
    Object.assign(active, transverse, values)
    layered.value = json.material.layered ?? false
    infill.value = json.print.infill
    walls.value = json.print.walls
    lineWidth.value = json.print.lineWidth
    followCurvature.value = json.print.followCurvature
    points.value = json.points
    supports.value = json.supports
    loads.value = json.loads
    selfWeight.value = json.solve.selfWeight
    largeRotation.value = json.solve.largeRotation
    largeStrain.value = json.solve.largeStrain
    plasticity.value = json.solve.plasticity
    bucklingEnabled.value = json.solve.buckling
    nextId = Math.max(0, ...[...json.supports, ...json.loads].map((item) => item.id)) + 1
    scale.value =
      json.solve.largeRotation || json.solve.largeStrain || json.solve.plasticity ? 1 : 5
  }

  async function applyStudy(opened: OpenedStudy, id: number) {
    const { json } = opened
    study.value = json.convergence
    if (opened.mesh) {
      const mesh = markRaw(await restoreMesh(opened.mesh))
      if (id !== importId) return
      if (json.mesh?.current) volumeMesh.value = mesh
      if (json.results) {
        const restored = restoreResult(opened, mesh)
        result.value = markRaw(
          updateSafety(
            restored.result,
            printDirection.value,
            active.strengthXY,
            active.strengthZ,
            active.shearZ,
            infill.value / 100,
            active.infillExponent,
          ),
        )
        buckling.value = restored.buckling && markRaw(restored.buckling)
      }
    }
    const reached = result.value
      ? 4
      : volumeMesh.value
        ? 3
        : supports.value.length + loads.value.length + points.value.length
          ? 2
          : 0
    step.value = [4, 3, 2].find((i) => i <= reached && canGo(i)) ?? reached
  }

  /** The study settings that a new part starts with, and that a study file holds. */
  function setup() {
    return {
      part: { unit: unit.value, simplify: { enabled: simplify.value, t: simplifyT.value } },
      orientation: {
        rotation: rotation.value,
        printRotation: printRotation.value,
        printFace: printFace.value,
      },
      material: { preset: filament.value, values: { ...active }, layered: layered.value },
      print: {
        infill: infill.value,
        walls: walls.value,
        lineWidth: lineWidth.value,
        followCurvature: followCurvature.value,
      },
      points: points.value,
      supports: supports.value,
      loads: loads.value,
      solve: {
        selfWeight: selfWeight.value,
        largeRotation: largeRotation.value,
        largeStrain: largeStrain.value,
        plasticity: plasticity.value,
        buckling: bucklingEnabled.value,
      },
    }
  }

  async function exportStudy() {
    if (!part.value) return null
    const mesh = result.value?.mesh ?? volumeMesh.value
    return writeStudy({
      json: {
        formatVersion: FORMAT_VERSION,
        ...setup(),
        part: { name: part.value.name, ...setup().part },
        mesh: mesh && {
          passes: mesh.passes,
          warnings: mesh.warnings,
          wallVolume: mesh.wallVolume,
          coreVolume: mesh.coreVolume,
          current: volumeMesh.value === mesh,
        },
        results: result.value && {
          minSafetyFactor: result.value.minSafetyFactor,
          minSafetyFactorAt: result.value.minSafetyFactorAt,
          weakestCause: result.value.weakestCause,
          maxDeformation: result.value.maxDeformation,
          maxDeformationAt: result.value.maxDeformationAt,
          maxDeformationNode: result.value.maxDeformationNode,
          maxVonMises: result.value.maxVonMises,
          maxVonMisesAt: result.value.maxVonMisesAt,
          loadFraction: result.value.loadFraction,
          note: result.value.note,
          warnings: result.value.warnings,
          maxStrain: result.value.maxStrain,
          maxPlasticStrain: result.value.maxPlasticStrain,
          openFaces: result.value.openFaces,
        },
        buckling: buckling.value && { factors: buckling.value.factors },
        convergence: study.value,
      },
      stl: part.value.bytes,
      part: part.value.mesh,
      scale: UNITS[unit.value],
      mesh,
      result: result.value,
      buckling: buckling.value,
    })
  }

  function turn(axis: 0 | 1 | 2, degrees: number) {
    rotation.value = turnRotation(rotation.value, axis, degrees)
  }

  function turnPrint(axis: 0 | 1 | 2, degrees: number) {
    printRotation.value = turnRotation(printRotation.value, axis, degrees)
  }

  function setPrintFace(face: number) {
    if (!part.value) return
    const { normal, flat } = meanNormal(part.value.mesh, face)
    if (!flat) return
    const currentNormal = partToUsage(normal, printRotation.value)
    const correction = rotationBetween(currentNormal, [0, 0, -1])
    printRotation.value = multiply(correction, printRotation.value)
    printFace.value = face
  }

  function select(
    target: { type: SupportTarget['type']; id: number } | null,
    toggle = false,
    hit?: PickHit,
  ) {
    if (target === null) return closePick()
    const open = pick.value
    if (open?.sideB) {
      const support = supports.value.find((s) => s.id === openId.value)
      if (target.type !== 'face' || !support) return
      const faces = support.bFaces ?? []
      support.bFaces = faces.includes(target.id)
        ? faces.filter((id) => id !== target.id)
        : [...faces, target.id]
      return
    }
    toggle ||= !!open?.addMore
    const { type, ids: selected } = selection.value
    if (
      open &&
      !toggle &&
      type === target.type &&
      selected.length === 1 &&
      selected[0] === target.id
    )
      return
    const current = type === target.type ? selected : []
    const ids = toggle
      ? current.includes(target.id)
        ? current.filter((id) => id !== target.id)
        : [...current, target.id]
      : [target.id]
    if (open && toggle) {
      if (ids.length) setTarget({ type: target.type, ids })
      return
    }
    selection.value = { type: target.type, ids }
    if (step.value !== 2) return
    openId.value = null
    pick.value = ids.length
      ? { point: hit?.point ?? null, screen: hit?.screen ?? null, choice: null, addMore: false }
      : null
  }
  function setTarget(target: SupportTarget) {
    selection.value = { type: target.type, ids: [...target.ids] }
    if (openId.value === null) return
    updateSupport(openId.value, { target: { type: target.type, ids: [...target.ids] } })
    updateLoad(openId.value, { target: { type: target.type, ids: [...target.ids] } })
  }
  function addPoint(position: number[]) {
    if (!part.value) return
    const id = (part.value.mesh.vertexPositions.length + points.value.length) / 3
    points.value = [...points.value, ...position]
    setTarget({ type: 'vertex', ids: [id] })
    if (pick.value) pick.value.point = null
  }
  function showItem(id: number) {
    const item = [...supports.value, ...loads.value].find((entry) => entry.id === id)
    if (!item) return
    openId.value = id
    selection.value = { type: item.target.type, ids: [...item.target.ids] }
    pick.value = {
      point: null,
      screen: null,
      addMore: false,
      ...pick.value,
      choice: isSupport(item) ? 'support' : 'load',
    }
  }
  function openItem(id: number) {
    pick.value = null
    showItem(id)
  }
  function closePick() {
    pick.value = null
    openId.value = null
    selection.value = { ...selection.value, ids: [] }
  }
  watch(
    [selection, supports, loads],
    () => {
      if (!part.value || !points.value.length) return
      const base = part.value.mesh.vertexPositions.length / 3
      const targets = new Set(
        [selection.value, ...[...supports.value, ...loads.value].map((item) => item.target)].filter(
          (target) => target.type === 'vertex',
        ),
      )
      const used = new Set([...targets].flatMap((target) => target.ids))
      const kept = Array.from({ length: points.value.length / 3 }, (_, i) => base + i).filter(
        (id) => used.has(id),
      )
      if (kept.length * 3 === points.value.length) return
      const remap = new Map(kept.map((id, index) => [id, base + index]))
      points.value = kept.flatMap((id) => points.value.slice((id - base) * 3, (id - base) * 3 + 3))
      for (const target of targets) target.ids = target.ids.map((id) => remap.get(id) ?? id)
    },
    { deep: true },
  )
  function addSupport(kind: SupportKind, target: SupportTarget) {
    const support: Support = {
      id: nextId++,
      kind,
      target,
      ...(target.type === 'face' || kind === 'contact'
        ? {}
        : { radius: defaultLoadRadius() || undefined }),
    }
    supports.value.push(support)
    showItem(support.id)
  }
  const defaultLoadRadius = () => (part.value ? 0.025 * Math.hypot(...part.value.size) : 0)

  const newLoad = (kind: LoadKind, target: SupportTarget, id: number): Load =>
    kind === 'pressure'
      ? { id, target, kind, value: LOAD_KINDS.pressure.value, unit: 'kPa', sense: 'push' }
      : {
          id,
          target,
          kind,
          unit: 'N',
          vector: [0, 0, -LOAD_KINDS.force.value],
          ...(target.type === 'face' ? {} : { radius: defaultLoadRadius() }),
        }

  function addLoad(kind: LoadKind, target: SupportTarget) {
    const load = newLoad(kind, target, nextId++)
    loads.value.push(load)
    showItem(load.id)
  }
  function removeSupport(id: number) {
    supports.value = supports.value.filter((support) => support.id !== id)
    if (openId.value === id) closePick()
  }
  function removeLoad(id: number) {
    loads.value = loads.value.filter((load) => load.id !== id)
    if (openId.value === id) closePick()
  }
  function updateSupport(id: number, update: Partial<Omit<Support, 'id'>>) {
    const support = supports.value.find((s) => s.id === id)
    if (!support) return
    if (update.target && update.target.type !== 'face' && support.radius === undefined)
      support.radius = defaultLoadRadius() || undefined
    Object.assign(support, update)
  }
  function updateLoad(id: number, update: Partial<Load>) {
    const load = loads.value.find((l) => l.id === id)
    if (!load) return
    if (update.kind && update.kind !== load.kind) {
      loads.value[loads.value.indexOf(load)] = {
        ...newLoad(update.kind, load.target, id),
        ...update,
      } as Load
      return
    }
    if (
      load.kind === 'force' &&
      update.target &&
      update.target.type !== 'face' &&
      load.radius === undefined &&
      !('radius' in update)
    )
      load.radius = defaultLoadRadius()
    Object.assign(load, update, { id })
  }

  /** With `keepResult`, only gives the solve state to the core again, for example after an open. */
  async function runSolve(addToStudy = false, keepResult = false) {
    if (!canSolve.value || solve.running || meshing.value || bucklingCheck.running) return
    const id = ++solveId
    Object.assign(solve, {
      running: true,
      progress: 0,
      stage: volumeMesh.value ? 'Solve' : 'Generate mesh',
      error: '',
    })
    outdated.value = result.value !== null
    try {
      if (!volumeMesh.value) {
        await generateMesh()
        if (id !== solveId) return
        if (!volumeMesh.value) {
          solve.error = meshError.value || 'The mesh cannot be made.'
          return
        }
      }
      solve.stage = 'Solve'
      const mesh = volumeMesh.value!
      const input = makeSolveInput(
        supports.value,
        loads.value,
        rotation.value,
        unit.value,
        material.value,
        layered.value ? printDirection.value : null,
        selfWeight.value,
        wallThickness.value,
        infill.value / 100,
        largeRotation.value,
        largeStrain.value,
        plasticity.value,
        part.value!.mesh.vertexPositions.length / 3,
        points.value,
        part.value!.mesh,
      )
      const solution = await solvePart(input, (stage, iteration, _residual, p) => {
        if (id !== solveId) return
        solve.stage =
          stage === 'Solve' || (iteration > 0 && !stage.includes('Newton'))
            ? `${stage} iteration ${iteration}`
            : stage
        solve.progress = Math.max(solve.progress, p)
      })
      if (id !== solveId) return
      if (keepResult) {
        workerHasResult.value = true
        return
      }
      const displacement = new Float32Array(solution.displacement.length)
      for (let i = 0; i < displacement.length; i++)
        displacement[i] = solution.displacement[i]! / input.scale
      const volumeDisplacement = new Float32Array(solution.volumeDisplacement.length)
      for (let i = 0; i < volumeDisplacement.length; i++)
        volumeDisplacement[i] = solution.volumeDisplacement[i]! / input.scale
      const permanentDisplacement = solution.permanentDisplacement
        ? Float32Array.from(solution.permanentDisplacement, (value) => value / input.scale)
        : undefined
      const volumePermanentDisplacement = solution.volumePermanentDisplacement
        ? Float32Array.from(solution.volumePermanentDisplacement, (value) => value / input.scale)
        : undefined
      const at = (point: [number, number, number]) =>
        point.map((value) => value / input.scale) as [number, number, number]
      const nodePositions = mesh.linePositions.slice()
      const maxDeformationAt = at(solution.maxDeformationAt)
      let maxDeformationNode = 0
      let closest = Infinity
      for (let node = 0; node < mesh.nodeCount; node++) {
        const distance = maxDeformationAt.reduce(
          (sum, value, axis) => sum + (value - nodePositions[node * 3 + axis]!) ** 2,
          0,
        )
        if (distance < closest) {
          closest = distance
          maxDeformationNode = node
        }
      }
      const solved: StressResult = {
        mesh,
        stressComponents: solution.stressComponents,
        coreStressComponents: solution.coreStressComponents,
        nodeRegions: solution.nodeRegions,
        nodePositions,
        volumeDisplacement,
        volumePermanentDisplacement,
        surfaceNodes: solution.surfaceNodes,
        maxDeformation: solution.maxDeformation,
        maxDeformationAt,
        maxDeformationNode,
        maxVonMises: solution.maxVonMises,
        maxVonMisesAt: at(solution.maxVonMisesAt),
        loadFraction: solution.loadFraction,
        maxStrain: solution.maxStrain,
        maxPlasticStrain: solution.maxPlasticStrain,
        note: solution.note,
        warnings: solution.warnings,
        openFaces: solution.openFaces,
        volumePlasticStrain: solution.volumePlasticStrain,
        deformationGradients: solution.deformationGradients,
        coreDeformationGradients: solution.coreDeformationGradients,
        fields: {
          displacement,
          deformation: solution.deformation,
          stress: solution.stress,
          plasticStrain: solution.plasticStrain,
          permanentDisplacement,
        },
      }
      const nextResult = markRaw(
        updateSafety(
          solved,
          printDirection.value,
          active.strengthXY,
          active.strengthZ,
          active.shearZ,
          infill.value / 100,
          active.infillExponent,
        ),
      )
      const previous = addToStudy ? study.value[study.value.length - 1] : undefined
      const entry = studyEntry(nextResult, previous)
      study.value = addToStudy ? [...study.value, entry] : [entry]
      clearBuckling()
      result.value = nextResult
      scale.value = input.largeRotation || input.largeStrain || input.plasticity ? 1 : 5
      workerHasResult.value = true
      Object.assign(solve, { progress: 1, stage: 'Done' })
      outdated.value = false
      if (bucklingEnabled.value) await checkBuckling()
      step.value = 4
    } catch (e) {
      if (id === solveId && !(e instanceof Error && e.name === 'AbortError'))
        solve.error = `The solve failed: ${e instanceof Error ? e.message : e}.`
    } finally {
      if (id === solveId) {
        solve.running = false
        outdated.value = false
      }
    }
  }

  async function setSolveMode(
    mode: 'largeRotation' | 'largeStrain' | 'plasticity' | 'buckling',
    value: boolean,
  ) {
    const target = { largeRotation, largeStrain, plasticity, buckling: bucklingEnabled }[mode]
    if (value === target.value) return
    target.value = value
  }

  async function runLargeRotationSolve() {
    largeRotation.value = true
    step.value = 3
    await runSolve()
    return true
  }

  async function refine() {
    if (
      !canSolve.value ||
      !result.value ||
      !volumeMesh.value ||
      meshing.value ||
      solve.running ||
      bucklingCheck.running
    )
      return
    if (!workerHasResult.value) {
      step.value = 3
      await runSolve(false, true)
      if (workerHasResult.value) await refine()
      return
    }
    const id = ++meshId
    const oldNodeCount = volumeMesh.value.nodeCount
    step.value = 3
    outdated.value = true
    meshError.value = ''
    meshStage.value = ''
    meshPass.value = 0
    meshProgress.value = 0
    meshing.value = true
    Object.assign(solve, { progress: 0, stage: 'Generate mesh', error: '' })
    let mesh: GeneratedMesh
    try {
      mesh = await refinePart(
        (stage, pass) => {
          if (id !== meshId) return
          meshStage.value = stage
          meshPass.value = pass
          meshProgress.value = Math.max(meshProgress.value, meshFraction(stage, pass))
        },
        fileWallThickness.value,
        infill.value / 100,
        constraints.value,
        followCurvature.value,
      )
      if (id !== meshId) return
      meshProgress.value = 1
    } catch (e) {
      if (id === meshId) {
        if (!(e instanceof Error && e.name === 'AbortError'))
          meshError.value = `The mesh cannot be made: ${e instanceof Error ? e.message : e}.`
        solve.stage = ''
        outdated.value = false
      }
      return
    } finally {
      if (id === meshId) meshing.value = false
    }
    volumeMesh.value = markRaw(mesh)
    await runSolve(true)
    if (solve.stage === 'Done') refinedFrom.value = oldNodeCount
    else if (result.value) {
      volumeMesh.value = result.value.mesh
      workerHasResult.value = false
      await restoreMesh(storedMesh(volumeMesh.value))
    }
  }

  async function checkBuckling() {
    if (!canCheckBuckling.value) return
    const id = ++bucklingId
    buckling.value = null
    Object.assign(bucklingCheck, { running: true, progress: 0, stage: '', error: '' })
    try {
      const checked = await checkBucklingPart(3, (stage, _iteration, _residual, p) => {
        if (id !== bucklingId) return
        bucklingCheck.stage = stage
        bucklingCheck.progress = Math.max(bucklingCheck.progress, p)
      })
      if (id !== bucklingId) return
      buckling.value = markRaw(checked)
      Object.assign(bucklingCheck, { progress: 1, stage: 'Done' })
    } catch (e) {
      if (id === bucklingId && !(e instanceof Error && e.name === 'AbortError'))
        bucklingCheck.error = `The buckling check failed: ${e instanceof Error ? e.message : e}.`
    } finally {
      if (id === bucklingId) bucklingCheck.running = false
    }
  }

  function stopBuckling() {
    clearBuckling()
  }

  function stopSolve() {
    solveId++
    workerHasResult.value = false
    cancelSolve()
    Object.assign(solve, { running: false, progress: 0, stage: '', error: '' })
    outdated.value = false
  }

  watch(
    result,
    (value, previous) => {
      if (
        field.value === 'plasticStrain' &&
        !(value && value.maxPlasticStrain > 0 && value.fields.plasticStrain)
      )
        field.value = 'stress'
      const box = resultBounds(value)
      if (!box) return
      const oldBox = resultBounds(previous)
      const sameBox =
        oldBox &&
        box.every((side, axis) => side.every((bound, end) => bound === oldBox[axis]![end]))
      if (sameBox) return
      Object.assign(slice, {
        on: false,
        axis: 'x',
        offset: (box[0][0] + box[1][0]) / 2,
        flip: false,
      })
    },
    { flush: 'sync' },
  )

  watch(
    () => slice.axis,
    () => {
      const range = sliceRange.value
      if (range) slice.offset = (range[0] + range[1]) / 2
    },
    { flush: 'sync' },
  )

  watch(
    filament,
    (id) => {
      const preset = FILAMENTS.find((item) => item.id === id) ?? FILAMENTS[0]!
      Object.assign(active, id === 'Custom' ? custom : valuesOf(preset))
    },
    { flush: 'sync' },
  )

  watch(
    fileWallThickness,
    () => {
      if (infill.value < 100) clearVolumeMesh()
    },
    { flush: 'sync' },
  )

  watch(followCurvature, clearVolumeMesh, { flush: 'sync' })

  watch(
    infill,
    (value, previous) => {
      if (value >= 100 !== previous >= 100) clearVolumeMesh()
    },
    { flush: 'sync' },
  )

  watch(
    printDirection,
    () => {
      if (layered.value && result.value) outdated.value = true
    },
    { flush: 'sync' },
  )

  watch(
    [printDirection, strengthXY, strengthZ, shearZ, infill, () => active.infillExponent],
    () => {
      if (result.value)
        result.value = markRaw(
          updateSafety(
            result.value,
            printDirection.value,
            active.strengthXY,
            active.strengthZ,
            active.shearZ,
            infill.value / 100,
            active.infillExponent,
          ),
        )
    },
    { flush: 'sync' },
  )

  watch(
    step,
    (current) => {
      if (current !== 2) closePick()
    },
    { flush: 'sync' },
  )

  watch(supportChecks, (current) => {
    if (step.value > 2 && current.some((check) => !check.ok)) step.value = 2
  })

  /**
   * Moves the record of the first storage version into the list, reads the list and opens the last
   * open study, then starts the autosave. A record that cannot be opened stays in the browser.
   */
  async function restoreStudy() {
    try {
      const legacy = await loadLegacyStudy()
      if (legacy) {
        const opened = await readStudy(legacy, UNITS)
        await importBytes(opened.json.part.name, opened.stl, opened)
        if (error.value) throw new Error(error.value)
        await save(true)
      }
      studies.value = await listStudies()
      const id = openStudyId()
      if (!part.value && id && studies.value.some((record) => record.id === id)) await openStudy(id)
      if (error.value) throw new Error(error.value)
    } catch (e) {
      console.error('The saved study cannot be opened', e)
      error.value = ''
      part.value = null
    } finally {
      autosaving = true
      studiesLoading.value = false
    }
  }

  /** Opens a study of the list. A study that cannot be opened stays in the browser. */
  async function openStudy(id: string) {
    if (id === studyId.value && part.value) return
    reading.value++
    try {
      const bytes = await loadStudy(id)
      if (!bytes) throw new Error('the study file is missing')
      const opened = await readStudy(bytes, UNITS)
      await importBytes(opened.json.part.name, opened.stl, opened, id)
    } catch (e) {
      error.value = `This study cannot be opened: ${e instanceof Error ? e.message : e}.`
    } finally {
      reading.value--
    }
  }

  function closeStudy() {
    clearTimeout(saveTimer)
    saveTimer = undefined
    clearResultAndStudy()
    part.value = null
    studyId.value = null
    setOpenStudyId(null)
  }

  /** Deletes a study from the browser. The delete of the open study closes it. */
  async function deleteStudy(id: string) {
    if (id === studyId.value) closeStudy()
    await removeStudy(id)
    studies.value = studies.value.filter((record) => record.id !== id)
  }

  /** The bytes of a study file in the list, with the last changes of the open study. */
  async function studyFile(id: string) {
    if (id === studyId.value && saveTimer !== undefined) await writeNow()
    return loadStudy(id)
  }

  async function duplicateStudy(id: string) {
    const record = studies.value.find((item) => item.id === id)
    const bytes = await studyFile(id)
    if (!record || !bytes) return
    const copy = {
      ...toRaw(record),
      id: newId(),
      name: `${record.name} copy`,
      date: Date.now(),
    }
    await saveStudy(copy, bytes)
    studies.value = [copy, ...studies.value]
  }

  async function renameStudy(id: string, name: string) {
    const record = studies.value.find((item) => item.id === id)
    if (!record || !name.trim() || name.trim() === record.name) return
    const renamed = { ...toRaw(record), name: name.trim() }
    await saveStudy(renamed)
    studies.value = studies.value.map((item) => (item.id === id ? renamed : item))
  }

  let capture = () => ''
  /** Sets the function that returns the thumbnail image of the open study. */
  function setThumbnailCapture(take: () => string) {
    capture = take
  }

  /** Writes the open study to its record. `legacy` also deletes the record of the first storage version. */
  async function save(legacy = false) {
    const id = studyId.value
    if (!id || !part.value) return
    const thumbnail = capture()
    const summary = studySummary.value
    const changed = touched
    touched = false
    const bytes = await exportStudy()
    const previous = studies.value.find((record) => record.id === id)
    if (!bytes || !part.value || id !== studyId.value) return
    const record: StudyRecord = {
      id,
      name: previous?.name ?? part.value.name.replace(/\.stl$/i, ''),
      date: changed || !previous ? Date.now() : previous.date,
      thumbnail: thumbnail || previous?.thumbnail || '',
      summary,
    }
    await saveStudy(record, bytes, legacy)
    studies.value = [record, ...studies.value.filter((item) => item.id !== id)]
  }

  let autosaving = false
  let saveTimer: ReturnType<typeof setTimeout> | undefined
  let saveNow = false
  let saveFailed = false
  let touched = false
  const busy = computed(
    () => meshing.value || solve.running || bucklingCheck.running || simplifying.value,
  )
  async function writeNow() {
    clearTimeout(saveTimer)
    saveTimer = undefined
    saveNow = false
    if (busy.value || importing) return
    try {
      await save()
      saveFailed = false
    } catch (e) {
      if (saveFailed) return
      saveFailed = true
      console.error('The study cannot be saved', e)
      const name = part.value?.name ?? ''
      void askConfirm({
        title: 'The study is not saved',
        text: 'The browser cannot save the study, for example because it has no more space. The browser keeps the last saved version. To keep the changes, download the .fea file.',
        confirm: 'Download .fea',
        cancel: 'Close',
      }).then(async (answer) => {
        const bytes = answer && (await exportStudy())
        if (bytes) download(name, bytes as Uint8Array<ArrayBuffer>, 'application/zip', 'fea')
      })
    }
  }
  /** Saves the open study 1 s after the last change, or at once. */
  function autosave(now = false) {
    if (!autosaving || (saveNow && !now)) return
    touched = true
    saveNow = now
    clearTimeout(saveTimer)
    saveTimer = setTimeout(writeNow, now ? 0 : 1000)
  }
  watch(
    [
      unit,
      simplify,
      simplifyT,
      rotation,
      printRotation,
      printFace,
      filament,
      active,
      layered,
      infill,
      walls,
      lineWidth,
      followCurvature,
      points,
      supports,
      loads,
      selfWeight,
      largeRotation,
      largeStrain,
      plasticity,
      bucklingEnabled,
      study,
    ],
    () => autosave(),
    { deep: true },
  )
  watch(busy, (running) => running || autosave(true))

  return {
    step,
    part,
    error,
    simplify,
    simplifyT,
    simplifying,
    simplifyError,
    unit,
    rotation,
    filament,
    layered,
    material,
    editMaterial,
    printRotation,
    printDirection,
    infill,
    walls,
    followCurvature,
    lineWidth,
    strengthXY,
    strengthZ,
    shearZ,
    coreStrength,
    verdict,
    failureText,
    supports,
    loads,
    selection,
    openId,
    hoverId,
    pick,
    points,
    addPoint,
    selfWeight,
    largeRotation,
    largeStrain,
    plasticity,
    bucklingEnabled,
    volumeMesh,
    meshing,
    meshStage,
    meshPass,
    meshProgress,
    meshError,
    showMeshLines,
    showInitialShape,
    showResultMeshLines,
    meshWarnings,
    solve,
    result,
    buckling,
    bucklingMode,
    bucklingCheck,
    canCheckBuckling,
    study,
    studyStarted,
    outdated,
    refinedFrom,
    field,
    bands,
    weakPointCount,
    weakPoints,
    scale,
    slice,
    sliceRange,
    sizeMm,
    wallThickness,
    partWeight,
    supportChecks,
    itemErrors,
    freeMode,
    canSolve,
    canGo,
    stepState,
    goTo,
    summaries,
    resultant,
    totalLoad,
    importBytes,
    importFile,
    loading,
    exportStudy,
    restoreStudy,
    studiesLoading,
    studies,
    studyId,
    openStudy,
    deleteStudy,
    studyFile,
    duplicateStudy,
    renameStudy,
    setThumbnailCapture,
    applySimplify,
    generateMesh,
    turn,
    turnPrint,
    setPrintFace,
    select,
    setTarget,
    openItem,
    closePick,
    addSupport,
    addLoad,
    removeSupport,
    removeLoad,
    updateSupport,
    updateLoad,
    runSolve,
    setSolveMode,
    runLargeRotationSolve,
    refine,
    checkBuckling,
    stopBuckling,
    stopSolve,
  }
})
