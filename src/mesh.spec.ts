import { expect, it } from 'vitest'
import { faceAreas, type PartMesh } from './mesh'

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
