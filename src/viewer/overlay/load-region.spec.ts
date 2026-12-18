import { expect, it } from 'vitest'
import type { PartMesh } from '@/model/mesh'
import { localizedLoadRegion, nearestSurfacePoint, rayHit, regionSamples } from './load-region'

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

it('flood-fills the triangles that touch the radius around a cube edge', () => {
  const region = localizedLoadRegion(cube(), {
    type: 'edge',
    ids: [0],
    radius: 0.2,
  })

  expect(Array.from(region.mask)).toEqual([1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 1, 1])
  expect(Array.from(region.segments)).toEqual([0, 0, 0, 1, 0, 0])
})

it('marks each vertex region without a whole-triangle fallback', () => {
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

  expect(Array.from(region.mask)).toEqual([1, 1])
  expect(Array.from(region.segments)).toEqual([0, 0, 0, 0, 0, 0, 10, 0, 0, 10, 0, 0])
})

it('keeps sliver triangles that touch the radius but have no interior sample in it', () => {
  const mesh: PartMesh = {
    positions: new Float32Array([0, 0, 0, 10, 0, 0, 10, 10, 0, 0, 10, 0, 0, 0, 30, 10, 0, 30]),
    normals: new Float32Array(18),
    indices: new Uint32Array([0, 1, 2, 0, 2, 3, 0, 3, 4, 2, 5, 4]),
    faceIds: new Uint32Array(6),
    edgePositions: new Float32Array([0, 0, 0, 10, 0, 0]),
    edgeIds: new Uint32Array([0, 0]),
    triangleFace: new Uint32Array([0, 0, 1, 2]),
    vertexPositions: new Float32Array([0, 0, 0]),
    faceCount: 3,
    edgeCount: 1,
  }

  expect(Array.from(localizedLoadRegion(mesh, { type: 'edge', ids: [0], radius: 1 }).mask)).toEqual(
    [1, 1, 1, 0],
  )
  expect(
    Array.from(localizedLoadRegion(mesh, { type: 'vertex', ids: [0], radius: 1 }).mask),
  ).toEqual([1, 1, 1, 0])
})

function square(size: number): PartMesh {
  return {
    positions: new Float32Array([0, 0, 0, size, 0, 0, size, size, 0, 0, size, 0]),
    normals: new Float32Array(12),
    indices: new Uint32Array([0, 1, 2, 0, 2, 3]),
    faceIds: new Uint32Array(4),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array(2),
    vertexPositions: new Float32Array([0, 0, 0]),
    faceCount: 1,
    edgeCount: 0,
  }
}

const minimumGap = (points: number[][]) =>
  Math.min(
    ...points.flatMap((a, i) =>
      points.slice(i + 1).map((b) => Math.hypot(a[0]! - b[0]!, a[1]! - b[1]!)),
    ),
  )

it('caps the sample count and spreads the samples uniformly over a large region', () => {
  const { samples, area } = regionSamples(square(100), [0, 1], 1, 64)
  const points = samples.map(({ position }) => position)

  expect(area).toBeCloseTo(10000)
  expect(samples).toHaveLength(64)
  expect(regionSamples(square(100), [0, 1], 1, 64).samples).toEqual(samples)
  for (const [x, y] of [
    [0, 0],
    [50, 0],
    [0, 50],
    [50, 50],
  ])
    expect(
      points.filter(([px, py]) => px! >= x! && px! < x! + 50 && py! >= y! && py! < y! + 50).length,
    ).toBeGreaterThanOrEqual(12)
  expect(minimumGap(points)).toBeGreaterThan(8)
})

it('keeps the minimum spacing so that a small region gets few samples', () => {
  const points = regionSamples(square(10), [0, 1], 4, 64).samples.map(({ position }) => position)

  expect(points.length).toBeGreaterThan(1)
  expect(points.length).toBeLessThanOrEqual(9)
  expect(minimumGap(points)).toBeGreaterThanOrEqual(4)
})

it('keeps the samples and the work bounded when the spacing goes to zero', () => {
  const samples = regionSamples(square(1), [0, 1], 1e-2, 16).samples

  expect(samples).toHaveLength(16)
  expect(regionSamples(square(1), [0, 1], 1e-4, 16).samples).toEqual(samples)
})

it('samples only inside the radius around a vertex', () => {
  const mesh = square(100)
  const region = localizedLoadRegion(mesh, { type: 'vertex', ids: [0], radius: 5 })
  const { samples, area } = regionSamples(mesh, [0, 1], 1, 64, {
    segments: region.segments,
    radius: 5,
  })

  expect(samples.length).toBeGreaterThan(5)
  expect(area).toBeGreaterThan((0.5 * (Math.PI * 25)) / 4)
  expect(area).toBeLessThan((1.5 * (Math.PI * 25)) / 4)
  for (const { position } of samples)
    expect(Math.hypot(position[0]!, position[1]!)).toBeLessThanOrEqual(5)
})

it('clips a point region to the face that holds the point', () => {
  const mesh = cube()
  mesh.vertexPositions = new Float32Array([...mesh.vertexPositions, 0.5, 0.05, 0])
  const target = { type: 'vertex' as const, ids: [8], radius: 0.4 }

  expect(Array.from(localizedLoadRegion(mesh, target).mask)).toEqual([
    1, 1, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0,
  ])
  expect(Array.from(localizedLoadRegion(mesh, { ...target, clip: true }).mask)).toEqual([
    1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
  ])
})

it('finds the nearest surface point on a ray', () => {
  const positions = [0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 0, 2, 1, 0, 2, 1, 1, 2]
  const indices = [0, 1, 2, 3, 4, 5]
  expect(rayHit(positions, indices, [0.75, 0.25, 5], [0, 0, -1])).toEqual([0.75, 0.25, 2])
  expect(rayHit(positions, indices, [0.75, 0.25, 1], [0, 0, -1])).toEqual([0.75, 0.25, 0])
  expect(rayHit(positions, indices, [0.25, 0.75, 5], [0, 0, -1])).toBeNull()
})

it('moves a point in a hole onto the nearest surface', () => {
  const mesh = {
    positions: new Float32Array([0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 0, 2, 1, 0, 2, 1, 1, 2]),
    indices: new Uint32Array([0, 1, 2, 3, 4, 5]),
  } as PartMesh
  expect(nearestSurfacePoint(mesh, [0.75, 0.25, 0.5])).toEqual([0.75, 0.25, 0])
  expect(nearestSurfacePoint(mesh, [0.75, 0.25, 1.6])).toEqual([0.75, 0.25, 2])
})
