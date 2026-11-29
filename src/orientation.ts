export type Vector3 = [number, number, number]
export type Rotation = [number, number, number, number, number, number, number, number, number]

export const identityRotation = (): Rotation => [1, 0, 0, 0, 1, 0, 0, 0, 1]

export const clampDegrees = (value: number) =>
  Number.isFinite(value) ? Math.min(180, Math.max(-180, value)) : 90

export function multiply(a: Rotation, b: Rotation): Rotation {
  return a.map((_, index) => {
    const row = Math.floor(index / 3) * 3
    const column = index % 3
    return a[row]! * b[column]! + a[row + 1]! * b[column + 3]! + a[row + 2]! * b[column + 6]!
  }) as Rotation
}

export function axisRotation(axis: 0 | 1 | 2, degrees: number): Rotation {
  const c = Math.cos((degrees * Math.PI) / 180)
  const s = Math.sin((degrees * Math.PI) / 180)
  if (axis === 0) return [1, 0, 0, 0, c, -s, 0, s, c]
  if (axis === 1) return [c, 0, s, 0, 1, 0, -s, 0, c]
  return [c, -s, 0, s, c, 0, 0, 0, 1]
}

export function turnRotation(rotation: Rotation, axis: 0 | 1 | 2, degrees: number): Rotation {
  return multiply(axisRotation(axis, degrees), rotation)
}

export function rotationBetween(from: Vector3, to: Vector3): Rotation {
  const cross: Vector3 = [
    from[1] * to[2] - from[2] * to[1],
    from[2] * to[0] - from[0] * to[2],
    from[0] * to[1] - from[1] * to[0],
  ]
  const sine = Math.hypot(...cross)
  const cosine = from.reduce((sum, value, axis) => sum + value * to[axis]!, 0)
  if (sine < 1e-12) {
    if (cosine > 0) return identityRotation()
    const axis: Vector3 = Math.abs(from[0]) < 0.9 ? [0, -from[2], from[1]] : [from[2], 0, -from[0]]
    const length = Math.hypot(...axis)
    const [x, y, z] = axis.map((value) => value / length) as Vector3
    return [
      2 * x * x - 1,
      2 * x * y,
      2 * x * z,
      2 * x * y,
      2 * y * y - 1,
      2 * y * z,
      2 * x * z,
      2 * y * z,
      2 * z * z - 1,
    ]
  }
  const [x, y, z] = cross.map((value) => value / sine) as Vector3
  const remaining = 1 - cosine
  return [
    cosine + x * x * remaining,
    x * y * remaining - z * sine,
    x * z * remaining + y * sine,
    x * y * remaining + z * sine,
    cosine + y * y * remaining,
    y * z * remaining - x * sine,
    x * z * remaining - y * sine,
    y * z * remaining + x * sine,
    cosine + z * z * remaining,
  ]
}

type Quaternion = [number, number, number, number]

function toQuaternion(r: Rotation): Quaternion {
  const trace = r[0] + r[4] + r[8]
  if (trace > 0) {
    const s = Math.sqrt(trace + 1) * 2
    return [s / 4, (r[7] - r[5]) / s, (r[2] - r[6]) / s, (r[3] - r[1]) / s]
  }
  if (r[0] > r[4] && r[0] > r[8]) {
    const s = Math.sqrt(1 + r[0] - r[4] - r[8]) * 2
    return [(r[7] - r[5]) / s, s / 4, (r[1] + r[3]) / s, (r[2] + r[6]) / s]
  }
  if (r[4] > r[8]) {
    const s = Math.sqrt(1 + r[4] - r[0] - r[8]) * 2
    return [(r[2] - r[6]) / s, (r[1] + r[3]) / s, s / 4, (r[5] + r[7]) / s]
  }
  const s = Math.sqrt(1 + r[8] - r[0] - r[4]) * 2
  return [(r[3] - r[1]) / s, (r[2] + r[6]) / s, (r[5] + r[7]) / s, s / 4]
}

export function interpolateRotation(from: Rotation, to: Rotation, t: number): Rotation {
  if (t === 0) return [...from]
  if (t === 1) return [...to]
  const a = toQuaternion(from)
  let b = toQuaternion(to)
  let dot = a.reduce((sum, value, axis) => sum + value * b[axis]!, 0)
  if (dot < 0) {
    b = b.map((value) => -value) as Quaternion
    dot = -dot
  }
  dot = Math.min(1, Math.max(-1, dot))
  const angle = Math.acos(dot)
  const sine = Math.sin(angle)
  const aScale = sine < 1e-12 ? 1 - t : Math.sin((1 - t) * angle) / sine
  const bScale = sine < 1e-12 ? t : Math.sin(t * angle) / sine
  const q = a.map((value, axis) => value * aScale + b[axis]! * bScale) as Quaternion
  const length = Math.hypot(...q)
  const [w, x, y, z] = q.map((value) => value / length) as Quaternion
  return [
    1 - 2 * (y * y + z * z),
    2 * (x * y - z * w),
    2 * (x * z + y * w),
    2 * (x * y + z * w),
    1 - 2 * (x * x + z * z),
    2 * (y * z - x * w),
    2 * (x * z - y * w),
    2 * (y * z + x * w),
    1 - 2 * (x * x + y * y),
  ]
}

export function partToUsage(vector: Vector3, rotation: Rotation): Vector3 {
  return [0, 1, 2].map((row) =>
    vector.reduce((sum, value, column) => sum + rotation[row * 3 + column]! * value, 0),
  ) as Vector3
}

export function usageToPart(vector: Vector3, rotation: Rotation): Vector3 {
  return [0, 1, 2].map((column) =>
    vector.reduce((sum, value, row) => sum + rotation[row * 3 + column]! * value, 0),
  ) as Vector3
}

export function usageBounds(positions: ArrayLike<number>, rotation: Rotation): [Vector3, Vector3] {
  const lo: Vector3 = [Infinity, Infinity, Infinity]
  const hi: Vector3 = [-Infinity, -Infinity, -Infinity]
  for (let offset = 0; offset + 2 < positions.length; offset += 3) {
    for (let row = 0; row < 3; row++) {
      const value =
        rotation[row * 3]! * positions[offset]! +
        rotation[row * 3 + 1]! * positions[offset + 1]! +
        rotation[row * 3 + 2]! * positions[offset + 2]!
      lo[row] = Math.min(lo[row]!, value)
      hi[row] = Math.max(hi[row]!, value)
    }
  }
  return [lo, hi]
}
