import { expect, it } from 'vitest'
import { axisRotation } from '@/orientation'
import { checkRigidBody, type RigidSupport, type Vector3 } from './rigid'

const faces: { normal: Vector3; corners: Vector3[] }[] = [
  {
    normal: [1, 0, 0],
    corners: [
      [1, 0, 0],
      [1, 1, 0],
      [1, 1, 1],
      [1, 0, 1],
    ],
  },
  {
    normal: [-1, 0, 0],
    corners: [
      [0, 0, 0],
      [0, 0, 1],
      [0, 1, 1],
      [0, 1, 0],
    ],
  },
  {
    normal: [0, 1, 0],
    corners: [
      [0, 1, 0],
      [0, 1, 1],
      [1, 1, 1],
      [1, 1, 0],
    ],
  },
  {
    normal: [0, -1, 0],
    corners: [
      [0, 0, 0],
      [1, 0, 0],
      [1, 0, 1],
      [0, 0, 1],
    ],
  },
  {
    normal: [0, 0, 1],
    corners: [
      [0, 0, 1],
      [1, 0, 1],
      [1, 1, 1],
      [0, 1, 1],
    ],
  },
  {
    normal: [0, 0, -1],
    corners: [
      [0, 0, 0],
      [0, 1, 0],
      [1, 1, 0],
      [1, 0, 0],
    ],
  },
]

const mesh = {
  positions: new Float32Array(faces.flatMap((face) => face.corners.flat())),
  normals: new Float32Array(faces.flatMap((face) => face.corners.flatMap(() => face.normal))),
  faceIds: new Uint32Array(faces.flatMap((_, id) => [id, id, id, id])),
  edgePositions: new Float32Array(),
  edgeIds: new Uint32Array(),
  vertexPositions: new Float32Array(),
}

function supports(kind: RigidSupport['kind'], faceIds: number[]): RigidSupport[] {
  return faceIds.map((id) => ({ kind, target: { type: 'face', ids: [id] } }))
}

it('holds a cube fixed on one face', () => {
  const result = checkRigidBody(mesh, supports('fixed', [0]))
  expect(result.held).toBe(true)
  expect(result.eigenvalues[0]! / result.eigenvalues[5]!).toBeGreaterThan(1e-10)
})

it('leaves three free motions when a cube rests on one face', () => {
  const result = checkRigidBody(mesh, supports('rests', [5]))
  expect(result.held).toBe(false)
  expect(result.eigenvalues).toHaveLength(6)
  for (const value of result.eigenvalues.slice(0, 3)) expect(Math.abs(value)).toBeLessThan(1e-12)
  expect(result.eigenvectors.slice(0, 3)).toHaveLength(3)
  expect(result.eigenvalues[3]! / result.eigenvalues[5]!).toBeGreaterThan(1e-10)
  expect(result.center).toEqual([0.5, 0.5, 0.5])
})

it('holds a cube resting on three orthogonal faces', () => {
  const result = checkRigidBody(mesh, supports('rests', [0, 2, 4]))
  expect(result.held).toBe(true)
  expect(result.eigenvalues[0]! / result.eigenvalues[5]!).toBeGreaterThan(1e-10)
})

it('names a free rotation in the usage frame', () => {
  const result = checkRigidBody(
    { ...mesh, vertexPositions: new Float32Array([0, 0, 0, 1, 0, 0]) },
    [{ kind: 'fixed', target: { type: 'vertex', ids: [0, 1] } }],
    axisRotation(2, 90),
  )
  expect(result.held).toBe(false)
  expect(result.message).toBe('The part can turn around Y.')
})

function gridBox(n: number, points: number[] = []) {
  const [positions, normals, faceIds, indices, triangleFace] = Array.from(
    { length: 5 },
    () => [] as number[],
  ) as [number[], number[], number[], number[], number[]]
  faces.forEach(({ normal, corners: [a, b, , d] }, face) => {
    const base = positions.length / 3
    for (let i = 0; i <= n; i++)
      for (let j = 0; j <= n; j++) {
        positions.push(
          ...a!.map((v, axis) => v + (i / n) * (b![axis]! - v) + (j / n) * (d![axis]! - v)),
        )
        normals.push(...normal)
        faceIds.push(face)
      }
    for (let i = 0; i < n; i++)
      for (let j = 0; j < n; j++) {
        const k = base + i * (n + 1) + j
        indices.push(k, k + n + 1, k + n + 2, k, k + n + 2, k + 1)
        triangleFace.push(face, face)
      }
  })
  return {
    positions: new Float32Array(positions),
    normals: new Float32Array(normals),
    faceIds: new Uint32Array(faceIds),
    indices: new Uint32Array(indices),
    triangleFace: new Uint32Array(triangleFace),
    edgePositions: new Float32Array([0, 0, 0, 1, 0, 0]),
    edgeIds: new Uint32Array([0, 0]),
    vertexPositions: new Float32Array(points),
  }
}

const freeCount = (eigenvalues: number[]) =>
  eigenvalues.filter((value) => Math.abs(value) < 1e-10 * eigenvalues[5]!).length

const fixed = (type: 'edge' | 'vertex', radius?: number): RigidSupport[] => [
  { kind: 'fixed', target: { type, ids: [0] }, radius },
]

it('holds a fixed point only with a radius', () => {
  const box = gridBox(4, [0.5, 0.5, 0])
  expect(checkRigidBody(box, fixed('vertex')).message).toMatch(/turn around/)
  expect(checkRigidBody(box, fixed('vertex', 0)).held).toBe(false)
  expect(checkRigidBody(box, fixed('vertex', 0.3)).held).toBe(true)
})

it('holds a fixed edge only with a radius', () => {
  const box = gridBox(4)
  expect(checkRigidBody(box, fixed('edge', 0)).message).toBe('The part can turn around X.')
  expect(checkRigidBody(box, fixed('edge', 0.3)).held).toBe(true)
})

it('blocks the normal at three resting points', () => {
  const box = gridBox(4, [0.2, 0.2, 0, 0.8, 0.3, 0, 0.4, 0.9, 0])
  const result = checkRigidBody(box, [
    { kind: 'rests', target: { type: 'vertex', ids: [0, 1, 2] } },
  ])
  expect(result.held).toBe(false)
  expect(freeCount(result.eigenvalues)).toBe(3)
  for (const vector of result.eigenvectors.slice(0, 3))
    for (const index of [2, 3, 4]) expect(Math.abs(vector[index]!)).toBeLessThan(1e-8)
  expect([
    'The part can slide along X.',
    'The part can slide along Y.',
    'The part can turn around Z.',
  ]).toContain(result.message)
})

it('gives a resting point over a whole face the eigenvalues of a resting face', () => {
  const box = gridBox(4, [0.5, 0.5, 0])
  const point = checkRigidBody(box, [
    { kind: 'lift', target: { type: 'vertex', ids: [0] }, radius: 2 },
  ])
  const face = checkRigidBody(box, supports('rests', [5]))
  point.eigenvalues.forEach((value, index) =>
    expect(value).toBeCloseTo(face.eigenvalues[index]!, 12),
  )
})

it('keeps the region of a resting point on its face', () => {
  const box = gridBox(4, [0.9, 0.5, 0])
  const result = checkRigidBody(box, [
    { kind: 'rests', target: { type: 'vertex', ids: [0] }, radius: 0.5 },
  ])
  expect(freeCount(result.eigenvalues)).toBe(3)
})
