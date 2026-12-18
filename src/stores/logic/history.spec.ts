import { expect, it } from 'vitest'
import type { SolutionData } from '@/engine/core'
import { identityRotation } from '@/model/orientation'
import { historyCurves, resultAt, resultStep, solutionHistory, stepAt } from './history'
import { findWeakPoints, updateSafety, type Result } from './safety'
import type { Load } from './supports'

const force: Load = {
  id: 7,
  kind: 'force',
  target: { type: 'face', ids: [0] },
  unit: 'N',
  vector: [0, 0, 40],
}
const moved: Load = {
  id: 9,
  kind: 'displacement',
  target: { type: 'face', ids: [1] },
  unit: 'mm',
  vector: [0, 0, -0.2],
  others: 'free',
}

const solution = (scalars: number[], extra: Partial<SolutionData> = {}) => {
  const steps = scalars.length / 4
  return {
    historyScalars: Float64Array.from(scalars),
    historyDisplacement: Float32Array.from({ length: steps * 9 }, (_, i) => (i % 3 === 2 ? 2 : 0)),
    historyStress: Float32Array.from({ length: steps * 3 }, (_, i) => [30, 90, 60][i % 3]!),
    historyStressComponents: Float32Array.from(
      { length: steps * 18 },
      (_, i) => [30, 90, 60][Math.floor(i / 6) % 3]!,
    ),
    historyCoreStressComponents: new Float32Array(),
    historyPlasticStrain: new Float32Array(),
    historyLoads: new Float64Array(),
    historyReactions: new Float64Array(),
    ...extra,
  } as SolutionData
}

it('starts a linear history at zero load and gives a straight curve to the result', () => {
  const history = solutionHistory(
    solution([1, 2, 30, 0], {
      historyLoads: Float64Array.of(0, 0, 1, 0, 0, 30, 0, 0, 2, 0, 0, 10),
    }),
    [force],
    [7, 7],
    identityRotation(),
  )!
  expect([...history.scalars]).toEqual([0, 0, 0, 0, 1, 2, 30, 0])
  expect([...history.displacement.subarray(0, 6)]).toEqual([0, 0, 0, 0, 0, 0])
  expect(resultStep(history, 1)).toBe(1)
  expect(historyCurves(history, 1)).toEqual([
    {
      id: 7,
      reaction: false,
      points: [
        [0, 0],
        [1.5, 40],
      ],
    },
  ])
})

it('gives the reaction curve of a displacement along its direction, also for the unload steps', () => {
  const history = solutionHistory(
    solution([0.5, 0.1, 10, 0, 1, 0.2, 20, 0.01, 0, 0.05, 5, 0.01], {
      historyReactions: Float64Array.of(0, 0, -10, 0, 0, -12, 0, 0, 0),
    }),
    [moved],
    [],
    identityRotation(),
  )!
  expect(resultStep(history, 1)).toBe(2)
  const [curve] = historyCurves(history, 1)
  expect(curve!.reaction).toBe(true)
  expect(curve!.points.map((point) => point.map((value) => +value.toFixed(9)))).toEqual([
    [0, 0],
    [0.1, 10],
    [0.2, 12],
    [0, 0],
  ])
  expect(stepAt(history, 2.5)).toEqual([2, 0.5])
  expect(stepAt(history, 3)).toEqual([2, 1])
})

it('puts the result at the end of a load path that goes down and up again', () => {
  const fractions = [0.5, 0.8, 0.4, 1, 0.5, 0]
  const history = solutionHistory(
    solution(
      fractions.flatMap((fraction) => [fraction, fraction, 10, 0]),
      {
        historyReactions: new Float64Array(18),
      },
    ),
    [moved],
    [],
    identityRotation(),
  )!
  expect(resultStep(history, 1)).toBe(4)
  expect(resultStep(history, 0.4)).toBe(3)
  expect(historyCurves(history, 1)[0]!.points).toHaveLength(7)
})

it('interpolates the volume fields, the maxima and the load and support reactions between the steps', () => {
  const history = solutionHistory(
    solution([1, 2, 30, 0], {
      historyReactions: Float64Array.of(0, 0, -12),
      historySupportReactions: Float64Array.of(0, 0, 12),
    }),
    [moved],
    [],
    identityRotation(),
    [3],
  )!
  const result = {
    surfaceNodes: Uint32Array.of(0, 2),
    nodeRegions: new Uint8Array(3),
    nodePositions: Float32Array.of(0, 0, 0, 1, 0, 0, 2, 0, 0),
    reactions: [
      { id: 9, force: [0, 0, -12] },
      { id: 3, force: [0, 0, 12] },
    ],
    fields: {},
    history,
  } as unknown as Result
  const shown = resultAt(result, 0.25, 10)
  expect(shown.loadFraction).toBe(0.25)
  expect(shown.maxDeformation).toBe(0.5)
  expect(shown.maxVonMises).toBe(7.5)
  expect(shown.maxDeformationNode).toBe(0)
  expect(shown.maxVonMisesAt).toEqual([2, 0, 0])
  expect(shown.fields.displacement).toEqual(Float32Array.of(0, 0, 0.05, 0, 0, 0.05))
  expect([...shown.fields.deformation]).toEqual([0.5, 0.5])
  expect([...shown.fields.stress]).toEqual([7.5, 15])
  expect(shown.volumeDisplacement).toEqual(Float32Array.of(0, 0, 0.05, 0, 0, 0.05, 0, 0, 0.05))
  expect([...shown.stressComponents]).toEqual(
    [7.5, 22.5, 15].flatMap((value) => Array<number>(6).fill(value)),
  )
  expect(shown.reactions).toEqual([
    { id: 9, force: [0, 0, -3] },
    { id: 3, force: [0, 0, 3] },
  ])
  expect(shown.deformationGradients).toBeUndefined()
  const safe = updateSafety(shown, [0, 0, 1], 50, 30, 20)
  expect(findWeakPoints(safe, 1, 0.5).map((point) => point.node)).toEqual([1])
  expect(resultAt(result, 1, 10).volumeDisplacement[5]).toBeCloseTo(0.2, 6)
})
