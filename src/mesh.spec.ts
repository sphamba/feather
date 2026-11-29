import { readFileSync } from 'node:fs'
import { initSync, load_stl } from '@wasm'
import { beforeAll, expect, it } from 'vitest'
import {
  identityRotation,
  partToUsage,
  rotationBetween,
  turnRotation,
  usageBounds,
  type Vector3,
} from './orientation'
import {
  bounds,
  faceAreas,
  faceSamples,
  meanNormal,
  placeOnPlate,
  plateSize,
  toMesh,
  type FaceSample,
  type PartMesh,
} from './mesh'

beforeAll(() => initSync({ module: readFileSync('crates/core/pkg/feather_core_bg.wasm') }))

const faces = [
  {
    normal: [0, 0, -1],
    vertices: [
      [0, 0, 0],
      [0, 1, 0],
      [1, 1, 0],
      [1, 0, 0],
    ],
  },
  {
    normal: [0, 0, 1],
    vertices: [
      [0, 0, 1],
      [1, 0, 1],
      [1, 1, 1],
      [0, 1, 1],
    ],
  },
  {
    normal: [-1, 0, 0],
    vertices: [
      [0, 0, 0],
      [0, 0, 1],
      [0, 1, 1],
      [0, 1, 0],
    ],
  },
  {
    normal: [1, 0, 0],
    vertices: [
      [1, 0, 0],
      [1, 1, 0],
      [1, 1, 1],
      [1, 0, 1],
    ],
  },
  {
    normal: [0, -1, 0],
    vertices: [
      [0, 0, 0],
      [1, 0, 0],
      [1, 0, 1],
      [0, 0, 1],
    ],
  },
  {
    normal: [0, 1, 0],
    vertices: [
      [0, 1, 0],
      [0, 1, 1],
      [1, 1, 1],
      [1, 1, 0],
    ],
  },
]

const cube: PartMesh = {
  positions: new Float32Array(faces.flatMap((face) => face.vertices.flat())),
  normals: new Float32Array(faces.flatMap((face) => face.vertices.flatMap(() => face.normal))),
  indices: new Uint32Array(
    faces.flatMap((_, face) => {
      const vertex = face * 4
      return [vertex, vertex + 1, vertex + 2, vertex, vertex + 2, vertex + 3]
    }),
  ),
  faceIds: new Uint32Array(faces.flatMap((_, face) => [face, face, face, face])),
  edgePositions: new Float32Array(),
  edgeIds: new Uint32Array(),
  triangleFace: new Uint32Array(faces.flatMap((_, face) => [face, face])),
  vertexPositions: new Float32Array([
    0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0, 0, 0, 1, 1, 0, 1, 1, 1, 1, 0, 1, 1,
  ]),
  faceCount: 6,
  edgeCount: 0,
}

const testSurface = (positions: number[], triangleFace: number[]): PartMesh => ({
  positions: new Float32Array(positions),
  normals: new Float32Array(),
  indices: Uint32Array.from({ length: positions.length / 3 }, (_, i) => i),
  faceIds: new Uint32Array(),
  edgePositions: new Float32Array(),
  edgeIds: new Uint32Array(),
  triangleFace: new Uint32Array(triangleFace),
  vertexPositions: new Float32Array(),
  faceCount: Math.max(...triangleFace) + 1,
  edgeCount: 0,
})

function minSampleDistance(samples: FaceSample[]): number {
  let minimum = Infinity
  for (const [i, sample] of samples.entries())
    for (const other of samples.slice(i + 1))
      minimum = Math.min(
        minimum,
        Math.hypot(...sample.position.map((value, axis) => value - other.position[axis]!)),
      )
  return minimum
}

it('computes unit-cube face areas and cancelling outward vectors', () => {
  const areas = faceAreas(cube)
  expect(areas.map(({ area }) => area)).toEqual([1, 1, 1, 1, 1, 1])
  expect(areas.reduce((total, { area }) => total + area, 0)).toBe(6)

  const total = areas.reduce(
    (sum, { vector }) => sum.map((value, axis) => value + vector[axis]!),
    [0, 0, 0],
  )
  expect(total).toEqual([0, 0, 0])
})

it('spaces samples across long thin triangles and caches the result', () => {
  const positions: number[] = []
  for (let i = 0; i < 10; i++)
    positions.push(0, 0, 0, i + 1, 10, 0, i, 10, 0, 0, 0, 0, 10, i, 0, 10, i + 1, 0)
  const mesh: PartMesh = {
    positions: new Float32Array(positions),
    normals: new Float32Array(),
    indices: Uint32Array.from({ length: positions.length / 3 }, (_, i) => i),
    faceIds: new Uint32Array(),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array(positions.length / 9),
    vertexPositions: new Float32Array(),
    faceCount: 1,
    edgeCount: 0,
  }
  const samples = faceSamples(mesh)
  const spacing = (Math.hypot(10, 10) / 2) * 0.05
  expect(samples.length).toBeGreaterThanOrEqual(4)
  expect(samples.length).toBeLessThanOrEqual(16)
  for (const [i, sample] of samples.entries()) {
    expect(sample.normal).toEqual([0, 0, 1])
    expect(sample.position[2]).toBe(0)
    for (const other of samples.slice(i + 1))
      expect(
        Math.hypot(...sample.position.map((v, axis) => v - other.position[axis]!)),
      ).toBeGreaterThanOrEqual(spacing)
  }
  expect(faceSamples(mesh)).toBe(samples)
})

it('spreads anchors on a square with very uneven triangles', () => {
  const mesh = testSurface(
    [
      0.01, 0.01, 0, 0, 0, 0, 10, 0, 0, 0.01, 0.01, 0, 10, 0, 0, 10, 10, 0, 0.01, 0.01, 0, 10, 10,
      0, 0, 10, 0, 0.01, 0.01, 0, 0, 10, 0, 0, 0, 0,
    ],
    [0, 0, 0, 0],
  )
  const samples = faceSamples(mesh)
  expect(samples).toHaveLength(16)
  expect(minSampleDistance(samples)).toBeGreaterThanOrEqual(0.7 * 2.5)
})

it('spreads anchors jointly over adjacent coplanar faces', () => {
  const mesh = testSurface(
    [
      0.01, 0.01, 0, 0, 0, 0, 10, 0, 0, 0.01, 0.01, 0, 10, 0, 0, 10, 10, 0, 0.01, 0.01, 0, 10, 10,
      0, 0, 10, 0, 0.01, 0.01, 0, 0, 10, 0, 0, 0, 0, 10, 0, 0, 20, 0, 0, 20, 10, 0, 10, 0, 0, 20,
      10, 0, 10, 10, 0,
    ],
    [0, 0, 0, 0, 1, 1],
  )
  const separate = [faceSamples(mesh, [0]), faceSamples(mesh, [1])]
  expect(separate.map((samples) => samples.length)).toEqual([16, 16])
  const joint = faceSamples(mesh, [1, 0])
  expect(joint).toHaveLength(32)
  expect(faceSamples(mesh, [0, 1])).toBe(joint)
  expect(faceSamples({ ...mesh, positions: new Float32Array(mesh.positions) }, [0, 1])).toEqual(
    joint,
  )
  expect(minSampleDistance(joint)).toBeGreaterThanOrEqual(0.7 * 2.5)
  let crossFace = Infinity
  for (const sample of joint)
    for (const other of joint)
      if (sample.faceId !== other.faceId)
        crossFace = Math.min(
          crossFace,
          Math.hypot(...sample.position.map((value, axis) => value - other.position[axis]!)),
        )
  expect(crossFace).toBeGreaterThanOrEqual(Math.min(...separate.map(minSampleDistance)))
})

it.each([
  [150, 20],
  [200, 20],
  [201, 50],
  [4000, 500],
])('chooses the plate for a diagonal of %s mm', (diagonal, size) => {
  expect(plateSize(diagonal)).toBe(size)
})

it('uses the diagonal in mm for a part in inches', () => {
  expect(plateSize(Math.hypot(2, 3, 6) * 25.4)).toBe(20)
})

it('measures mean normals and rejects a cylindrical side face', () => {
  expect(meanNormal(cube, 0)).toEqual({ normal: [0, 0, -1], flat: true })

  const segments = 64
  const positions: number[] = []
  const indices: number[] = []
  for (let i = 0; i < segments; i++) {
    const a = (2 * Math.PI * i) / segments
    const b = (2 * Math.PI * (i + 1)) / segments
    const vertex = positions.length / 3
    positions.push(
      Math.cos(a),
      Math.sin(a),
      0,
      Math.cos(b),
      Math.sin(b),
      0,
      Math.cos(b),
      Math.sin(b),
      1,
      Math.cos(a),
      Math.sin(a),
      1,
    )
    indices.push(vertex, vertex + 1, vertex + 2, vertex, vertex + 2, vertex + 3)
  }
  const cylinder: PartMesh = {
    ...cube,
    positions: new Float32Array(positions),
    normals: new Float32Array(),
    indices: new Uint32Array(indices),
    triangleFace: new Uint32Array(indices.length / 3),
    faceCount: 1,
  }
  expect(meanNormal(cylinder, 0).flat).toBe(false)
})

it('puts each cube face on the plate with its normal along -Z', () => {
  for (let face = 0; face < cube.faceCount; face++) {
    const { normal, flat } = meanNormal(cube, face)
    expect(flat).toBe(true)
    const direction = normal.map((value) => -value) as Vector3
    const placed = placeOnPlate(cube, rotationBetween(direction, [0, 0, 1]))
    const placedNormal = meanNormal(placed, face).normal
    expect(placedNormal[0]).toBeCloseTo(0)
    expect(placedNormal[1]).toBeCloseTo(0)
    expect(placedNormal[2]).toBeCloseTo(-1)
    for (let i = 0; i < placed.indices.length; i++) {
      if (placed.triangleFace[i / 3] !== face) continue
      expect(placed.positions[placed.indices[i]! * 3 + 2]).toBeCloseTo(0)
    }
  }
})

it('applies the full rotation, centres the part, and drops it on the plate', () => {
  const rotation = turnRotation(turnRotation(identityRotation(), 0, 30), 2, 90)
  const placed = placeOnPlate(cube, rotation)
  const [rotatedLo, rotatedHi] = usageBounds(cube.positions, rotation)
  const offset: Vector3 = [
    -(rotatedLo[0] + rotatedHi[0]) / 2,
    -(rotatedLo[1] + rotatedHi[1]) / 2,
    -rotatedLo[2],
  ]
  const [lo, hi] = bounds(placed.positions)

  for (let i = 0; i < placed.positions.length; i += 3) {
    const point: Vector3 = [cube.positions[i]!, cube.positions[i + 1]!, cube.positions[i + 2]!]
    const expected = partToUsage(point, rotation)
    for (let axis = 0; axis < 3; axis++)
      expect(placed.positions[i + axis]).toBeCloseTo(expected[axis]! + offset[axis]!)
  }
  expect(lo[0]! + hi[0]!).toBeCloseTo(0)
  expect(lo[1]! + hi[1]!).toBeCloseTo(0)
  expect(lo[2]).toBeCloseTo(0)
  expect(placed.indices).toBe(cube.indices)
  expect(placed.faceIds).toBe(cube.faceIds)
})

it('places the bracket on the plate without changing face ids', () => {
  const mesh = toMesh(load_stl(new Uint8Array(readFileSync('assets/bracket.stl'))))
  const length = Math.hypot(1, 2, 3)
  const direction: Vector3 = [1 / length, 2 / length, 3 / length]
  const placed = placeOnPlate(mesh, rotationBetween(direction, [0, 0, 1]))
  expect(bounds(placed.positions)[0][2]).toBeCloseTo(0)
  expect(placed.faceIds).toBe(mesh.faceIds)
})

it('uses area-relative sample counts and is deterministic', () => {
  const mesh: PartMesh = {
    positions: new Float32Array([0, 0, 0, 10, 0, 0, 0, 10, 0, 9, 9, 0, 9.1, 9, 0, 9, 9.1, 0]),
    normals: new Float32Array(),
    indices: new Uint32Array([0, 1, 2, 3, 4, 5]),
    faceIds: new Uint32Array(),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array([0, 1]),
    vertexPositions: new Float32Array(),
    faceCount: 2,
    edgeCount: 0,
  }
  const samples = faceSamples(mesh)
  expect(samples.filter((sample) => sample.faceId === 0).length).toBeGreaterThan(1)
  expect(samples.filter((sample) => sample.faceId === 1)).toHaveLength(4)
  expect(faceSamples({ ...mesh, positions: new Float32Array(mesh.positions) })).toEqual(samples)
})
