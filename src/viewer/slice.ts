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
  rawTets: ArrayLike<number> = [],
  coreValues: ArrayLike<number> = values,
  pyramids: ArrayLike<number> = [],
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
      (uy * vz - uz * vy) * n[0]! + (uz * vx - ux * vz) * n[1]! + (ux * vy - uy * vx) * n[2]!
    if (facing < 0) order.reverse()
    for (let i = 1; i + 1 < order.length; i++) {
      for (const vertex of [order[0]!, order[i]!, order[i + 1]!]) {
        for (let axis = 0; axis < 3; axis++) result.positions.push(polygon[vertex * 3 + axis]!)
        result.values.push(polygonValues[vertex]!)
      }
    }
  }

  for (let tet = 0; tet + 9 < tets.length; tet += 10) {
    const sourceValues = rawTets[tet / 10] === 0 ? coreValues : values
    for (let local = 0; local < 10; local++) {
      const node = tets[tet + local]!
      for (let axis = 0; axis < 3; axis++)
        points[local]![axis] = positions[node * 3 + axis]! + scale * displacement[node * 3 + axis]!
      cellValues[local] = sourceValues[node]!
    }
    for (let subTet = 0; subTet < TET10_TETS.length; subTet += 4) {
      for (let corner = 0; corner < 4; corner++) corners[corner] = TET10_TETS[subTet + corner]!
      cutTet()
    }
  }

  for (let prism = 0; prism + 14 < prisms.length; prism += 15) {
    for (let local = 0; local < 15; local++) {
      const node = prisms[prism + local]!
      for (let axis = 0; axis < 3; axis++)
        points[local]![axis] = positions[node * 3 + axis]! + scale * displacement[node * 3 + axis]!
      cellValues[local] = values[node]!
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
    for (let local = 0; local < 13; local++) {
      const node = pyramids[pyramid + local]!
      for (let axis = 0; axis < 3; axis++)
        points[local]![axis] = positions[node * 3 + axis]! + scale * displacement[node * 3 + axis]!
      cellValues[local] = values[node]!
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
