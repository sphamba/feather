import { expect, it } from 'vitest'
import type { PartMesh } from '@/mesh'
import { localizedLoadRegion } from './load-region'

function cube(): PartMesh {
  const points = [
    [0, 0, 0],
    [1, 0, 0],
    [0, 1, 0],
    [1, 1, 0],
    [0, 0, 1],
    [1, 0, 1],
    [0, 1, 1],
    [1, 1, 1],
  ]
  const triangles = [
    [0, 2, 3],
    [0, 3, 1],
    [4, 5, 7],
    [4, 7, 6],
    [0, 1, 5],
    [0, 5, 4],
    [2, 6, 7],
    [2, 7, 3],
    [0, 4, 6],
    [0, 6, 2],
    [1, 3, 7],
    [1, 7, 5],
  ]
  const positions = new Float32Array(
    triangles.flatMap((triangle) => triangle.flatMap((id) => points[id]!)),
  )
  const indices = new Uint32Array(
    triangles.flatMap((_, triangle) => [0, 1, 2].map((local) => triangle * 3 + local)),
  )
  return {
    positions,
    normals: new Float32Array(positions.length),
    indices,
    faceIds: new Uint32Array(positions.length / 3),
    edgePositions: new Float32Array([0, 0, 0, 1, 0, 0]),
    edgeIds: new Uint32Array([0, 0]),
    triangleFace: new Uint32Array(triangles.flatMap((_, index) => [Math.floor(index / 2)])),
    vertexPositions: new Float32Array(points.flat()),
    faceCount: 6,
    edgeCount: 1,
  }
}

it('flood-fills only quadrature-eligible triangles connected to a cube edge', () => {
  const region = localizedLoadRegion(cube(), {
    type: 'edge',
    ids: [0],
    radius: 0.2,
  })

  expect(Array.from(region.mask)).toEqual([0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0])
  expect(region.fallback).toBe(false)
  expect(Array.from(region.segments)).toEqual([0, 0, 0, 1, 0, 0])
})

it('uses fallback independently for each vertex force target', () => {
  const mesh: PartMesh = {
    positions: new Float32Array([0, 0, 0, 0.3, 0, 0, 0, 0.3, 0, 10, 0, 0, 11, 0, 0, 10, 1, 0]),
    normals: new Float32Array(18),
    indices: new Uint32Array([0, 1, 2, 3, 4, 5]),
    faceIds: new Uint32Array(6),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array([0, 1]),
    vertexPositions: new Float32Array([0, 0, 0, 10, 0, 0]),
    faceCount: 2,
    edgeCount: 0,
  }

  const region = localizedLoadRegion(mesh, {
    type: 'vertex',
    ids: [0, 1],
    radius: 0.1,
  })

  expect(Array.from(region.mask)).toEqual([1, 2])
  expect(region.fallback).toBe(true)
  expect(Array.from(region.segments)).toEqual([0, 0, 0, 0, 0, 0, 10, 0, 0, 10, 0, 0])
})
