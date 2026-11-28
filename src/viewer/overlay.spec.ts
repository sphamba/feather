import { expect, it } from 'vitest'
import { gizmoAxes } from './overlay'

it('projects usage axes and labels with the original camera view', () => {
  const view = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 10, 20, 30, 1])
  expect(gizmoAxes(view)[0]).toEqual({ x: 64, y: 40, labelX: 72, labelY: 40 })
  expect(gizmoAxes(view)[1]).toEqual({ x: 40, y: 16, labelX: 40, labelY: 8 })
})
