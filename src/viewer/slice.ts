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
    const distances = corners.map((node) =>
      n.reduce(
        (sum, component, axis) => sum + component * (positions[node * 3 + axis]! - origin[axis]!),
        0,
      ),
    )
    const polygon: number[] = []
    const planePolygon: number[] = []
    const polygonValues: number[] = []
    for (let a = 0; a < 4; a++) {
      for (let b = a + 1; b < 4; b++) {
        const da = distances[a]!
        const db = distances[b]!
        if (da * db >= 0) continue
        const from = corners[a]!
        const to = corners[b]!
        const t = da / (da - db)
        for (let axis = 0; axis < 3; axis++) {
          const position =
            positions[from * 3 + axis]! +
            t * (positions[to * 3 + axis]! - positions[from * 3 + axis]!)
          const move =
            displacement[from * 3 + axis]! +
            t * (displacement[to * 3 + axis]! - displacement[from * 3 + axis]!)
          planePolygon.push(position)
          polygon.push(position + scale * move)
        }
        polygonValues.push(values[from]! + t * (values[to]! - values[from]!))
      }
    }
    const cuts = polygonValues.length
    if (cuts !== 3 && cuts !== 4) continue
    const order = cuts === 3 ? [0, 1, 2] : [0, 1, 3, 2]
    const ux = planePolygon[3]! - planePolygon[0]!
    const uy = planePolygon[4]! - planePolygon[1]!
    const uz = planePolygon[5]! - planePolygon[2]!
    const last = (order.length - 1) * 3
    const vx = planePolygon[last]! - planePolygon[0]!
    const vy = planePolygon[last + 1]! - planePolygon[1]!
    const vz = planePolygon[last + 2]! - planePolygon[2]!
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
