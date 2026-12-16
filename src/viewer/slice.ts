const TET10_TETS = [
  0, 4, 6, 7, 4, 1, 5, 8, 6, 5, 2, 9, 7, 8, 9, 3, 4, 5, 6, 9, 4, 6, 7, 9, 4, 7, 8, 9, 4, 8, 5, 9,
]
const PYRAMID_TETS = [
  0, 5, 13, 9, 0, 13, 8, 9, 1, 6, 13, 10, 1, 13, 5, 10, 2, 7, 13, 11, 2, 13, 6, 11, 3, 8, 13, 12, 3,
  13, 7, 12, 9, 10, 11, 4, 9, 11, 12, 4, 9, 10, 11, 13, 9, 11, 12, 13, 5, 9, 10, 13, 6, 10, 11, 13,
  7, 11, 12, 13, 8, 12, 9, 13,
]
const PYRAMID_BASE_CENTRE = [-0.25, -0.25, -0.25, -0.25, 0, 0.5, 0.5, 0.5, 0.5, 0, 0, 0, 0]
const PRISM_TETS = [0, 1, 2, 5, 0, 1, 5, 4, 0, 4, 5, 3]
const PRISM_REFINEMENT = [
  0, 6, 8, 12, 15, 17, 1, 6, 7, 13, 15, 16, 2, 7, 8, 14, 16, 17, 6, 7, 8, 15, 16, 17, 3, 11, 9, 12,
  17, 15, 4, 10, 9, 13, 16, 15, 5, 11, 10, 14, 17, 16, 15, 16, 17, 9, 10, 11,
]

function penta15Values(xi: number, eta: number, z: number): number[] {
  const c = [1 - xi - eta, xi, eta]
  const h = [(1 - z) / 2, (1 + z) / 2]
  const v = 1 - z * z
  const triangle = [
    c[0]! * (2 * c[0]! - 1),
    xi * (2 * xi - 1),
    eta * (2 * eta - 1),
    4 * xi * c[0]!,
    4 * xi * eta,
    4 * eta * c[0]!,
  ]
  const values = Array.from({ length: 15 }, () => 0)
  for (let face = 0; face < 2; face++) {
    for (let i = 0; i < 3; i++) {
      values[i + 3 * face] = triangle[i]! * h[face]! - (c[i]! * v) / 2
      values[i + 6 + 3 * face] = triangle[i + 3]! * h[face]!
    }
  }
  for (let i = 0; i < 3; i++) values[i + 12] = c[i]! * v
  return values
}

const PRISM_CENTRES = [
  penta15Values(0.5, 0, 0),
  penta15Values(0.5, 0.5, 0),
  penta15Values(0, 0.5, 0),
]

export function sliceCap(
  positions: ArrayLike<number>,
  tets: ArrayLike<number>,
  values: ArrayLike<number>,
  displacement: ArrayLike<number>,
  origin: ArrayLike<number>,
  normal: ArrayLike<number>,
  scale: number,
  prisms: ArrayLike<number> = [],
  rawCells: ArrayLike<number> = [],
  coreValues: ArrayLike<number> = values,
  pyramids: ArrayLike<number> = [],
  elementValues?: ArrayLike<number>,
): { positions: Float32Array; values: Float32Array } {
  const length = Math.hypot(normal[0]!, normal[1]!, normal[2]!)
  let sign = 1
  for (let axis = 0; axis < 3; axis++) {
    if (normal[axis] !== 0) {
      sign = normal[axis]! < 0 ? -1 : 1
      break
    }
  }
  const n = [0, 1, 2].map((axis) => (sign * normal[axis]!) / (length || 1))
  const result = { positions: [] as number[], values: [] as number[] }
  const points = Array.from({ length: 18 }, () => [0, 0, 0])
  const cellValues = new Float64Array(18)
  const corners = [0, 0, 0, 0]
  const distances = [0, 0, 0, 0]
  const polygon: number[] = []
  const polygonValues: number[] = []

  function cutTet() {
    polygon.length = 0
    polygonValues.length = 0
    let onPlane = 0
    let offPlane = 0
    for (let corner = 0; corner < 4; corner++) {
      const point = points[corners[corner]!]!
      distances[corner] = n.reduce(
        (sum, component, axis) => sum + component * (point[axis]! - origin[axis]!),
        0,
      )
      if (distances[corner] !== 0) {
        offPlane = distances[corner]!
        continue
      }
      onPlane++
      polygon.push(...point)
      polygonValues.push(cellValues[corners[corner]!]!)
    }
    if (onPlane === 4 || (onPlane === 3 && offPlane > 0)) return
    for (let a = 0; a < 4; a++) {
      for (let b = a + 1; b < 4; b++) {
        const da = distances[a]!
        const db = distances[b]!
        if (da * db >= 0) continue
        const from = points[corners[a]!]!
        const to = points[corners[b]!]!
        const t = da / (da - db)
        for (let axis = 0; axis < 3; axis++)
          polygon.push(from[axis]! + t * (to[axis]! - from[axis]!))
        polygonValues.push(
          cellValues[corners[a]!]! + t * (cellValues[corners[b]!]! - cellValues[corners[a]!]!),
        )
      }
    }
    const cuts = polygonValues.length
    if (cuts !== 3 && cuts !== 4) return
    const order = cuts === 3 ? [0, 1, 2] : [0, 1, 3, 2]
    const ux = polygon[3]! - polygon[0]!
    const uy = polygon[4]! - polygon[1]!
    const uz = polygon[5]! - polygon[2]!
    const last = (order.length - 1) * 3
    const vx = polygon[last]! - polygon[0]!
    const vy = polygon[last + 1]! - polygon[1]!
    const vz = polygon[last + 2]! - polygon[2]!
    const facing =
      (uy * vz - uz * vy) * normal[0]! +
      (uz * vx - ux * vz) * normal[1]! +
      (ux * vy - uy * vx) * normal[2]!
    if (facing < 0) order.reverse()
    for (let i = 1; i + 1 < order.length; i++) {
      for (const vertex of [order[0]!, order[i]!, order[i + 1]!]) {
        for (let axis = 0; axis < 3; axis++) result.positions.push(polygon[vertex * 3 + axis]!)
        result.values.push(polygonValues[vertex]!)
      }
    }
  }

  for (let tet = 0; tet + 9 < tets.length; tet += 10) {
    const sourceValues = rawCells[tet / 10] === 0 ? coreValues : values
    for (let local = 0; local < 10; local++) {
      const node = tets[tet + local]!
      for (let axis = 0; axis < 3; axis++)
        points[local]![axis] = positions[node * 3 + axis]! + scale * displacement[node * 3 + axis]!
      cellValues[local] = elementValues ? elementValues[tet / 10]! : sourceValues[node]!
    }
    for (let subTet = 0; subTet < TET10_TETS.length; subTet += 4) {
      for (let corner = 0; corner < 4; corner++) corners[corner] = TET10_TETS[subTet + corner]!
      cutTet()
    }
  }

  for (let prism = 0; prism + 14 < prisms.length; prism += 15) {
    const sourceValues = rawCells[tets.length / 10 + prism / 15] === 0 ? coreValues : values
    for (let local = 0; local < 15; local++) {
      const node = prisms[prism + local]!
      for (let axis = 0; axis < 3; axis++)
        points[local]![axis] = positions[node * 3 + axis]! + scale * displacement[node * 3 + axis]!
      cellValues[local] = elementValues
        ? elementValues[tets.length / 10 + prism / 15]!
        : sourceValues[node]!
    }
    for (let centre = 0; centre < PRISM_CENTRES.length; centre++) {
      const weights = PRISM_CENTRES[centre]!
      const point = points[centre + 15]!
      point.fill(0)
      let centreValue = 0
      for (let local = 0; local < 15; local++) {
        for (let axis = 0; axis < 3; axis++)
          point[axis] = point[axis]! + weights[local]! * points[local]![axis]!
        centreValue += weights[local]! * cellValues[local]!
      }
      cellValues[centre + 15] = centreValue
    }
    for (let subPrism = 0; subPrism < PRISM_REFINEMENT.length; subPrism += 6) {
      for (let tet = 0; tet < PRISM_TETS.length; tet += 4) {
        for (let corner = 0; corner < 4; corner++)
          corners[corner] = PRISM_REFINEMENT[subPrism + PRISM_TETS[tet + corner]!]!
        cutTet()
      }
    }
  }

  for (let pyramid = 0; pyramid + 12 < pyramids.length; pyramid += 13) {
    const cell = tets.length / 10 + prisms.length / 15 + pyramid / 13
    const sourceValues = rawCells[cell] === 0 ? coreValues : values
    for (let local = 0; local < 13; local++) {
      const node = pyramids[pyramid + local]!
      for (let axis = 0; axis < 3; axis++)
        points[local]![axis] = positions[node * 3 + axis]! + scale * displacement[node * 3 + axis]!
      cellValues[local] = elementValues ? elementValues[cell]! : sourceValues[node]!
    }
    const centre = points[13]!
    centre.fill(0)
    cellValues[13] = 0
    for (let local = 0; local < 13; local++) {
      for (let axis = 0; axis < 3; axis++)
        centre[axis] = centre[axis]! + PYRAMID_BASE_CENTRE[local]! * points[local]![axis]!
      cellValues[13] = cellValues[13]! + PYRAMID_BASE_CENTRE[local]! * cellValues[local]!
    }
    for (let tet = 0; tet < PYRAMID_TETS.length; tet += 4) {
      for (let corner = 0; corner < 4; corner++) corners[corner] = PYRAMID_TETS[tet + corner]!
      cutTet()
    }
  }

  return {
    positions: new Float32Array(result.positions),
    values: new Float32Array(result.values),
  }
}

export interface ElementMesh {
  tets: ArrayLike<number>
  prisms: ArrayLike<number>
  pyramids: ArrayLike<number>
  /** 1 for a wall cell, 0 for an infill cell, in the order tetrahedra, prisms, pyramids. */
  rawCells?: ArrayLike<number>
}

/** Element colors in the order tetrahedron, prism, pyramid, then the color of an element that is not rated. */
export const ELEMENT_COLORS = ['#0072B2', '#E69F00', '#009E73', '#A0A6AD']
export const ELEMENT_NAMES = ['Tetrahedron', 'Prism', 'Pyramid']
export const PRINT_NAMES = ['Infill', 'Wall']
export const ASPECT_RATIO_MAX = 10

/**
 * The faces of each element type. A triangle face has its corners, then the midside nodes of the
 * edges 0-1, 1-2 and 2-0. A quad face has its corners, then the midside nodes of 0-1, 1-2, 2-3 and 3-0.
 */
const ELEMENT_TYPES = [
  {
    key: 'tets',
    size: 10,
    corners: 4,
    faces: [
      [0, 2, 1, 6, 5, 4],
      [0, 1, 3, 4, 8, 7],
      [1, 2, 3, 5, 9, 8],
      [0, 3, 2, 7, 9, 6],
    ],
  },
  {
    key: 'prisms',
    size: 15,
    corners: 6,
    faces: [
      [0, 2, 1, 8, 7, 6],
      [3, 4, 5, 9, 10, 11],
      [0, 1, 4, 3, 6, 13, 9, 12],
      [1, 2, 5, 4, 7, 14, 10, 13],
      [2, 0, 3, 5, 8, 12, 11, 14],
    ],
  },
  {
    key: 'pyramids',
    size: 13,
    corners: 5,
    faces: [
      [0, 3, 2, 1, 8, 7, 6, 5],
      [0, 1, 4, 5, 10, 9],
      [1, 2, 4, 6, 11, 10],
      [2, 3, 4, 7, 12, 11],
      [3, 0, 4, 8, 9, 12],
    ],
  },
] as const
/** The triangles of a 6-node face, and of an 8-node face around its centre (point 8). */
const FACE_TRIANGLES: Record<number, number[]> = {
  6: [0, 3, 5, 3, 1, 4, 5, 4, 2, 3, 4, 5],
  8: [8, 0, 4, 8, 4, 1, 8, 1, 5, 8, 5, 2, 8, 2, 6, 8, 6, 3, 8, 3, 7, 8, 7, 0],
}
/** The face edges through the midside nodes. */
const FACE_EDGES: Record<number, number[]> = {
  6: [0, 3, 3, 1, 1, 4, 4, 2, 2, 5, 5, 0],
  8: [0, 4, 4, 1, 1, 5, 5, 2, 2, 6, 6, 3, 3, 7, 7, 0],
}
const NONE = 0xffffffff

export interface ElementFaces {
  /** The element of each face. Elements are the tetrahedra, then the prisms, then the pyramids. */
  element: Uint32Array
  /** The face of the neighbor element on the same corners, or -1 on the boundary. */
  neighbor: Int32Array
  /** The element of each boundary face, `NONE` if no element has it. */
  boundary: Uint32Array
}

/** The element type, the offset of its nodes and its first face. */
function locate(mesh: ElementMesh, element: number, out: Int32Array) {
  const tets = mesh.tets.length / 10
  const prisms = mesh.prisms.length / 15
  if (element < tets) out.set([0, element * 10, element * 4])
  else if (element < tets + prisms)
    out.set([1, (element - tets) * 15, tets * 4 + (element - tets) * 5])
  else {
    const pyramid = element - tets - prisms
    out.set([2, pyramid * 13, tets * 4 + prisms * 5 + pyramid * 5])
  }
}

function sortCorners(corners: number[], count: number) {
  for (let k = count; k < 4; k++) corners[k] = NONE
  corners.sort((a, b) => a - b)
}

/**
 * The faces of all the elements, their neighbors, and the element of each boundary face: the 6-node
 * triangles, then the 8-node quadrilaterals.
 */
export function elementFaces(
  mesh: ElementMesh,
  boundaryTriangles: ArrayLike<number> = [],
  boundaryQuads: ArrayLike<number> = [],
): ElementFaces {
  const faceCount =
    (mesh.tets.length / 10) * 4 + (mesh.prisms.length / 15 + mesh.pyramids.length / 13) * 5
  const element = new Uint32Array(faceCount)
  const keys = new Uint32Array(faceCount * 4)
  const corners = [0, 0, 0, 0]
  let nodeCount = 0
  let face = 0
  let index = 0
  for (const type of ELEMENT_TYPES) {
    const nodes = mesh[type.key]
    for (let offset = 0; offset + type.size <= nodes.length; offset += type.size, index++) {
      for (const local of type.faces) {
        const count = local.length === 6 ? 3 : 4
        for (let k = 0; k < count; k++) corners[k] = nodes[offset + local[k]!]!
        sortCorners(corners, count)
        nodeCount = Math.max(nodeCount, corners[count - 1]! + 1)
        keys.set(corners, face * 4)
        element[face++] = index
      }
    }
  }

  const start = new Uint32Array(nodeCount + 1)
  for (let f = 0; f < faceCount; f++) start[keys[f * 4]! + 1]!++
  for (let node = 0; node < nodeCount; node++) start[node + 1]! += start[node]!
  const fill = start.slice(0, nodeCount)
  const order = new Uint32Array(faceCount)
  for (let f = 0; f < faceCount; f++) order[fill[keys[f * 4]!]!++] = f
  const same = (f: number, g: number) =>
    keys[f * 4 + 1] === keys[g * 4 + 1] &&
    keys[f * 4 + 2] === keys[g * 4 + 2] &&
    keys[f * 4 + 3] === keys[g * 4 + 3]

  const neighbor = new Int32Array(faceCount).fill(-1)
  for (let node = 0; node < nodeCount; node++) {
    for (let i = start[node]!; i < start[node + 1]!; i++) {
      const f = order[i]!
      if (neighbor[f]! >= 0) continue
      for (let j = i + 1; j < start[node + 1]!; j++) {
        const g = order[j]!
        if (neighbor[g]! < 0 && same(f, g)) {
          neighbor[f] = g
          neighbor[g] = f
          break
        }
      }
    }
  }

  const triangles = boundaryTriangles.length / 6
  const boundary = new Uint32Array(triangles + boundaryQuads.length / 8).fill(NONE)
  for (let face = 0; face < boundary.length; face++) {
    const [nodes, size, at] =
      face < triangles ? [boundaryTriangles, 6, face] : [boundaryQuads, 8, face - triangles]
    for (let k = 0; k < size / 2; k++) corners[k] = nodes[at * size + k]!
    sortCorners(corners, size / 2)
    const node = corners[0]!
    if (node >= nodeCount) continue
    for (let i = start[node]!; i < start[node + 1]!; i++) {
      const f = order[i]!
      if (
        neighbor[f]! < 0 &&
        keys[f * 4 + 1] === corners[1] &&
        keys[f * 4 + 2] === corners[2] &&
        keys[f * 4 + 3] === corners[3]
      ) {
        boundary[face] = element[f]!
        break
      }
    }
  }
  return { element, neighbor, boundary }
}

/** The normalized radius ratio `R / (3 r)` of the 4 corner nodes of each tetrahedron. 1 is a regular tetrahedron. */
export function tetAspectRatios(nodes: ArrayLike<number>, tets: ArrayLike<number>): Float32Array {
  const ratios = new Float32Array(tets.length / 10)
  const edge = (tet: number, corner: number, axis: number) =>
    nodes[tets[tet * 10 + corner]! * 3 + axis]! - nodes[tets[tet * 10]! * 3 + axis]!
  for (let tet = 0; tet < ratios.length; tet++) {
    const [ax, ay, az, bx, by, bz, cx, cy, cz] = [1, 2, 3].flatMap((corner) =>
      [0, 1, 2].map((axis) => edge(tet, corner, axis)),
    ) as [number, number, number, number, number, number, number, number, number]
    const bc = [by * cz - bz * cy, bz * cx - bx * cz, bx * cy - by * cx]
    const ca = [cy * az - cz * ay, cz * ax - cx * az, cx * ay - cy * ax]
    const ab = [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
    const det = ax * bc[0]! + ay * bc[1]! + az * bc[2]!
    const [aa, bb, cc] = [
      ax * ax + ay * ay + az * az,
      bx * bx + by * by + bz * bz,
      cx * cx + cy * cy + cz * cz,
    ]
    const circumradius =
      Math.hypot(...[0, 1, 2].map((k) => aa * bc[k]! + bb * ca[k]! + cc * ab[k]!)) /
      Math.abs(2 * det)
    const area =
      (Math.hypot(...ab) +
        Math.hypot(...bc) +
        Math.hypot(...ca) +
        Math.hypot(...[0, 1, 2].map((k) => ab[k]! + bc[k]! + ca[k]!))) /
      2
    const inradius = Math.abs(det) / 2 / area
    ratios[tet] = circumradius / (3 * inradius)
  }
  return ratios
}

/**
 * The value of each element: its type (0, 1, 2), its print type (0 infill, 1 wall), or its aspect
 * ratio from 0 (1) to 1 (10 or more). -1 is not rated.
 */
export function elementValues(
  mesh: ElementMesh,
  colorBy: 'type' | 'print' | 'aspect',
  aspectRatios: ArrayLike<number>,
): Float32Array {
  const tets = mesh.tets.length / 10
  const prisms = mesh.prisms.length / 15
  const values = new Float32Array(tets + prisms + mesh.pyramids.length / 13)
  for (let element = 0; element < values.length; element++) {
    if (colorBy === 'type') values[element] = element < tets ? 0 : element < tets + prisms ? 1 : 2
    else if (colorBy === 'print') values[element] = mesh.rawCells?.[element] === 0 ? 0 : 1
    else if (element >= tets) values[element] = -1
    else {
      const ratio = (aspectRatios[element]! - 1) / (ASPECT_RATIO_MAX - 1)
      values[element] = ratio >= 0 ? Math.min(1, ratio) : Number.isNaN(ratio) ? 1 : 0
    }
  }
  return values
}

interface SliceMesh extends ElementMesh {
  nodes: ArrayLike<number>
  boundaryTriangles: ArrayLike<number>
  boundaryQuads?: ArrayLike<number>
}
const sliceData = new WeakMap<SliceMesh, { faces: ElementFaces; aspectRatios: Float32Array }>()

/** The faces and the tetrahedron aspect ratios of a mesh, computed once for each mesh. */
export function meshSliceData(mesh: SliceMesh) {
  let data = sliceData.get(mesh)
  if (!data) {
    data = {
      faces: elementFaces(mesh, mesh.boundaryTriangles, mesh.boundaryQuads),
      aspectRatios: tetAspectRatios(mesh.nodes, mesh.tets),
    }
    sliceData.set(mesh, data)
  }
  return data
}

/** Fills `points` with the nodes of the face (3 values each), then the centre of an 8-node face. */
function facePoints(
  nodes: ArrayLike<number>,
  connectivity: ArrayLike<number>,
  offset: number,
  local: readonly number[],
  points: Float64Array,
) {
  for (let k = 0; k < local.length; k++) {
    const node = connectivity[offset + local[k]!]! * 3
    for (let axis = 0; axis < 3; axis++) points[k * 3 + axis] = nodes[node + axis]!
  }
  if (local.length !== 8) return
  for (let axis = 0; axis < 3; axis++) {
    let centre = 0
    for (let k = 0; k < 8; k++) centre += (k < 4 ? -0.25 : 0.5) * points[k * 3 + axis]!
    points[24 + axis] = centre
  }
}

const signedDistance = (
  points: ArrayLike<number>,
  index: number,
  origin: ArrayLike<number>,
  normal: ArrayLike<number>,
) =>
  normal[0]! * (points[index]! - origin[0]!) +
  normal[1]! * (points[index + 1]! - origin[1]!) +
  normal[2]! * (points[index + 2]! - origin[2]!)

/**
 * The elements with at least one corner node on the visible side (`normal` points to the hidden
 * side), and their faces with no kept neighbor: triangles with outward normals and the value of the
 * element, and the face edges through the midside nodes (6 values per segment).
 */
export function keptFaces(
  nodes: ArrayLike<number>,
  mesh: ElementMesh,
  faces: ElementFaces,
  values: ArrayLike<number>,
  origin: ArrayLike<number>,
  normal: ArrayLike<number>,
): { positions: Float32Array; normals: Float32Array; values: Float32Array; edges: Float32Array } {
  const elementCount = values.length
  const kept = new Uint8Array(elementCount)
  const at = new Int32Array(3)
  for (let element = 0; element < elementCount; element++) {
    locate(mesh, element, at)
    const type = ELEMENT_TYPES[at[0]!]!
    const connectivity = mesh[type.key]
    for (let corner = 0; corner < type.corners; corner++) {
      if (signedDistance(nodes, connectivity[at[1]! + corner]! * 3, origin, normal) < 0) {
        kept[element] = 1
        break
      }
    }
  }
  const { element, neighbor } = faces
  const shown = (f: number) =>
    kept[element[f]!] === 1 && (neighbor[f]! < 0 || kept[element[neighbor[f]!]!] === 0)
  let triangles = 0
  let segments = 0
  for (let f = 0; f < element.length; f++) {
    if (!shown(f)) continue
    locate(mesh, element[f]!, at)
    const size = ELEMENT_TYPES[at[0]!]!.faces[f - at[2]!]!.length
    triangles += FACE_TRIANGLES[size]!.length / 3
    segments += size
  }

  const positions = new Float32Array(triangles * 9)
  const normals = new Float32Array(triangles * 9)
  const triangleValues = new Float32Array(triangles * 3)
  const edges = new Float32Array(segments * 6)
  const points = new Float64Array(27)
  const centroid = [0, 0, 0]
  const outward = [0, 0, 0]
  let vertex = 0
  let edge = 0
  for (let f = 0; f < element.length; f++) {
    if (!shown(f)) continue
    locate(mesh, element[f]!, at)
    const type = ELEMENT_TYPES[at[0]!]!
    const connectivity = mesh[type.key]
    const local = type.faces[f - at[2]!]!
    centroid.fill(0)
    for (let corner = 0; corner < type.corners; corner++) {
      const node = connectivity[at[1]! + corner]! * 3
      for (let axis = 0; axis < 3; axis++) centroid[axis]! += nodes[node + axis]! / type.corners
    }
    facePoints(nodes, connectivity, at[1]!, local, points)
    const count = local.length === 6 ? 3 : 4
    for (let axis = 0; axis < 3; axis++) {
      let mid = 0
      for (let k = 0; k < count; k++) mid += points[k * 3 + axis]! / count
      outward[axis] = mid - centroid[axis]!
    }
    const order = FACE_TRIANGLES[local.length]!
    for (let t = 0; t < order.length; t += 3) {
      const [p, q, r] = [order[t]! * 3, order[t + 1]! * 3, order[t + 2]! * 3]
      const u = [0, 1, 2].map((axis) => points[q + axis]! - points[p + axis]!)
      const v = [0, 1, 2].map((axis) => points[r + axis]! - points[p + axis]!)
      const n = [
        u[1]! * v[2]! - u[2]! * v[1]!,
        u[2]! * v[0]! - u[0]! * v[2]!,
        u[0]! * v[1]! - u[1]! * v[0]!,
      ]
      const flip = n[0]! * outward[0]! + n[1]! * outward[1]! + n[2]! * outward[2]! < 0
      const length = (flip ? -1 : 1) * (Math.hypot(...n) || 1)
      for (const corner of flip ? [p, r, q] : [p, q, r]) {
        for (let axis = 0; axis < 3; axis++) {
          positions[vertex * 3 + axis] = points[corner + axis]!
          normals[vertex * 3 + axis] = n[axis]! / length
        }
        triangleValues[vertex++] = values[element[f]!]!
      }
    }
    const pairs = FACE_EDGES[local.length]!
    for (const k of pairs) {
      for (let axis = 0; axis < 3; axis++) edges[edge * 3 + axis] = points[k * 3 + axis]!
      edge++
    }
  }
  return { positions, normals, values: triangleValues, edges }
}

/** The section of the element faces by the plane, 6 values per segment. A face that two elements share gives one segment. */
export function sectionOutline(
  nodes: ArrayLike<number>,
  mesh: ElementMesh,
  faces: ElementFaces,
  origin: ArrayLike<number>,
  normal: ArrayLike<number>,
): Float32Array {
  const { element, neighbor } = faces
  const segments: number[] = []
  const at = new Int32Array(3)
  const points = new Float64Array(27)
  const distances = new Float64Array(9)
  const cut: number[] = []
  for (let f = 0; f < element.length; f++) {
    if (neighbor[f]! >= 0 && neighbor[f]! < f) continue
    locate(mesh, element[f]!, at)
    const type = ELEMENT_TYPES[at[0]!]!
    const connectivity = mesh[type.key]
    const local = type.faces[f - at[2]!]!
    let below = false
    let above = false
    for (const k of local) {
      const distance = signedDistance(nodes, connectivity[at[1]! + k]! * 3, origin, normal)
      below ||= distance <= 0
      above ||= distance >= 0
    }
    if (!below || !above) continue
    facePoints(nodes, connectivity, at[1]!, local, points)
    const pointCount = local.length === 8 ? 9 : 6
    for (let k = 0; k < pointCount; k++)
      distances[k] = signedDistance(points, k * 3, origin, normal)
    const order = FACE_TRIANGLES[local.length]!
    for (let t = 0; t < order.length; t += 3) {
      cut.length = 0
      for (let k = 0; k < 3; k++) {
        const a = order[t + k]!
        const b = order[t + ((k + 1) % 3)]!
        const da = distances[a]!
        const db = distances[b]!
        if (da === 0) for (let axis = 0; axis < 3; axis++) cut.push(points[a * 3 + axis]!)
        else if (da * db < 0) {
          const s = da / (da - db)
          for (let axis = 0; axis < 3; axis++)
            cut.push(points[a * 3 + axis]! + s * (points[b * 3 + axis]! - points[a * 3 + axis]!))
        }
      }
      if (cut.length === 6) segments.push(...cut)
    }
  }
  return new Float32Array(segments)
}
