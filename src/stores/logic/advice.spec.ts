import { expect, it } from 'vitest'
import type { GeneratedMesh } from '@/engine/core'
import type { PartMesh } from '@/model/mesh'
import { identityRotation, type Vector3 } from '@/model/orientation'
import {
  estimateSafety,
  faceName,
  failureIndices,
  infillOption,
  printCandidates,
  printOptions,
  rankOptions,
  type PrintOption,
} from './advice'
import { infillStrength, valuesOf, FILAMENTS } from './material'
import { updateSafety, type StressResult } from './safety'
import { faceOnPlate } from '@/stores/use-print'

const M = 1.89
const N = 1.37
const S = (r: number) => infillStrength(r, M)

/** A surface of separate faces, each a list of triangles. */
function faceMesh(faces: Vector3[][][]): PartMesh {
  const triangles = faces.flatMap((face, id) => face.map((triangle) => ({ id, triangle })))
  return {
    positions: new Float32Array(triangles.flatMap(({ triangle }) => triangle.flat())),
    normals: new Float32Array(triangles.length * 9),
    indices: new Uint32Array(triangles.flatMap((_, i) => [3 * i, 3 * i + 1, 3 * i + 2])),
    faceIds: new Uint32Array(),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array(triangles.map(({ id }) => id)),
    vertexPositions: new Float32Array(),
    faceCount: faces.length,
    edgeCount: 0,
  }
}

const quad = (a: Vector3, b: Vector3, c: Vector3, d: Vector3): Vector3[][] => [
  [a, b, c],
  [a, c, d],
]

/** Bottom and top (area 10), a +X side (area 3), a small -Y side (area 0.5), a folded face (area 4). */
const plate = faceMesh([
  quad([0, 0, 0], [0, 5, 0], [2, 5, 0], [2, 0, 0]),
  quad([0, 0, 1], [2, 0, 1], [2, 5, 1], [0, 5, 1]),
  quad([2, 0, 0], [2, 3, 0], [2, 3, 1], [2, 0, 1]),
  quad([0, 0, 0], [0.5, 0, 0], [0.5, 0, 1], [0, 0, 1]),
  [
    [
      [0, 0, 2],
      [2, 0, 2],
      [0, 2, 2],
    ],
    [
      [0, 0, 3],
      [0, 2, 3],
      [2, 0, 3],
    ],
  ],
])

const close = (actual: number[], expected: number[]) =>
  actual.forEach((value, axis) => expect(value).toBeCloseTo(expected[axis]!))

it('keeps the current direction and the flat faces with 5 % of the area, with no parallel directions', () => {
  const candidates = printCandidates(plate, identityRotation())
  expect(candidates.map(({ face, rank }) => [face, rank])).toEqual([
    [null, -1],
    [2, 2],
  ])
  close(candidates[0]!.direction, [0, 0, 1])
  close(candidates[1]!.direction, [-1, 0, 0])
  expect(faceName(plate, candidates[1]!, identityRotation())).toBe(
    'the 3rd largest flat face (+X side)',
  )
  expect(faceName(plate, candidates[0]!, identityRotation())).toBe('the current print direction')

  const onSide = faceOnPlate(plate, 2, identityRotation())!
  expect(printCandidates(plate, onSide).map(({ face }) => face)).toEqual([null, 0])
})

it('scales the core safety by (r2/r)^(m-n) for more infill and by the strength for less', () => {
  const volumes = { wall: 1, core: 1 }
  const fi = { wall: 0, core: 1 }
  expect(estimateSafety(fi, 0.2, 0.4, M, N, volumes)).toBeCloseTo(2 ** (M - N))
  expect(estimateSafety(fi, 0.4, 0.2, M, N, volumes)).toBeCloseTo(0.5 ** M)
  expect(estimateSafety(fi, 0.3, 0.3, M, N, volumes)).toBeCloseTo(1)
})

it('bounds the wall load for less infill with the side-by-side stiffness and ignores the gain for more', () => {
  const volumes = { wall: 2, core: 3 }
  const fi = { wall: 1, core: 0 }
  const stiffness = (r: number) => 2 + 3 * r ** N
  expect(estimateSafety(fi, 0.4, 0.1, M, N, volumes)).toBeCloseTo(stiffness(0.1) / stiffness(0.4))
  expect(estimateSafety(fi, 0.4, 0.8, M, N, volumes)).toBe(1)
})

it('stops the strength gain at the cap and uses the solid strength at 100 %', () => {
  const volumes = { wall: 1, core: 4 }
  const fi = { wall: 0, core: 1 }
  const cap = (1 / 1.32) ** (1 / M)
  expect(S(0.9)).toBe(1)
  expect(estimateSafety(fi, 0.2, 0.9, M, N, volumes)).toBeCloseTo((0.2 / 0.9) ** N / S(0.2))
  expect(estimateSafety(fi, 0.2, 0.95, M, N, volumes)).toBeLessThan(
    estimateSafety(fi, 0.2, cap, M, N, volumes),
  )
  const stiffness = (r: number) => 1 + 4 * r ** N
  expect(estimateSafety(fi, 0.2, 1, M, N, volumes)).toBeCloseTo(
    (0.2 ** N * stiffness(1)) / (S(0.2) * stiffness(0.2)),
  )
})

it('estimates less infill from a solid result with all nodes as possible core and wall nodes', () => {
  const solid = { wall: 0, core: 1 }
  const fi = { wall: 0.5, core: 0.5 }
  expect(estimateSafety(fi, 1, 0.5, M, N, solid)).toBeCloseTo(Math.min(2 * S(0.5), 2 * 0.5 ** N))
  expect(estimateSafety(fi, 1, 1, M, N, solid)).toBeCloseTo(2)
})

it('rounds the infill up to a 5 % step from 5 % to 100 %', () => {
  const volumes = { wall: 1, core: 1 }
  const fi = { wall: 0, core: 0.5 }
  const at = (r: number) => estimateSafety(fi, 0.2, r, M, N, volumes)
  expect(infillOption(fi, 20, at(0.31), M, N, volumes)).toEqual({
    infill: 35,
    safetyFactor: at(0.35),
  })
  expect(infillOption(fi, 20, 1e-3, M, N, volumes).infill).toBe(5)
  const best = infillOption(fi, 20, 100, M, N, volumes)
  expect(best.safetyFactor).toBeLessThan(100)
  expect(best.safetyFactor).toBe(
    Math.max(...Array.from({ length: 20 }, (_, i) => at((i + 1) * 0.05))),
  )
  expect(infillOption(fi, 22, 2, M, N, volumes).infill).toBe(22)
})

const option = (face: number | null, infill: number, safetyFactor: number): PrintOption => ({
  face,
  rank: face ?? -1,
  direction: [0, 0, 1],
  infill,
  safetyFactor,
})

it('ranks the least infill first, then the higher safety, then the current direction', () => {
  const ranked = rankOptions(
    [
      option(1, 30, 2.5),
      option(null, 30, 2.6),
      option(2, 30, 2.6),
      option(3, 25, 2.1),
      option(4, 5, 1),
    ],
    2,
  )
  expect(ranked.map(({ face }) => face)).toEqual([3, null, 2, 1, 4])
  const short = rankOptions([option(1, 100, 1.2), option(null, 85, 1.4), option(2, 90, 1.4)], 2)
  expect(short.map(({ face }) => face)).toEqual([null, 2, 1])
})

const generated = (wallVolume: number, coreVolume: number) =>
  ({ wallVolume, coreVolume }) as GeneratedMesh

/** Node 0 is a wall node and node 1 is a core node, both with tension along Z. */
function tension(wall: number, core: number, coreVolume = 1): StressResult {
  return {
    mesh: generated(1, coreVolume),
    stressComponents: new Float32Array([0, 0, wall, 0, 0, 0, 0, 0, core, 0, 0, 0]),
    coreStressComponents: new Float32Array([0, 0, core, 0, 0, 0, 0, 0, core, 0, 0, 0]),
    nodeRegions: new Uint8Array([0, 1]),
    nodePositions: new Float32Array(6),
    volumeDisplacement: new Float32Array(),
    surfaceNodes: new Uint32Array([0, 1]),
    maxDeformation: 0,
    maxDeformationAt: [0, 0, 0],
    maxDeformationNode: 0,
    maxVonMises: wall,
    maxVonMisesAt: [0, 0, 0],
    loadFraction: 1,
    maxStrain: 0,
    warnings: [],
    maxPlasticStrain: 0,
    openFaces: new Uint32Array(),
    fields: {
      displacement: new Float32Array(),
      deformation: new Float32Array(),
      stress: new Float32Array(),
    },
  }
}

const PLA = valuesOf(FILAMENTS[0]!)
const solved = (stress: StressResult, infill: number) =>
  updateSafety(stress, [0, 0, 1], PLA.strengthXY, PLA.strengthZ, PLA.shearZ, infill / 100, M)

it('takes the wall and core failure indices that give the minimum safety factor', () => {
  const result = solved(tension(5, 0.5), 20)
  const fi = failureIndices(result, false)
  expect(fi.wall).toBeCloseTo(5 / PLA.strengthZ)
  expect(fi.core).toBeCloseTo(0.5 / (PLA.strengthZ * S(0.2)))
  expect(1 / Math.max(fi.wall, fi.core)).toBeCloseTo(result.minSafetyFactor)
})

it('advises a side face, which takes the tension in the layer plane', () => {
  const candidates = printCandidates(plate, identityRotation())
  const [best, current] = printOptions(solved(tension(10, 0.2), 20), candidates, PLA, 20, 2)
  expect(best!.face).toBe(2)
  expect(current!.face).toBeNull()
  expect(best!.infill).toBeLessThanOrEqual(current!.infill)
  expect(best!.safetyFactor).toBeGreaterThanOrEqual(2)
})

it('gives the best option below the target when no option reaches it', () => {
  const candidates = printCandidates(plate, identityRotation())
  const [best, ...others] = printOptions(solved(tension(40, 2), 20), candidates, PLA, 20, 2)
  expect(best!.safetyFactor).toBeLessThan(2)
  for (const other of others) expect(other.safetyFactor).toBeLessThanOrEqual(best!.safetyFactor)
  expect(best!.face).toBe(2)
})
