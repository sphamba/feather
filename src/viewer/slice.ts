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

  function cutTet(corners: number[], cellValues: ArrayLike<number>) {
    const points = corners.map((node) =>
      [0, 1, 2].map((axis) => positions[node * 3 + axis]! + scale * displacement[node * 3 + axis]!),
    )
    const distances = points.map((point) =>
      n.reduce((sum, component, axis) => sum + component * (point[axis]! - origin[axis]!), 0),
    )
    const polygon: number[] = []
    const polygonValues: number[] = []
    for (let corner = 0; corner < 4; corner++) {
      if (distances[corner] !== 0) continue
      polygon.push(...points[corner]!)
      polygonValues.push(cellValues[corners[corner]!]!)
    }
    for (let a = 0; a < 4; a++) {
      for (let b = a + 1; b < 4; b++) {
        const da = distances[a]!
        const db = distances[b]!
        if (da * db >= 0) continue
        const from = points[a]!
        const to = points[b]!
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
    const corners = [0, 1, 2, 3].map((corner) => tets[tet + corner]!)
    cutTet(corners, rawTets[tet / 10] === 0 ? coreValues : values)
  }

  const prismTets = [0, 1, 2, 5, 0, 1, 5, 4, 0, 4, 5, 3]
  for (let prism = 0; prism + 14 < prisms.length; prism += 15) {
    for (let tet = 0; tet < prismTets.length; tet += 4)
      cutTet(
        [0, 1, 2, 3].map((corner) => prisms[prism + prismTets[tet + corner]!]!),
        values,
      )
  }

  return {
    positions: new Float32Array(result.positions),
    values: new Float32Array(result.values),
  }
}
