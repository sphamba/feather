import { expect, it } from 'vitest'
import type { SolutionData } from '@/core'
import { identityRotation } from '@/orientation'
import { historyCurves, resultAt, resultStep, solutionHistory, stepAt } from './history'
import type { Result } from './safety'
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
    historyDisplacement: Float32Array.from({ length: steps * 6 }, (_, i) => (i % 3 === 2 ? 2 : 0)),
    historyStress: Float32Array.from({ length: steps * 2 }, () => 30),
    historyStressComponents: new Float32Array(steps * 12).fill(30),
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

it('interpolates the fields, the maxima and the reactions between the steps', () => {
  const history = solutionHistory(
    solution([1, 2, 30, 0], { historyReactions: Float64Array.of(0, 0, -12) }),
    [moved],
    [],
    identityRotation(),
  )!
  const result = {
    surfaceNodes: Uint32Array.of(0, 2),
    nodeRegions: new Uint8Array(3),
    nodePositions: Float32Array.of(0, 0, 0, 1, 0, 0, 2, 0, 0),
    coreStressComponents: new Float32Array(),
    reactions: [{ id: 9, force: [0, 0, -12] }],
    fields: {},
    history,
  } as unknown as Result
  const shown = resultAt(result, 0.25, 10)
  expect(shown.loadFraction).toBe(0.25)
  expect(shown.maxDeformation).toBe(0.5)
  expect(shown.maxVonMises).toBe(7.5)
  expect(shown.maxDeformationNode).toBe(0)
  expect(shown.fields.displacement).toEqual(Float32Array.of(0, 0, 0.05, 0, 0, 0.05))
  expect([...shown.fields.deformation]).toEqual([0.5, 0.5])
  expect([...shown.fields.stress]).toEqual([7.5, 7.5])
  expect(shown.volumeDisplacement).toEqual(Float32Array.of(0, 0, 0.05, 0, 0, 0, 0, 0, 0.05))
  expect([...shown.stressComponents.subarray(6, 12)]).toEqual([0, 0, 0, 0, 0, 0])
  expect(shown.stressComponents[12]).toBe(7.5)
  expect(shown.reactions).toEqual([{ id: 9, force: [0, 0, -3] }])
  expect(shown.deformationGradients).toBeUndefined()
})
