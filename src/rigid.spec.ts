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
