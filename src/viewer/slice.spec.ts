import { describe, expect, it } from 'vitest'
import { sliceCap } from './slice'

const tets = new Uint32Array([0, 1, 2, 3, 4, 5, 6, 7, 8, 9])
const positions = new Float32Array([
  0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0.5, 0, 0, 0.5, 0.5, 0, 0, 0.5, 0, 0, 0, 0.5, 0.5, 0, 0.5, 0,
  0.5, 0.5,
])
const values = new Float32Array([0, 2, 4, 6, 8, 10, 12, 14, 16, 18])
const zeroDisplacement = new Float32Array(30)
const prism = new Uint32Array([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14])
const prismPositions = new Float32Array([
  0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 1, 0, 1, 0, 1, 1, 0.5, 0, 0, 0.5, 0.5, 0, 0, 0.5, 0, 0.5, 0,
  1, 0.5, 0.5, 1, 0, 0.5, 1, 0, 0, 0.5, 1, 0, 0.5, 0, 1, 0.5,
])
const prismValues = Float32Array.from({ length: 15 }, (_, node) => node * 2)
const pyramid = Uint32Array.from({ length: 13 }, (_, node) => node)
const pyramidPositions = new Float32Array([
  -1, -1, 0, 1, -1, 0, 1, 1, 0, -1, 1, 0, 0, 0, 1, 0, -1, 0, 1, 0, 0, 0, 1, 0, -1, 0, 0, -0.5, -0.5,
  0.5, 0.5, -0.5, 0.5, 0.5, 0.5, 0.5, -0.5, 0.5, 0.5,
])
const pyramidValues = Float32Array.from({ length: 13 }, (_, node) => node * 2)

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
    expect(Array.from(cap.values)).toEqual([8, 12, 14])
    expect(triangleArea(cap.positions, 0)).toBeCloseTo(Math.sqrt(3) / 8)
  })

  it('cuts four edges into two triangles', () => {
    const cap = sliceCap(positions, tets, values, zeroDisplacement, [0.25, 0.25, 0], [1, 1, 0], 0)
    expect(cap.positions).toHaveLength(18)
    expect(Array.from(cap.positions)).toEqual([
      0.5, 0, 0, 0, 0.5, 0, 0, 0.5, 0.5, 0, 0.5, 0.5, 0.5, 0, 0.5, 0.5, 0, 0,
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
    for (let node = 0; node < 10; node++) displacement[node * 3] = 1
    const cap = sliceCap(positions, tets, values, displacement, [1.5, 0, 0], [1, 0, 0], 1)
    expect(Array.from(cap.positions)).toEqual([1.5, 0.5, 0, 1.5, 0, 0.5, 1.5, 0, 0])
    expect(Array.from(cap.values)).toEqual([10, 16, 8])
  })

  it('moves a cap point with a displaced tet mid node', () => {
    const displacement = new Float32Array(30)
    displacement[4 * 3 + 2] = 0.25
    const cap = sliceCap(positions, tets, values, displacement, [0, 0, 0.25], [0, 0, 1], 1)
    const vertex = cap.values.findIndex(
      (_, index) =>
        cap.positions[index * 3] === 0.5 &&
        cap.positions[index * 3 + 1] === 0 &&
        cap.positions[index * 3 + 2] === 0.25,
    )
    expect(vertex).not.toBe(-1)
    expect(cap.values[vertex]).toBe(values[4])
  })

  it('keeps the cap when the plane goes through a tet node', () => {
    const onPlane = new Float32Array([
      0, 0, 0, 1, 0, 0, -1, 1, 0, -1, 0, 1, 0.5, 0, 0, 0, 0.5, 0, -0.5, 0.5, 0, -0.5, 0, 0.5, 0, 0,
      0.5, -0.5, 0.5, 0.5,
    ])
    const cap = sliceCap(onPlane, tets, values, zeroDisplacement, [0, 0, 0], [1, 0, 0], 0)
    expect(cap.positions).toHaveLength(45)
    expect(
      Array.from({ length: cap.values.length / 3 }, (_, triangle) =>
        triangleArea(cap.positions, triangle),
      ).reduce((sum, area) => sum + area, 0),
    ).toBeCloseTo(1 / 8)
  })

  it('cuts a prism into tetrahedra without changing the cap area', () => {
    const cap = sliceCap(
      prismPositions,
      new Uint32Array(),
      prismValues,
      new Float32Array(45),
      [0, 0, 0.5],
      [0, 0, 1],
      0,
      prism,
    )

    expect(cap.values).toHaveLength(12)
    expect(
      Array.from({ length: cap.values.length / 3 }, (_, triangle) =>
        triangleArea(cap.positions, triangle),
      ).reduce((sum, area) => sum + area, 0),
    ).toBeCloseTo(0.5)
    for (let vertex = 0; vertex < cap.values.length; vertex++) {
      expect(cap.positions[vertex * 3 + 2]).toBeCloseTo(0.5)
      expect(cap.values[vertex]).toBeGreaterThanOrEqual(24)
      expect(cap.values[vertex]).toBeLessThanOrEqual(40)
    }
  })

  it('moves a cap point with a displaced prism mid node', () => {
    const displacement = new Float32Array(45)
    displacement[6 * 3 + 2] = 0.25
    const cap = sliceCap(
      prismPositions,
      new Uint32Array(),
      prismValues,
      displacement,
      [0, 0, 0.25],
      [0, 0, 1],
      1,
      prism,
    )
    const vertex = cap.values.findIndex(
      (_, index) =>
        cap.positions[index * 3] === 0.5 &&
        cap.positions[index * 3 + 1] === 0 &&
        cap.positions[index * 3 + 2] === 0.25,
    )
    expect(vertex).not.toBe(-1)
    expect(cap.values[vertex]).toBe(prismValues[6])
  })

  it('cuts a pyramid into sub-tets without changing the cap area', () => {
    const cap = sliceCap(
      pyramidPositions,
      new Uint32Array(),
      pyramidValues,
      new Float32Array(39),
      [0, 0, 0.5],
      [0, 0, 1],
      0,
      [],
      [],
      pyramidValues,
      pyramid,
    )

    expect(cap.values.length).toBeGreaterThan(0)
    expect(
      Array.from({ length: cap.values.length / 3 }, (_, triangle) =>
        triangleArea(cap.positions, triangle),
      ).reduce((sum, area) => sum + area, 0),
    ).toBeCloseTo(1)
    for (let vertex = 0; vertex < cap.values.length; vertex++)
      expect(cap.positions[vertex * 3 + 2]).toBeCloseTo(0.5)
  })

  it('moves a cap point with a displaced pyramid mid node', () => {
    const displacement = new Float32Array(39)
    displacement[5 * 3 + 2] = 0.25
    const cap = sliceCap(
      pyramidPositions,
      new Uint32Array(),
      pyramidValues,
      displacement,
      [0, 0, 0.25],
      [0, 0, 1],
      1,
      [],
      [],
      pyramidValues,
      pyramid,
    )
    const vertex = cap.values.findIndex(
      (_, index) =>
        cap.positions[index * 3] === 0 &&
        cap.positions[index * 3 + 1] === -1 &&
        cap.positions[index * 3 + 2] === 0.25,
    )
    expect(vertex).not.toBe(-1)
    expect(cap.values[vertex]).toBe(pyramidValues[5])
  })

  it('uses reduced-cell values at a raw and reduced interface', () => {
    const interfacePositions = new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 2, 0, 0])
    const interfaceTets = new Uint32Array([
      0, 1, 2, 3, 0, 0, 0, 0, 0, 0, 1, 4, 2, 3, 0, 0, 0, 0, 0, 0,
    ])
    const rawValues = new Float32Array([0, 100, 100, 100, 100])
    const reducedValues = new Float32Array([0, 2, 4, 6, 8])
    const cap = sliceCap(
      interfacePositions,
      interfaceTets,
      rawValues,
      new Float32Array(15),
      [0.5, 0, 0],
      [1, 0, 0],
      0,
      [],
      new Uint8Array([1, 0]),
      reducedValues,
    )

    expect(Array.from(cap.values.slice(0, 6))).toEqual([50, 50, 50, 1, 1, 1])
    expect(cap.values.length).toBeGreaterThan(6)
    for (const value of cap.values.slice(6)) {
      expect(value).toBeGreaterThanOrEqual(2)
      expect(value).toBeLessThanOrEqual(8)
    }
  })
})
