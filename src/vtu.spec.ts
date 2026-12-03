import { readFileSync } from 'node:fs'
import { inflateSync } from 'node:zlib'
import { initSync, load_stl } from '@wasm'
import { beforeAll, expect, it } from 'vitest'
import { toMesh, toVolumeMesh } from './mesh'
import { axisRotation } from './orientation'
import { resultVtu } from './vtu'

beforeAll(() => initSync({ module: readFileSync('crates/core/pkg/feather_core_bg.wasm') }))

const [L, B, E, NU, F] = [100, 10, 2000, 0.3, 10]

const BOX = [
  [0, 0],
  [B, 0],
  [B, B],
  [0, B],
]
const BOX_TRIANGLES = [
  [0, 1, 2],
  [0, 2, 3],
]
const GROOVE = [
  [0, 0],
  [B, 0],
  [B, B],
  [6, B],
  [6, 7],
  [4, 7],
  [4, B],
  [0, B],
]
const GROOVE_TRIANGLES = [
  [0, 1, 4],
  [1, 2, 3],
  [1, 3, 4],
  [0, 4, 5],
  [0, 5, 7],
  [5, 6, 7],
]

const facet = (...vertices: string[]) =>
  `facet normal 0 0 0\nouter loop\n${vertices.map((v) => `vertex ${v}\n`).join('')}endloop\nendfacet\n`

/** ASCII STL of the (y, z) section extruded from x = 0 to x = L. */
function beamStl(section: number[][], triangles: number[][]) {
  const at = (i: number, x: number) => [x, ...section[i]!].join(' ')
  let body = ''
  for (const [a, b, c] of triangles)
    body += facet(at(a!, 0), at(c!, 0), at(b!, 0)) + facet(at(a!, L), at(b!, L), at(c!, L))
  section.forEach((_, i) => {
    const j = (i + 1) % section.length
    body += facet(at(i, 0), at(j, 0), at(j, L)) + facet(at(i, 0), at(j, L), at(i, L))
  })
  return new TextEncoder().encode(`solid beam\n${body}endsolid beam\n`)
}

function readArrays(text: string) {
  const arrays = new Map<string, ArrayBuffer>()
  for (const [, name, content] of text.matchAll(/Name="(\w+)"[^>]*format="binary">([^<]*)</g)) {
    const header = new BigUint64Array(
      new Uint8Array(Buffer.from(content!.slice(0, 44), 'base64')).buffer,
    )
    const compressed = Buffer.from(content!.slice(44), 'base64')
    expect([header[0], Number(header[3])]).toEqual([1n, compressed.length])
    const raw = new Uint8Array(inflateSync(compressed))
    expect(raw.length).toBe(Number(header[1]))
    arrays.set(name!, raw.buffer)
  }
  return arrays
}

async function solveBeam(stl: Uint8Array, wall: number, infill: number) {
  const part = load_stl(stl)
  const surface = toMesh(part, false)
  const faceAt = (x: number) => {
    const off = new Set<number>()
    surface.faceIds.forEach((id, vertex) => {
      if (Math.abs(surface.positions[vertex * 3]! - x) > 1e-6) off.add(id)
    })
    return surface.faceIds.find((id) => !off.has(id))!
  }
  const mesh = toVolumeMesh(part.mesh(wall, infill, undefined, undefined, undefined, false))
  const none = new Uint32Array()
  const solution = part.solve(
    new Float64Array([E, NU, 0]),
    new Float64Array(3),
    1,
    new Uint32Array([faceAt(0)]),
    none,
    none,
    none,
    none,
    new Uint32Array([faceAt(L)]),
    new Uint32Array([0]),
    new Float64Array([1, 0, 0, -F]),
    undefined,
    wall,
    infill,
    false,
    false,
    false,
  )
  const result = {
    mesh,
    nodePositions: mesh.linePositions,
    volumeDisplacement: solution.volumeDisplacement,
    stressComponents: solution.stressComponents,
    nodeRegions: solution.nodeRegions,
    volumePlasticStrain: solution.volumePlasticStrain,
  }
  solution.free()
  part.free()
  return { mesh, text: await resultVtu(result, axisRotation(0, 90), 1) }
}

const CORNER_TETS: Record<number, number[][]> = {
  24: [[0, 1, 2, 3]],
  26: [
    [0, 1, 2, 3],
    [1, 2, 3, 4],
    [2, 3, 4, 5],
  ],
  27: [
    [0, 1, 2, 4],
    [0, 2, 3, 4],
  ],
}

it.each([
  ['tet-only box', BOX, BOX_TRIANGLES, 0, 1],
  ['grooved walls', GROOVE, GROOVE_TRIANGLES, 2, 0.2],
])(
  'writes a %s cantilever beam that reads back with valid cells',
  async (_, section, triangles, wall, infill) => {
    const { mesh, text } = await solveBeam(beamStl(section, triangles), wall, infill)
    const arrays = readArrays(text.slice(text.indexOf('</CellData>')))
    const points = new Float32Array(arrays.get('Points')!)
    const connectivity = new Int32Array(arrays.get('connectivity')!)
    const offsets = new Int32Array(arrays.get('offsets')!)
    const types = new Uint8Array(arrays.get('types')!)
    const regions = new Uint8Array(readArrays(text.slice(text.indexOf('<CellData'))).get('region')!)
    const count = (type: number) => types.filter((value) => value === type).length
    expect([count(24), count(26), count(27)]).toEqual([
      mesh.tetCount,
      mesh.prismCount,
      mesh.pyramidCount,
    ])
    expect(mesh.prismCount > 0 && mesh.pyramidCount > 0).toBe(wall > 0)
    expect(new Set(regions)).toEqual(wall > 0 ? new Set([0, 1]) : new Set([0]))

    let start = 0
    offsets.forEach((end, cell) => {
      const nodes = connectivity.subarray(start, end)
      for (const tet of CORNER_TETS[types[cell]!]!) {
        const [a, b, c, d] = tet.map((i) => points.subarray(nodes[i]! * 3, nodes[i]! * 3 + 3))
        const u = [0, 1, 2].map((k) => b![k]! - a![k]!)
        const v = [0, 1, 2].map((k) => c![k]! - a![k]!)
        const w = [0, 1, 2].map((k) => d![k]! - a![k]!)
        const volume =
          u[0]! * (v[1]! * w[2]! - v[2]! * w[1]!) -
          u[1]! * (v[0]! * w[2]! - v[2]! * w[0]!) +
          u[2]! * (v[0]! * w[1]! - v[1]! * w[0]!)
        expect(volume, `cell ${cell} type ${types[cell]} tet ${tet}`).toBeGreaterThan(0)
      }
      start = end
    })

    if (wall > 0) return
    const displacement = new Float32Array(readArrays(text).get('displacement')!)
    const tip: number[] = []
    for (let node = 0; node < points.length / 3; node++)
      if (Math.abs(points[node * 3]! - L) < 1e-4) tip.push(displacement[node * 3 + 1]!)
    const inertia = B ** 4 / 12
    const shear = (F * L) / (((5 / 6) * E) / (2 * (1 + NU))) / B ** 2
    const expected = (F * L ** 3) / (3 * E * inertia) + shear
    const mean = tip.reduce((sum, value) => sum + value, 0) / tip.length
    expect(Math.abs(mean - expected) / expected).toBeLessThan(0.05)
  },
  120_000,
)
