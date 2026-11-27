import { expect, it } from 'vitest'
import { Camera } from './camera'

it('fits the view without changing rotation when requested', () => {
  const camera = new Camera()
  camera.aspect = 1.5
  camera.yaw = 0.8
  camera.pitch = -0.4
  camera.target = [20, 30, 40]
  camera.dist = 100

  camera.fit([-1, -2, -3], [5, 4, 3], true)

  expect(camera.yaw).toBe(0.8)
  expect(camera.pitch).toBe(-0.4)
  expect(camera.target).toEqual([2, 1, 0])
  expect(camera.center).toEqual(camera.target)
  const tangent = Math.tan((35 * Math.PI) / 360)
  expect(camera.dist).toBeCloseTo(camera.radius * Math.sqrt(1 + 1 / tangent ** 2))
})
