import type { GeneratedMesh } from '@/engine/core'
import type { LoadHistory } from './history'
import { INFILL_EXPONENT, infillStrength } from './material'

export interface ResultFields {
  displacement: Float32Array
  deformation: Float32Array
  stress: Float32Array
  stressUsage?: Float32Array
  safetyFactor: Float32Array
  plasticStrain?: Float32Array
  permanentDisplacement?: Float32Array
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
  /** The reaction force in N on each displacement item, in the usage frame. */
  reactions?: { id: number; force: [number, number, number] }[]
  note?: string
  /** The solver version of a result from a study file of another solver version. Empty if the file does not tell it. */
  solver?: string
  warnings: string[]
  maxStrain: number
  maxPlasticStrain: number
  openFaces: Uint32Array
  volumePlasticStrain?: Float32Array
  deformationGradients?: Float32Array
  coreDeformationGradients?: Float32Array
  history?: LoadHistory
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

export const verdictClass = (sf: number) => (sf >= 2 ? 'safe' : sf >= 1 ? 'near' : 'fail')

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
