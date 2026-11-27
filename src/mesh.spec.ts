import { expect, it } from 'vitest'
import { faceAreas, faceSamples, type PartMesh } from './mesh'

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
  const spacing = (Math.hypot(10, 10) / 2) * 0.35
  const expected = Math.min(12, 100 / spacing ** 2)
  expect(samples.length).toBeGreaterThanOrEqual(expected / 2)
  expect(samples.length).toBeLessThanOrEqual(expected * 2)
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
  expect(samples.filter((sample) => sample.faceId === 1)).toHaveLength(1)
  expect(faceSamples({ ...mesh, positions: new Float32Array(mesh.positions) })).toEqual(samples)
})
