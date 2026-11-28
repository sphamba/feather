import { expect, it } from 'vitest'
import { Camera } from './camera'
import { boxDimensions, gizmoAxes } from './overlay'

const point = (x: number, y: number) => ({ x, y, visible: true })

it('offsets dimensions outward in screen pixels and places labels beyond the lines', () => {
  const [line] = boxDimensions(
    [{ from: point(100, 100), to: point(200, 100), middle: point(150, 100) }],
    point(150, 150),
  )

  expect(line).toEqual({
    from: point(100, 84),
    to: point(200, 84),
    middle: point(150, 72),
    extensions: [
      { from: point(100, 100), to: point(100, 84) },
      { from: point(200, 100), to: point(200, 84) },
    ],
  })
})

it('keeps dimension and label padding constant when the projected box scale changes', () => {
  for (const scale of [0.25, 4]) {
    const [line] = boxDimensions(
      [
        {
          from: point(100 * scale, 100 * scale),
          to: point(200 * scale, 100 * scale),
          middle: point(150 * scale, 100 * scale),
        },
      ],
      point(150 * scale, 150 * scale),
    )
    expect(Math.hypot(line!.from.x - 100 * scale, line!.from.y - 100 * scale)).toBeCloseTo(16)
    expect(Math.hypot(line!.middle.x - 150 * scale, line!.middle.y - 100 * scale)).toBeCloseTo(28)
  }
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
