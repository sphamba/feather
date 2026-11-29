export function sliceCap(
  positions: ArrayLike<number>,
  tets: ArrayLike<number>,
  values: ArrayLike<number>,
  displacement: ArrayLike<number>,
  origin: ArrayLike<number>,
  normal: ArrayLike<number>,
  scale: number,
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

  for (let tet = 0; tet + 9 < tets.length; tet += 10) {
    const corners = [0, 1, 2, 3].map((corner) => tets[tet + corner]!)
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
      polygonValues.push(values[corners[corner]!]!)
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
        polygonValues.push(values[corners[a]!]! + t * (values[corners[b]!]! - values[corners[a]!]!))
      }
    }
    const cuts = polygonValues.length
    if (cuts !== 3 && cuts !== 4) continue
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

  return {
    positions: new Float32Array(result.positions),
    values: new Float32Array(result.values),
  }
}

export function dragOffset(
  rayOrigin: ArrayLike<number>,
  rayDirection: ArrayLike<number>,
  lineOrigin: ArrayLike<number>,
  lineNormal: ArrayLike<number>,
  min: number,
  max: number,
): number {
  const normalLength = Math.hypot(lineNormal[0]!, lineNormal[1]!, lineNormal[2]!)
  const n = [0, 1, 2].map((axis) => lineNormal[axis]! / (normalLength || 1))
  const w = [0, 1, 2].map((axis) => lineOrigin[axis]! - rayOrigin[axis]!)
  const b = n.reduce((sum, component, axis) => sum + component * rayDirection[axis]!, 0)
  const c = [0, 1, 2].reduce((sum, axis) => sum + rayDirection[axis]! ** 2, 0)
  const d = n.reduce((sum, component, axis) => sum + component * w[axis]!, 0)
  const e = [0, 1, 2].reduce((sum, axis) => sum + rayDirection[axis]! * w[axis]!, 0)
  const denominator = c - b * b
  const current = n.reduce((sum, component, axis) => sum + component * lineOrigin[axis]!, 0)
  const offset = denominator > 1e-12 ? current + (b * e - c * d) / denominator : current
  return Math.min(max, Math.max(min, offset))
}
