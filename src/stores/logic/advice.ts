import { faceAreas, meanNormal, type PartMesh } from '@/model/mesh'
import { partToUsage, usageToPart, type Rotation, type Vector3 } from '@/model/orientation'
import { infillStrength, type MaterialValues } from './material'
import { updateSafety, type Result } from './safety'
import { faceOnPlate } from '@/stores/use-print'

export interface PrintCandidate {
  /** The face on the plate, or null for the current print direction. */
  face: number | null
  /** The position of the face in the list of flat faces from the largest. */
  rank: number
  direction: Vector3
}

export interface PrintOption extends PrintCandidate {
  /** Percent. */
  infill: number
  safetyFactor: number
}

/** The largest failure index in the walls and in the infill core. */
export interface FailureIndices {
  wall: number
  core: number
}

export interface Volumes {
  wall: number
  core: number
}

const STEPS = Array.from({ length: 20 }, (_, i) => (i + 1) * 5)

/**
 * The current print direction, then the direction of each flat face with at least 5 % of the
 * surface area, from the largest face. A direction parallel to a direction before it is not added.
 */
export function printCandidates(mesh: PartMesh, rotation: Rotation): PrintCandidate[] {
  const areas = faceAreas(mesh)
  const total = areas.reduce((sum, face) => sum + face.area, 0)
  const faces = areas
    .map((face, index) => ({ area: face.area, index }))
    .filter(({ area }) => area >= 0.05 * total)
    .sort((a, b) => b.area - a.area)
    .flatMap(({ index }) => {
      const turned = faceOnPlate(mesh, index, rotation)
      return turned ? [{ face: index, direction: usageToPart([0, 0, 1], turned) }] : []
    })
  const candidates: PrintCandidate[] = [
    { face: null, rank: -1, direction: usageToPart([0, 0, 1], rotation) },
  ]
  faces.forEach(({ face, direction }, rank) => {
    const parallel = candidates.some(
      (other) =>
        Math.abs(other.direction.reduce((sum, value, axis) => sum + value * direction[axis]!, 0)) >
        0.9999,
    )
    if (!parallel) candidates.push({ face, rank, direction })
  })
  return candidates
}

/** With `solid`, the whole part is one region: all nodes can become core nodes. */
export function failureIndices(result: Result, solid: boolean): FailureIndices {
  let wall = 0
  let core = 0
  result.fi.forEach((_, node) => {
    const region = result.nodeRegions[node]
    if (region !== 1) wall = Math.max(wall, result.wallFI[node]!)
    if (region === 1 || result.coreStressComponents) core = Math.max(core, result.coreFI[node]!)
  })
  return { wall, core: solid ? wall : core }
}

/**
 * The estimated safety factor at the infill fraction `next`, from the failure indices at the
 * infill fraction `r`. `m` and `n` are the infill strength and stiffness exponents. Refer to
 * docs/design/0035-print-advice.md.
 */
export function estimateSafety(
  fi: FailureIndices,
  r: number,
  next: number,
  m: number,
  n: number,
  volumes: Volumes,
) {
  const stiffness = (x: number) => volumes.wall + volumes.core * x ** n
  const strength = (x: number) => infillStrength(x, m)
  const core =
    next >= 1
      ? fi.core * strength(r) * r ** -n * (stiffness(r) / stiffness(1))
      : fi.core * (strength(r) / strength(next)) * Math.max(1, next / r) ** n
  const wall = next >= r ? fi.wall : fi.wall * (stiffness(r) / stiffness(next))
  return 1 / Math.max(wall, core)
}

/**
 * The least infill (percent, a 5 % step or the current value) with an estimated safety factor of
 * at least `target`, else the infill with the largest estimate.
 */
export function infillOption(
  fi: FailureIndices,
  current: number,
  target: number,
  m: number,
  n: number,
  volumes: Volumes,
) {
  const options = [...new Set([...STEPS, current])]
    .sort((a, b) => a - b)
    .map((infill) => ({
      infill,
      safetyFactor: estimateSafety(fi, current / 100, infill / 100, m, n, volumes),
    }))
  return (
    options.find((option) => option.safetyFactor >= target) ??
    options.reduce((best, option) => (option.safetyFactor > best.safetyFactor ? option : best))
  )
}

/** The options that reach `target` from the least infill, then the others from the highest estimate. */
export function rankOptions(options: PrintOption[], target: number) {
  const reaches = (option: PrintOption) => Number(option.safetyFactor >= target)
  return [...options].sort(
    (a, b) =>
      reaches(b) - reaches(a) ||
      (reaches(a) ? a.infill - b.infill : 0) ||
      b.safetyFactor - a.safetyFactor ||
      a.infill - b.infill ||
      Number(a.face !== null) - Number(b.face !== null),
  )
}

/** The ranked print options for the current result. `infill` is in percent. */
export function printOptions(
  result: Result,
  candidates: PrintCandidate[],
  values: MaterialValues,
  infill: number,
  target: number,
) {
  const solid = infill >= 100 || result.mesh.coreVolume === 0
  const volumes = solid
    ? { wall: 0, core: 1 }
    : { wall: result.mesh.wallVolume, core: result.mesh.coreVolume }
  const options = candidates.map((candidate) => {
    const evaluated = updateSafety(
      result,
      candidate.direction,
      values.strengthXY,
      values.strengthZ,
      values.shearZ,
      infill / 100,
      values.infillExponent,
    )
    return {
      ...candidate,
      ...infillOption(
        failureIndices(evaluated, solid),
        infill,
        target,
        values.infillExponent,
        values.infillModulusExponent,
        volumes,
      ),
    }
  })
  return rankOptions(options, target)
}

const ORDINALS = ['largest', '2nd largest', '3rd largest']

/** A name of the face of `candidate`, with its axis in the frame of use when it is near one. */
export function faceName(mesh: PartMesh, candidate: PrintCandidate, rotation: Rotation) {
  if (candidate.face === null) return 'the current print direction'
  const normal = partToUsage(meanNormal(mesh, candidate.face).normal, rotation)
  const axis = normal.findIndex((value) => Math.abs(value) >= 0.9)
  const side = axis < 0 ? '' : ` (${normal[axis]! > 0 ? '+' : '−'}${'XYZ'[axis]} side)`
  return `the ${ORDINALS[candidate.rank] ?? `${candidate.rank + 1}th largest`} flat face${side}`
}
