import { chartTicks } from '@/components/charts/LineChart.vue'
import type { MaterialValues } from '@/stores/project'

const x = (strain: number) => 100 * strain

export function materialCurves(m: MaterialValues) {
  const yieldStrain = m.yield / m.E
  const tangent = (m.E * m.hardening) / (m.E + m.hardening)
  const highestStrength = Math.max(m.strengthXY, m.strengthZ)
  let strengthStrain = yieldStrain
  if (m.yield >= highestStrength) strengthStrain = highestStrength / m.E
  else if (m.hardening > 0) strengthStrain = yieldStrain + (highestStrength - m.yield) / tangent

  const target = 1.5 * Math.max(yieldStrain, strengthStrain)
  const xTicks = chartTicks(0, 100 * target)
  const endStrain = xTicks[xTicks.length - 1]! / 100
  const stress = (strain: number) =>
    strain <= yieldStrain ? m.E * strain : m.yield + tangent * (strain - yieldStrain)
  return {
    target,
    strengthStrain,
    reachesStrength: m.yield >= highestStrength || m.hardening > 0,
    xTicks,
    yTicks: chartTicks(0, Math.max(highestStrength, m.yield, stress(endStrain))),
    model: [
      { x: 0, y: 0 },
      { x: x(yieldStrain), y: m.yield },
      { x: x(endStrain), y: stress(endStrain) },
    ],
    linear: [
      { x: 0, y: 0 },
      { x: x(endStrain), y: m.E * endStrain },
    ],
    yieldPoint: { x: x(yieldStrain), y: m.yield },
  }
}
