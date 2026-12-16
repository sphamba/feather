import { describe, expect, it } from 'vitest'
import { elementFaces, keptFaces, sectionOutline, sliceCap, tetAspectRatios } from './slice'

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

  it('winds the cap triangles around the given normal', () => {
    const area = (normal: number[]) => {
      const cap = sliceCap(positions, tets, values, zeroDisplacement, [0.2, 0.2, 0.2], normal, 0)
      let sum = 0
      for (let at = 0; at < cap.positions.length; at += 9) {
        const [ax, ay, az, bx, by, bz, cx, cy, cz] = cap.positions.subarray(at, at + 9)
        const u = [bx! - ax!, by! - ay!, bz! - az!]
        const v = [cx! - ax!, cy! - ay!, cz! - az!]
        const facing =
          (u[1]! * v[2]! - u[2]! * v[1]!) * normal[0]! +
          (u[2]! * v[0]! - u[0]! * v[2]!) * normal[1]! +
          (u[0]! * v[1]! - u[1]! * v[0]!) * normal[2]!
        expect(facing).toBeGreaterThan(0)
        sum += facing
      }
      return sum
    }
    const cut = area([1, 0, 0])
    expect(cut).toBeGreaterThan(0)
    expect(area([-1, 0, 0])).toBeCloseTo(cut)
    expect(area([0, -1, 0])).toBeCloseTo(cut)
    expect(area([0, 0, -1])).toBeCloseTo(cut)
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

const TET_EDGES = [
  [0, 1],
  [1, 2],
  [2, 0],
  [0, 3],
  [1, 3],
  [2, 3],
]
const PYRAMID_EDGES = [
  [0, 1],
  [1, 2],
  [2, 3],
  [3, 0],
  [0, 4],
  [1, 4],
  [2, 4],
  [3, 4],
]
const PRISM_EDGES = [
  [0, 1],
  [1, 2],
  [2, 0],
  [3, 4],
  [4, 5],
  [5, 3],
  [0, 3],
  [1, 4],
  [2, 5],
]
const PRISM_A = [
  [0, 0, 0],
  [1, 0, 0],
  [1, 1, 0],
  [0, 0, 1],
  [1, 0, 1],
  [1, 1, 1],
]

function twistedCap(cells: number[][][], origin: number[], normal: number[]) {
  const coordinates: number[] = []
  const ids = new Map<string, number>()
  const node = (point: number[]) => {
    const key = point.join()
    if (!ids.has(key)) {
      ids.set(key, ids.size)
      coordinates.push(...point)
    }
    return ids.get(key)!
  }
  const connectivity: Record<number, number[]> = { 4: [], 5: [], 6: [] }
  for (const corners of cells) {
    const edges = { 4: TET_EDGES, 5: PYRAMID_EDGES, 6: PRISM_EDGES }[corners.length]!
    connectivity[corners.length]!.push(
      ...corners.map(node),
      ...edges.map(([a, b]) => node(corners[a!]!.map((v, axis) => (v + corners[b!]![axis]!) / 2))),
    )
  }
  const displacement = coordinates.map((_, index) => {
    const [x, y, z] = coordinates.slice(index - (index % 3), index - (index % 3) + 3)
    return 0.3 * [y! * z!, z! * x!, x! * y!][index % 3]!
  })
  const zeros = new Float32Array(coordinates.length / 3)
  return sliceCap(
    coordinates,
    connectivity[4]!,
    zeros,
    displacement,
    origin,
    normal,
    1,
    connectivity[6],
    [],
    zeros,
    connectivity[5],
  ).positions
}

function openEdgeDegrees(positions: ArrayLike<number>): number[] {
  const vertices: number[][] = []
  const id = (offset: number) => {
    const point = [0, 1, 2].map((axis) => positions[offset + axis]!)
    const found = vertices.findIndex((other) =>
      other.every((value, axis) => Math.abs(value - point[axis]!) < 1e-5),
    )
    return found >= 0 ? found : vertices.push(point) - 1
  }
  const edges = new Map<string, number>()
  for (let triangle = 0; triangle < positions.length; triangle += 9) {
    const corners = [0, 1, 2].map((vertex) => id(triangle + vertex * 3))
    for (let side = 0; side < 3; side++) {
      const key = [corners[side]!, corners[(side + 1) % 3]!].sort((a, b) => a - b).join()
      edges.set(key, (edges.get(key) ?? 0) + 1)
    }
  }
  const degrees = vertices.map(() => 0)
  for (const [key, count] of edges) {
    if (count !== 1) continue
    for (const vertex of key.split(',')) degrees[Number(vertex)]!++
  }
  return degrees.filter((degree) => degree > 0)
}

describe('sliceCap on deformed neighbours', () => {
  it.each([
    [
      'two prisms',
      [
        PRISM_A,
        [
          [1, 1, 0],
          [1, 0, 0],
          [2, 0.5, 0],
          [1, 1, 1],
          [1, 0, 1],
          [2, 0.5, 1],
        ],
      ],
      [1, 0.5, 0.45],
      [0.2, 0.1, 1],
    ],
    [
      'a prism and a pyramid',
      [
        PRISM_A,
        [
          [0, 0, 0],
          [1, 0, 0],
          [1, 0, 1],
          [0, 0, 1],
          [0.5, -0.8, 0.5],
        ],
      ],
      [0.5, 0, 0.45],
      [0.2, 0.1, 1],
    ],
    [
      'a prism and a tetrahedron',
      [
        PRISM_A,
        [
          [0, 0, 0],
          [1, 0, 0],
          [1, 1, 0],
          [0.8, 0.4, -1],
        ],
      ],
      [0.7, 0.3, 0],
      [1, 0.3, 0.2],
    ],
  ])('closes the cap between %s', (_, cells, origin, normal) => {
    const degrees = openEdgeDegrees(twistedCap(cells, origin, normal))
    expect(degrees.length).toBeGreaterThan(3)
    expect(degrees.filter((degree) => degree !== 2)).toEqual([])
  })
})

describe('element slice', () => {
  const EDGES = [0, 1, 1, 2, 0, 2, 0, 3, 1, 3, 2, 3]
  /** TET10 elements with straight edges from the corner nodes of each element. */
  function tet10Mesh(corners: number[][], elements: number[][]) {
    const nodes = corners.flat()
    const tets: number[] = []
    for (const element of elements) {
      tets.push(...element)
      for (let k = 0; k < EDGES.length; k += 2) {
        const [a, b] = [corners[element[EDGES[k]!]!]!, corners[element[EDGES[k + 1]!]!]!]
        tets.push(nodes.length / 3)
        nodes.push(...a.map((value, axis) => (value + b[axis]!) / 2))
      }
    }
    const mesh = { tets: new Uint32Array(tets), prisms: [], pyramids: [] }
    return { nodes: new Float64Array(nodes), mesh, faces: elementFaces(mesh) }
  }
  const pair = tet10Mesh(
    [
      [0, 0, 0],
      [1, 0, 0],
      [0, 1, 0],
      [0, 0, 1],
      [0, 0, -1],
    ],
    [
      [0, 1, 2, 3],
      [0, 2, 1, 4],
    ],
  )
  const kept = (origin: number[], normal: number[], mesh = pair) =>
    keptFaces(mesh.nodes, mesh.mesh, mesh.faces, new Float32Array(2), origin, normal)
  const triangles = (faces: { positions: Float32Array }) => faces.positions.length / 9

  it('gives 1 for a regular tetrahedron and more for a flat one', () => {
    const regular = tet10Mesh(
      [
        [1, 1, 1],
        [1, -1, -1],
        [-1, 1, -1],
        [-1, -1, 1],
      ],
      [[0, 1, 2, 3]],
    )
    expect(tetAspectRatios(regular.nodes, regular.mesh.tets)[0]).toBeCloseTo(1, 5)
    const flat = tet10Mesh(
      [
        [0, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [0.3, 0.3, 0.05],
      ],
      [[0, 1, 2, 3]],
    )
    expect(tetAspectRatios(flat.nodes, flat.mesh.tets)[0]).toBeGreaterThan(1)
  })

  it('pairs the shared face of 2 tetrahedra', () => {
    expect(Array.from(pair.faces.neighbor).filter((face) => face >= 0)).toHaveLength(2)
  })

  it('hides an element with all corners on the hidden side or on the plane', () => {
    const faces = kept([0, 0, 0], [0, 0, -1])
    expect(triangles(faces)).toBe(4 * 4)
    for (let i = 2; i < faces.positions.length; i += 3)
      expect(faces.positions[i]).toBeGreaterThanOrEqual(0)
  })

  it('gives the outer faces of 2 cut tetrahedra and not the shared face', () => {
    const faces = kept([0.3, 0, 0], [1, 0, 0])
    expect(triangles(faces)).toBe(6 * 4)
    for (let t = 0; t < triangles(faces); t++)
      expect([2, 5, 8].every((offset) => faces.positions[t * 9 + offset] === 0)).toBe(false)
    expect(faces.edges.length).toBe(6 * 6 * 6)
  })

  it('finds the element of a boundary triangle and of a boundary quadrilateral', () => {
    const mesh = { tets: [], prisms: prism, pyramids: [] }
    const triangle = [0, 2, 1, 8, 7, 6]
    const quad = [0, 1, 4, 3, 6, 13, 9, 12]
    expect(Array.from(elementFaces(mesh, triangle, quad).boundary)).toEqual([0, 0])
    expect(Array.from(elementFaces(mesh, [], [0, 1, 2, 3, 6, 7, 8, 9]).boundary)).toEqual([
      0xffffffff,
    ])
  })

  it('gives the faces of a prism and a pyramid', () => {
    for (const [nodes, mesh, count] of [
      [prismPositions, { tets: [], prisms: prism, pyramids: [] }, 32],
      [pyramidPositions, { tets: [], prisms: [], pyramids: pyramid }, 24],
    ] as const) {
      const faces = keptFaces(nodes, mesh, elementFaces(mesh), [0], [100, 0, 0], [1, 0, 0])
      expect(triangles(faces)).toBe(count)
      expect(faces.values.every((value) => value === 0)).toBe(true)
    }
  })

  it('gives the section outline of one TET10', () => {
    const one = tet10Mesh(
      [
        [0, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [0, 0, 1],
      ],
      [[0, 1, 2, 3]],
    )
    const outline = sectionOutline(one.nodes, one.mesh, one.faces, [0, 0, 0.25], [0, 0, 1])
    let length = 0
    for (let i = 0; i < outline.length; i += 6) {
      expect([outline[i + 2], outline[i + 5]]).toEqual([0.25, 0.25])
      length += Math.hypot(...[0, 1, 2].map((axis) => outline[i + 3 + axis]! - outline[i + axis]!))
    }
    expect(length).toBeCloseTo(0.75 * (2 + Math.SQRT2), 5)
  })
})
