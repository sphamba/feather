import { expect, it } from 'vitest'
import {
  axisRotation,
  clampDegrees,
  identityRotation,
  interpolateRotation,
  partToUsage,
  rotationBetween,
  turnRotation,
  usageBounds,
} from './orientation'

it('pre-multiplies positive and negative right-handed turns', () => {
  const positive = turnRotation(axisRotation(0, 90), 2, 90)
  expect(partToUsage([1, 0, 0], positive)[0]).toBeCloseTo(0)
  expect(partToUsage([1, 0, 0], positive)[1]).toBeCloseTo(1)
  expect(partToUsage([0, 1, 0], positive)[2]).toBeCloseTo(1)

  const negative = turnRotation(identityRotation(), 2, -90)
  expect(partToUsage([1, 0, 0], negative)[0]).toBeCloseTo(0)
  expect(partToUsage([1, 0, 0], negative)[1]).toBeCloseTo(-1)
})

it('makes the shortest rotation between directions', () => {
  const rotation = rotationBetween([0, 1, 0], [0, 0, -1])
  const placed = partToUsage([0, 1, 0], rotation)
  expect(placed[0]).toBeCloseTo(0)
  expect(placed[1]).toBeCloseTo(0)
  expect(placed[2]).toBeCloseTo(-1)
  expect(rotationBetween([0, 1, 0], [0, 1, 0])).toEqual(identityRotation())

  const opposite = rotationBetween([0, 0, 1], [0, 0, -1])
  expect(partToUsage([0, 0, 1], opposite)[2]).toBeCloseTo(-1)
})

it('interpolates the full rotation including plate spin', () => {
  const end = turnRotation(identityRotation(), 2, 90)
  const halfway = interpolateRotation(identityRotation(), end, 0.5)
  expect(partToUsage([1, 0, 0], halfway)[0]).toBeCloseTo(Math.SQRT1_2)
  expect(partToUsage([1, 0, 0], halfway)[1]).toBeCloseTo(Math.SQRT1_2)
  expect(interpolateRotation(identityRotation(), end, 0)).toEqual(identityRotation())
  expect(interpolateRotation(identityRotation(), end, 1)).toEqual(end)
})

it('interpolates along the shorter path for turns above 180 degrees', () => {
  const halfway = interpolateRotation(identityRotation(), axisRotation(2, 270), 0.5)
  expect(partToUsage([1, 0, 0], halfway)[0]).toBeCloseTo(Math.SQRT1_2)
  expect(partToUsage([1, 0, 0], halfway)[1]).toBeCloseTo(-Math.SQRT1_2)
})

it('computes exact bounds from rotated vertices', () => {
  const [lo, hi] = usageBounds([1, 0, 0, 0, 2, 0, 0, 0, 0], axisRotation(2, 45))
  expect(lo[0]).toBeCloseTo(-Math.SQRT2)
  expect(hi[0]).toBeCloseTo(1 / Math.SQRT2)
  expect(lo[1]).toBeCloseTo(0)
  expect(hi[1]).toBeCloseTo(Math.SQRT2)
})

it('clamps turn angles and recovers the default from non-finite input', () => {
  expect(clampDegrees(200)).toBe(180)
  expect(clampDegrees(-200)).toBe(-180)
  expect(clampDegrees(-45)).toBe(-45)
  expect(clampDegrees(Number.NaN)).toBe(90)
  expect(clampDegrees(Infinity)).toBe(90)
})
