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
