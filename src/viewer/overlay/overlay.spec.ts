import { expect, it } from 'vitest'
import { Camera } from '@/viewer/camera'
import {
  chooseDimension,
  dimensionFade,
  dimensionPoints,
  gizmoAxes,
  type DimensionChoice,
} from './overlay'

const box = [
  [0, 0, 0],
  [100, 40, 60],
]

function look(yaw: number, pitch: number) {
  const camera = new Camera()
  camera.aspect = 1.5
  camera.fit(box[0]!, box[1]!)
  camera.yaw = (yaw * Math.PI) / 180
  camera.pitch = (pitch * Math.PI) / 180
  const view = camera.view()
  const back = [view[2]!, view[6]!, view[10]!]
  const eye = camera.target.map((value, axis) => value + back[axis]! * camera.dist)
  const project = (point: number[]) => camera.project(point, 900, 600)
  return {
    back,
    choose: (axis: number, previous?: DimensionChoice) =>
      chooseDimension(box, axis, eye, project, previous),
  }
}

it('puts each dimension on the nearest outline edge with an outward offset', () => {
  expect(look(-90, 30).choose(0)).toMatchObject({ edge: 0, along: 1 })
  expect(look(-90, -30).choose(0)).toMatchObject({ edge: 2, along: 1 })

  const back = look(135, 30)
  expect(back.choose(2)).toMatchObject({ edge: 0, along: 0 })
  const [, , arrow0] = dimensionPoints(box, 2, back.choose(2), 10)
  expect(arrow0).toEqual([-10, 0, 0])
})

it('keeps the previous edge while it is nearly as near', () => {
  const previous = look(-61, 30).choose(0)
  expect(previous).toMatchObject({ edge: 0 })
  expect(look(-58, 30).choose(0)).toMatchObject({ edge: 3 })

  expect(look(-58, 30).choose(0, previous)).toMatchObject({ edge: 0 })
  expect(look(-50, 30).choose(0, previous)).toMatchObject({ edge: 3 })
})

it('keeps the previous offset axis on the same edge near a switch angle', () => {
  const previous = look(-33, 30).choose(2)
  expect(previous).toMatchObject({ edge: 3, along: 0 })
  expect(look(-27, 30).choose(2)).toMatchObject({ edge: 3, along: 1 })

  expect(look(-27, 30).choose(2, previous)).toMatchObject({ edge: 3, along: 0 })
  expect(look(-15, 30).choose(2, previous)).toMatchObject({ edge: 3, along: 1 })
})

it('extends the extension lines past the arrow by 30% of the gap', () => {
  const [edge0, edge1, arrow0, arrow1, end0, end1] = dimensionPoints(
    box,
    0,
    { edge: 0, along: 1, gain: 1 },
    10,
  )
  expect([edge0, edge1]).toEqual([
    [0, 0, 0],
    [100, 0, 0],
  ])
  expect([arrow0, arrow1]).toEqual([
    [0, 0, -10],
    [100, 0, -10],
  ])
  expect([end0, end1]).toEqual([
    [0, 0, -13],
    [100, 0, -13],
  ])
})

const fadeAt = (degrees: number) => {
  const angle = (degrees * Math.PI) / 180
  return dimensionFade([Math.sin(angle), 0, Math.cos(angle)], 2)
}

it('fades a dimension out between 20 and 10 degrees from the view direction', () => {
  expect(fadeAt(25)).toBe(1)
  expect(fadeAt(15)).toBeCloseTo(0.5)
  expect(fadeAt(5)).toBe(0)
  expect(dimensionFade(look(-90, 85).back, 2)).toBe(0)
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
