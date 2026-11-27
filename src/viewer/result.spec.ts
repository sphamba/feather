import { describe, expect, it } from 'vitest'
import { deformationScale, resultColorMap, type ResultField } from './result'

describe('resultColorMap', () => {
  it.each([
    ['stress', [30, 158, 106], [211, 58, 44]],
    ['bend', [238, 242, 255], [26, 51, 166]],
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
    const map = resultColorMap('bend')
    expect(Array.from(map.slice(127 * 3, 128 * 3))).toEqual([125, 147, 236])
  })
})

describe('deformationScale', () => {
  const positions = new Float32Array([0, 0, 0, 3, 4, 0])

  it('makes the maximum displacement 5% of the diagonal at scale 5', () => {
    expect(deformationScale(positions, new Float32Array([1, 0, 0, 0, 2, 0]), 5)).toBe(0.125)
    expect(deformationScale(positions, new Float32Array([1, 0, 0, 0, 2, 0]), 10)).toBe(0.25)
  })

  it('uses displacement magnitude, not one component', () => {
    expect(deformationScale(positions, new Float32Array([3, 4, 0]), 5)).toBe(0.05)
  })

  it('returns zero when the displacement is zero', () => {
    expect(deformationScale(positions, new Float32Array(6), 5)).toBe(0)
  })
})
