import { expect, it } from 'vitest'
import { Camera } from './camera'
import { boxDimensions, gizmoAxes } from './overlay'

it('moves each dimension line in part space by 5% of the largest side', () => {
  const lines = boxDimensions([10, 20, 30], [110, 60, 90])

  expect(lines).toEqual([
    { from: [10, 15, 25], to: [110, 15, 25], middle: [60, 15, 25] },
    { from: [5, 20, 25], to: [5, 60, 25], middle: [5, 40, 25] },
    { from: [5, 15, 30], to: [5, 15, 90], middle: [5, 15, 60] },
  ])
})

it('does not modify the bounding-box inputs', () => {
  const lo: [number, number, number] = [1, 2, 3]
  const hi: [number, number, number] = [4, 6, 8]

  boxDimensions(lo, hi)

  expect(lo).toEqual([1, 2, 3])
  expect(hi).toEqual([4, 6, 8])
})

it('projects usage axes and labels with the original camera view', () => {
  const view = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 10, 20, 30, 1])
  expect(gizmoAxes(view)[0]).toEqual({ x: 64, y: 40, labelX: 72, labelY: 40 })
  expect(gizmoAxes(view)[1]).toEqual({ x: 40, y: 16, labelX: 40, labelY: 8 })
})

it('aligns gizmo X with world +X after a 90 degree vertical camera turn', () => {
  const camera = new Camera()
  camera.yaw += Math.PI / 2
  const origin = camera.project([0, 0, 0], 600, 600)
  const worldX = camera.project([1, 0, 0], 600, 600)
  const gizmoX = gizmoAxes(camera.view())[0]!
  const projected = [worldX.x - origin.x, worldX.y - origin.y]
  const gizmo = [gizmoX.x - 40, gizmoX.y - 40]
  const projectedLength = Math.hypot(...projected)
  const gizmoLength = Math.hypot(...gizmo)

  expect(gizmo[0]! / gizmoLength).toBeCloseTo(projected[0]! / projectedLength)
  expect(gizmo[1]! / gizmoLength).toBeCloseTo(projected[1]! / projectedLength)
})
