import { expect, it } from 'vitest'
import type { MaterialValues } from '@/stores/project'
import { materialCurves } from './material-chart'

const material = (values: Partial<MaterialValues> = {}): MaterialValues => ({
  E: 100,
  nu: 0.3,
  Ez: 100,
  nuZ: 0.3,
  Gxz: 38,
  density: 1000,
  yield: 10,
  hardening: 100,
  strengthXY: 20,
  strengthZ: 10,
  shearZ: 6.4,
  infillExponent: 1.89,
  infillModulusExponent: 1.37,
  ...values,
})

const last = <T>(values: T[]) => values[values.length - 1]!

it('uses the yield strain and post-yield tangent for both model branches', () => {
  const curves = materialCurves(material())
  const yieldStrain = 10 / 100
  const tangent = (100 * 100) / (100 + 100)

  expect(curves.yieldPoint).toEqual({ x: 100 * yieldStrain, y: 10 })
  expect(curves.model[0]).toEqual({ x: 0, y: 0 })
  expect(curves.model[1]).toEqual({ x: 100 * yieldStrain, y: 100 * yieldStrain })
  expect(curves.model[2]!.y).toBeCloseTo(10 + tangent * (0.6 - yieldStrain))
  expect(curves.linear[1]).toEqual({ x: 60, y: 100 * 0.6 })
})

it.each([
  ['strengthXY above strengthZ', 20, 10],
  ['strengthZ above strengthXY', 10, 20],
  ['equal strengths', 20, 20],
])('finds the strength intersection with %s', (_name, strengthXY, strengthZ) => {
  const curves = materialCurves(material({ strengthXY, strengthZ }))
  const yieldStrain = 0.1
  const strengthStrain = yieldStrain + (20 - 10) / 50

  expect(curves.strengthStrain).toBeCloseTo(strengthStrain)
  expect(curves.target).toBeCloseTo(1.5 * Math.max(yieldStrain, strengthStrain))
  expect(curves.reachesStrength).toBe(true)
})

it('keeps yield in range when yield is above both strengths', () => {
  const curves = materialCurves(material({ yield: 40, strengthXY: 20, strengthZ: 30 }))

  expect(curves.strengthStrain).toBeCloseTo(30 / 100)
  expect(curves.target).toBeCloseTo(1.5 * Math.max(40 / 100, 30 / 100))
  expect(curves.reachesStrength).toBe(true)
  expect(curves.yieldPoint.x).toBe(40)
  expect(last(curves.xTicks)).toBeGreaterThanOrEqual(curves.yieldPoint.x)
})

it('uses the yield range fallback and a horizontal branch with zero hardening', () => {
  const curves = materialCurves(material({ hardening: 0, strengthXY: 20, strengthZ: 30 }))

  expect(curves.strengthStrain).toBe(curves.yieldPoint.x / 100)
  expect(curves.target).toBeCloseTo(1.5 * (10 / 100))
  expect(curves.reachesStrength).toBe(false)
  const end = last(curves.xTicks)
  expect(end).toBeGreaterThanOrEqual(15)
  expect(last(curves.model)).toEqual({ x: end, y: 10 })
  expect(curves.model[1]!.y).toBe(10)
  expect(last(curves.linear)).toEqual({ x: end, y: end })
  expect(last(curves.yTicks)).toBe(30)
})

it('converts strain to percent, rounds the endpoint, and excludes linear stress from y', () => {
  const curves = materialCurves(material({ E: 1000 }))
  const yieldStrain = 10 / 1000
  const tangent = (1000 * 100) / 1100
  const strengthStrain = yieldStrain + (20 - 10) / tangent

  expect(curves.target).toBeCloseTo(1.5 * strengthStrain)
  expect(curves.xTicks).toEqual([0, 5, 10, 15, 20])
  expect(last(curves.model).x).toBe(20)
  expect(last(curves.model).y).toBeCloseTo(10 + tangent * (0.2 - yieldStrain))
  expect(last(curves.linear)).toEqual({ x: 20, y: 200 })
  expect(last(curves.yTicks)).toBe(30)
})

it('does not scale solid strengths or curves with an input infill value', () => {
  const curves = materialCurves(material())
  const lowInfill = { ...material(), infill: 5 }
  const fullInfill = { ...material(), infill: 100 }
  expect(materialCurves(lowInfill)).toEqual(curves)
  expect(materialCurves(fullInfill)).toEqual(curves)
})
