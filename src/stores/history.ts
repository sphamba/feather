import type { SolutionData } from '@/core'
import { partToUsage, type Rotation, type Vector3 } from '@/orientation'
import type { Result, StressResult } from './safety'
import type { Load } from './supports'

/** The mean displacement in mm of the nodes of a load item and its force in N on the part, 3 values per step, in the usage frame. */
export interface HistoryItem {
  id: number
  /** True for a displacement item: the force is its reaction. */
  reaction: boolean
  displacement: number[]
  force: number[]
}

/** The converged load steps of a solve, from zero load. The node values are in the part frame. */
export interface LoadHistory {
  /** The load fraction, the maximum deformation, von Mises stress and plastic strain, 4 values per step. */
  scalars: Float64Array
  /** The displacement in mm, 3 values per node per step. */
  displacement: Float32Array
  stress: Float32Array
  stressComponents: Float32Array
  coreStressComponents?: Float32Array
  plasticStrain?: Float32Array
  items: HistoryItem[]
  /** The force in N that each support item applies to the part, 3 values per step, in the usage frame. */
  supports?: { id: number; force: number[] }[]
  /** True for a file of format 1.4.0 or older: the node fields are 0 inside the part. */
  surface?: boolean
}

export interface HistoryCurve {
  id: number
  reaction: boolean
  /** The displacement in mm and the force in N along the item direction, for each step. */
  points: [number, number][]
}

export const stepCount = (history: LoadHistory) => history.scalars.length / 4

/** The step at the result: the last step at its load fraction. The unload steps come after it. */
export function resultStep(history: LoadHistory, loadFraction: number) {
  let step = stepCount(history) - 1
  while (step > 0 && history.scalars[step * 4] !== loadFraction) step--
  return step
}

/** The history of a solution, with a zero load step first. `loadItems` has the load id of each core load, `supportIds` the id of each support item of the core. */
export function solutionHistory(
  solution: SolutionData,
  loads: Load[],
  loadItems: number[],
  rotation: Rotation,
  supportIds: number[] = [],
): LoadHistory | undefined {
  const raw = solution.historyScalars
  if (!raw?.length) return undefined
  const steps = raw.length / 4
  const zero = raw[0]! > 0 ? 1 : 0
  const from0 = <T extends Float32Array | Float64Array>(values: T): T => {
    const size = values.length / steps
    const out = new (values.constructor as new (length: number) => T)(size * (steps + zero))
    out.set(values, size * zero)
    return out
  }
  const optional = (values?: Float32Array) => (values?.length ? from0(values) : undefined)
  const scalars = from0(raw)
  const loadValues = from0(solution.historyLoads ?? new Float64Array())
  const reactions = from0(solution.historyReactions ?? new Float64Array())
  const supportForces = from0(solution.historySupportReactions ?? new Float64Array())
  const displacements = loads.filter((load) => load.kind === 'displacement')
  const all = steps + zero
  const usage = (values: ArrayLike<number>) =>
    partToUsage(Array.from(values) as Vector3, rotation) as number[]
  const items = loads.map((load): HistoryItem => {
    const step = (s: number) => {
      if (load.kind === 'displacement') {
        const item = displacements.indexOf(load)
        return {
          displacement: load.vector.map((value) => value * scalars[s * 4]! || 0),
          force: usage(reactions.subarray((s * displacements.length + item) * 3).slice(0, 3)),
        }
      }
      const group = loadItems.flatMap((id, k) => (id === load.id ? [k] : []))
      const sum = (offset: number) =>
        [0, 1, 2].map((axis) =>
          group.reduce(
            (total, k) => total + loadValues[(s * loadItems.length + k) * 6 + offset + axis]!,
            0,
          ),
        )
      return {
        displacement: usage(sum(0).map((value) => value / group.length)),
        force: usage(sum(3)),
      }
    }
    const values = Array.from({ length: all }, (_, s) => step(s))
    return {
      id: load.id,
      reaction: load.kind === 'displacement',
      displacement: values.flatMap((value) => value.displacement),
      force: values.flatMap((value) => value.force),
    }
  })
  const size = supportForces.length / all
  const supports = supportIds.flatMap((id, item) =>
    3 * item + 3 > size
      ? []
      : [
          {
            id,
            force: Array.from({ length: all }, (_, s) =>
              usage(supportForces.subarray(s * size + 3 * item, s * size + 3 * item + 3)),
            ).flat(),
          },
        ],
  )
  return {
    scalars,
    displacement: from0(solution.historyDisplacement!),
    stress: from0(solution.historyStress!),
    stressComponents: from0(solution.historyStressComponents!),
    coreStressComponents: optional(solution.historyCoreStressComponents),
    plasticStrain: optional(solution.historyPlasticStrain),
    items,
    supports,
  }
}

/** The force-displacement curve of each item, along the force at the result, or along the displacement of a displacement item. */
export function historyCurves(history: LoadHistory, loadFraction: number): HistoryCurve[] {
  const peak = resultStep(history, loadFraction)
  const at = (values: number[], step: number) => values.slice(step * 3, step * 3 + 3)
  return history.items.flatMap((item) => {
    const direction = at(item.reaction ? item.displacement : item.force, peak)
    const length = Math.hypot(...direction)
    if (!length) return []
    const along = (values: number[], step: number) =>
      at(values, step).reduce((sum, value, axis) => sum + (value * direction[axis]!) / length, 0)
    const points = Array.from(
      { length: stepCount(history) },
      (_, step) => [along(item.displacement, step), along(item.force, step)] as [number, number],
    )
    return [{ id: item.id, reaction: item.reaction, points }]
  })
}

/** The step before `time` and the weight of the step after it. */
export function stepAt(history: LoadHistory, time: number): [number, number] {
  const step = Math.max(0, Math.min(Math.floor(time), stepCount(history) - 2))
  return [step, Math.min(1, time - step)]
}

export function lerp(values: ArrayLike<number>, size: number, step: number, weight: number) {
  const out = new Float32Array(size)
  for (let k = 0; k < size; k++)
    out[k] = values[step * size + k]! * (1 - weight) + values[(step + 1) * size + k]! * weight
  return out
}

export const gather = (values: Float32Array, nodes: Uint32Array, size: number) => {
  const out = new Float32Array(nodes.length * size)
  nodes.forEach((node, i) => out.set(values.subarray(node * size, node * size + size), i * size))
  return out
}

/** The result at a time between the steps, with linear interpolation. `scale` is the part unit in mm. */
export function resultAt(result: Result, time: number, scale: number): StressResult {
  const history = result.history!
  const [step, weight] = stepAt(history, time)
  const nodes = result.surfaceNodes
  const count = result.nodeRegions.length
  const volume = (values: Float32Array, size: number) => lerp(values, count * size, step, weight)
  const scalar = (index: number) =>
    history.scalars[step * 4 + index]! * (1 - weight) +
    history.scalars[step * 4 + 4 + index]! * weight
  const millimeters = volume(history.displacement, 3)
  const volumeDisplacement = millimeters.map((value) => value / scale)
  const deformation = Float32Array.from(nodes, (node) =>
    Math.hypot(millimeters[node * 3]!, millimeters[node * 3 + 1]!, millimeters[node * 3 + 2]!),
  )
  const stress = gather(volume(history.stress, 1), nodes, 1)
  const volumePlasticStrain = history.plasticStrain && volume(history.plasticStrain, 1)
  const largest = (values: Float32Array) => {
    let best = 0
    values.forEach((value, k) => value > values[best]! && (best = k))
    const node = nodes[best] ?? 0
    return [node, Array.from(result.nodePositions.subarray(node * 3, node * 3 + 3))] as const
  }
  const [maxDeformationNode, maxDeformationAt] = largest(deformation)
  const [, maxVonMisesAt] = largest(stress)
  return {
    ...result,
    stressComponents: volume(history.stressComponents, 6),
    coreStressComponents: history.coreStressComponents
      ? volume(history.coreStressComponents, 6)
      : result.coreStressComponents,
    volumeDisplacement,
    volumePlasticStrain,
    deformationGradients: undefined,
    coreDeformationGradients: undefined,
    loadFraction: scalar(0),
    maxDeformation: scalar(1),
    maxDeformationAt: maxDeformationAt as Vector3,
    maxDeformationNode,
    maxVonMises: scalar(2),
    maxVonMisesAt: maxVonMisesAt as Vector3,
    maxPlasticStrain: scalar(3),
    reactions: result.reactions?.map(({ id, force }) => {
      const values = [...history.items, ...(history.supports ?? [])].find((item) => item.id === id)
      return {
        id,
        force: values ? (Array.from(lerp(values.force, 3, step, weight)) as Vector3) : force,
      }
    }),
    fields: {
      ...result.fields,
      displacement: gather(volumeDisplacement, nodes, 3),
      deformation,
      stress,
      plasticStrain: volumePlasticStrain && gather(volumePlasticStrain, nodes, 1),
    },
  }
}
