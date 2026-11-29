import { describe, expect, it } from 'vitest'
import { dragOffset, sliceCap } from './slice'

const tets = new Uint32Array([0, 1, 2, 3, 4, 5, 6, 7, 8, 9])
const positions = new Float32Array([
  0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0.5, 0, 0, 0.5, 0.5, 0, 0, 0.5, 0, 0, 0, 0.5, 0.5, 0, 0.5, 0,
  0.5, 0.5,
])
const values = new Float32Array([0, 2, 4, 6, 8, 10, 12, 14, 16, 18])
const zeroDisplacement = new Float32Array(30)

function triangleArea(data: ArrayLike<number>, triangle: number): number {
  const at = (vertex: number, axis: number) => data[triangle * 9 + vertex * 3 + axis]!
  const u = [0, 1, 2].map((axis) => at(1, axis) - at(0, axis))
  const v = [0, 1, 2].map((axis) => at(2, axis) - at(0, axis))
  return (
    Math.hypot(
      u[1]! * v[2]! - u[2]! * v[1]!,
      u[2]! * v[0]! - u[0]! * v[2]!,
      u[0]! * v[1]! - u[1]! * v[0]!,
    ) / 2
  )
}

describe('sliceCap', () => {
  it('cuts one corner into one triangle with interpolated area and values', () => {
    const cap = sliceCap(
      positions,
      tets,
      values,
      zeroDisplacement,
      [1 / 6, 1 / 6, 1 / 6],
      [1, 1, 1],
      0,
    )
    expect(cap.positions).toHaveLength(9)
    expect(Array.from(cap.positions)).toEqual([0.5, 0, 0, 0, 0.5, 0, 0, 0, 0.5])
    expect(Array.from(cap.values)).toEqual([1, 2, 3])
    expect(triangleArea(cap.positions, 0)).toBeCloseTo(Math.sqrt(3) / 8)
  })

  it('cuts four edges into two triangles', () => {
    const cap = sliceCap(positions, tets, values, zeroDisplacement, [0.25, 0.25, 0], [1, 1, 0], 0)
    expect(cap.positions).toHaveLength(18)
    expect(Array.from(cap.positions)).toEqual([
      0.5, 0, 0, 0, 0.5, 0, 0, 0.5, 0.5, 0.5, 0, 0, 0, 0.5, 0.5, 0.5, 0, 0.5,
    ])
    expect(triangleArea(cap.positions, 0) + triangleArea(cap.positions, 1)).toBeCloseTo(
      Math.sqrt(2) / 4,
    )
  })

  it('returns no triangles when the plane misses the tet', () => {
    const cap = sliceCap(positions, tets, values, zeroDisplacement, [2, 0, 0], [1, 0, 0], 0)
    expect(cap.positions).toHaveLength(0)
    expect(cap.values).toHaveLength(0)
  })

  it('does not change the cap when the clipping normal flips', () => {
    const cap = sliceCap(positions, tets, values, zeroDisplacement, [0.5, 0, 0], [1, 0, 0], 0)
    const flipped = sliceCap(positions, tets, values, zeroDisplacement, [0.5, 0, 0], [-1, 0, 0], 0)
    expect(flipped).toEqual(cap)
  })

  it('cuts the warped tetrahedron with interpolated values', () => {
    const displacement = new Float32Array(30)
    for (let node = 0; node < 4; node++) displacement[node * 3] = 1
    const cap = sliceCap(positions, tets, values, displacement, [1.5, 0, 0], [1, 0, 0], 1)
    expect(Array.from(cap.positions)).toEqual([1.5, 0, 0, 1.5, 0.5, 0, 1.5, 0, 0.5])
    expect(Array.from(cap.values)).toEqual([1, 3, 4])
  })

  it('keeps the cap triangle when the plane goes through a tet node', () => {
    const onPlane = new Float32Array([0, 0, 0, 1, 0, 0, -1, 1, 0, -1, 0, 1])
    const cap = sliceCap(onPlane, tets, values, new Float32Array(12), [0, 0, 0], [1, 0, 0], 0)
    expect(Array.from(cap.positions)).toEqual([0, 0, 0, 0, 0.5, 0, 0, 0, 0.5])
    expect(Array.from(cap.values)).toEqual([0, 3, 4])
  })
})

describe('dragOffset', () => {
  it('uses the point on the normal line nearest to an unnormalized pointer ray', () => {
    expect(dragOffset([2, 0, 4], [0, 3, -2], [1, 0, 0], [0, 0, 2], -10, 10)).toBeCloseTo(4)
  })

  it('clamps the offset to the bounding box limits', () => {
    expect(dragOffset([8, 4, 0], [0, -1, 0], [0, 0, 0], [2, 0, 0], -1, 5)).toBe(5)
    expect(dragOffset([-9, 4, 0], [0, -1, 0], [0, 0, 0], [2, 0, 0], -1, 5)).toBe(-1)
  })
})
