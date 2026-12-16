import { describe, expect, it } from 'vitest'
import {
  deformedResultPoint,
  autoDeformationScale,
  historyMaxima,
  resultColorMap,
  resultGradient,
  safetyMarkerLabel,
  stressScaleTops,
  warpDisplacement,
  type ResultField,
} from './result'

it('uses the largest regional usage for both stress scale tops', () => {
  expect(stressScaleTops(20 / 50, 3 / 10, 50, 10)).toEqual({ k: 0.4, wall: 20, infill: 4 })
})

it('takes the largest values over all the history steps, also before the last step', () => {
  const tension = (value: number) => [value, 0, 0, 0, 0, 0]
  const maxima = historyMaxima({
    scalars: Float64Array.from([0, 0, 0, 0, 1, 3, 40, 0.02, 0.5, 2, 30, 0.01]),
    displacement: new Float32Array(18),
    stress: Float32Array.from([0, 0, 40, 10, 20, 30]),
    stressComponents: new Float32Array(36),
    coreStressComponents: Float32Array.from([0, 0, 25, 2, 10, 5].flatMap(tension)),
    items: [],
  })
  expect(maxima).toMatchObject({ deformation: 3, vonMises: 40, plasticStrain: 0.02 })
  expect(Array.from(maxima.wall)).toEqual([40, 30])
  expect(Array.from(maxima.infill)).toEqual([25, 5])
})

it('labels the weak point with safety factor and cause', () => {
  expect(safetyMarkerLabel({ safetyFactor: 1.55, text: 'layers pull apart' })).toBe(
    'SF 1.6, layers pull apart',
  )
})

describe('resultColorMap', () => {
  it.each([
    ['stress', [13, 8, 135], [240, 249, 33]],
    ['deformation', [13, 8, 135], [240, 249, 33]],
    ['safetyFactor', [0, 104, 55], [165, 0, 38]],
    ['plasticStrain', [13, 8, 135], [240, 249, 33]],
  ] as [ResultField, number[], number[]][])(
    'uses the legend colors for %s',
    (field, first, last) => {
      const map = resultColorMap(field)
      expect(map).toHaveLength(256 * 3)
      expect(Array.from(map.slice(0, 3))).toEqual(first)
      expect(Array.from(map.slice(-3))).toEqual(last)
    },
  )

  it('interpolates between legend stops', () => {
    const map = resultColorMap('deformation')
    expect(Array.from(map.slice(128 * 3, 129 * 3))).toEqual([204, 72, 119])
  })

  it('uses yellow at the middle of the safety factor range', () => {
    const map = resultColorMap('safetyFactor')
    expect(Array.from(map.slice(128 * 3, 129 * 3))).toEqual([255, 255, 191])
  })

  it('interpolates SF 1 at two thirds of the color map', () => {
    const map = resultColorMap('safetyFactor')
    const position = (1 / 1.5) * 256
    const lower = Math.floor(position)
    const fraction = position - lower
    const color = [0, 1, 2].map((channel) =>
      Math.round(
        map[lower * 3 + channel]! * (1 - fraction) + map[(lower + 1) * 3 + channel]! * fraction,
      ),
    )
    expect(color).toEqual([253, 191, 111])
  })

  it('puts the three safety band limits at SF 2 and SF 1', () => {
    const boundaries = Array.from(
      resultGradient('safetyFactor', 3).matchAll(/([\d.]+)%/g),
      (match) => Number(match[1]),
    )
    expect(boundaries).toEqual([0, 100 / 3, 100 / 3, 200 / 3, 200 / 3, 100])
    const maximumFI = 1.5
    expect(1 / ((boundaries[1]! / 100) * maximumFI)).toBeCloseTo(2)
    expect(1 / ((boundaries[3]! / 100) * maximumFI)).toBeCloseTo(1)
  })
})

it('uses permanent displacement for plastic warp and no warp when it is missing', () => {
  const displacement = new Float32Array([1, 2, 3])
  const permanentDisplacement = new Float32Array([4, 5, 6])
  const stress = new Float32Array()
  const deformation = new Float32Array()
  const safetyFactor = new Float32Array()
  const fields = { displacement, permanentDisplacement, stress, safetyFactor, deformation }

  expect(warpDisplacement(fields, 'plasticStrain')).toBe(permanentDisplacement)
  expect(warpDisplacement(fields, 'stress')).toBe(displacement)
  expect(warpDisplacement(fields, 'deformation')).toBe(displacement)
  expect(warpDisplacement({ displacement }, 'plasticStrain')).toEqual(new Float32Array(3))
})

it('moves surface and interior result points by scaled volume displacement', () => {
  const volumeDisplacement = new Float32Array(30)
  volumeDisplacement.set([5, -1, 2], 7 * 3)
  volumeDisplacement.set([-2, 4, 1], 9 * 3)
  const result = { volumeDisplacement }
  expect(deformedResultPoint(result, [10, 20, 30], 9, 2)).toEqual([6, 28, 32])
  expect(deformedResultPoint(result, [10, 20, 30], 9, 3)).toEqual([4, 32, 33])
  expect(deformedResultPoint(result, [10, 20, 30], 7, 2)).toEqual([20, 18, 34])
  expect(deformedResultPoint(result, [10, 20, 30], 7, 3)).toEqual([25, 17, 36])
  expect(deformedResultPoint(result, [10, 20, 30], 9, 2, 'plasticStrain')).toEqual([10, 20, 30])
  const volumePermanentDisplacement = new Float32Array(30)
  volumePermanentDisplacement.set([1, 0, -1], 9 * 3)
  expect(
    deformedResultPoint(
      { volumeDisplacement, volumePermanentDisplacement },
      [10, 20, 30],
      9,
      2,
      'plasticStrain',
    ),
  ).toEqual([12, 20, 28])
})

describe('autoDeformationScale', () => {
  const positions = new Float32Array([0, 0, 0, 300, 400, 0])

  it('draws the maximum displacement nearest to 5% of the diagonal with an integer scale', () => {
    expect(autoDeformationScale(positions, new Float32Array([5, 0, 0, 0, 2, 0]))).toBe(5)
    expect(autoDeformationScale(positions, new Float32Array([0, 2, 0]))).toBe(13)
  })

  it('uses displacement magnitude, not one component', () => {
    expect(autoDeformationScale(positions, new Float32Array([3, 4, 0]))).toBe(5)
  })

  it('clamps the scale to the slider range', () => {
    expect(autoDeformationScale(positions, new Float32Array([1, 0, 0]))).toBe(20)
    expect(autoDeformationScale(positions, new Float32Array([100, 0, 0]))).toBe(1)
  })

  it('returns 1 when the displacement is zero', () => {
    expect(autoDeformationScale(positions, new Float32Array(6))).toBe(1)
  })
})
