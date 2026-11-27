import { bounds } from '@/mesh'

export type { Result, ResultFields } from '@/stores/project'
export type ResultField = 'stress' | 'bend'

const STOPS: Record<ResultField, [number, string][]> = {
  stress: [
    [0, '#1e9e6a'],
    [0.5, '#9cc43a'],
    [0.68, '#e3c21b'],
    [0.85, '#ee8a1f'],
    [1, '#d33a2c'],
  ],
  bend: [
    [0, '#eef2ff'],
    [0.5, '#7d93ec'],
    [1, '#1a33a6'],
  ],
}

export function resultColorMap(field: ResultField): Uint8Array {
  const stops: [number, number[]][] = STOPS[field].map(([offset, hex]) => [
    offset,
    [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16)),
  ])
  const data = new Uint8Array(256 * 3)
  for (let i = 0; i < 256; i++) {
    const t = i / 255
    const upper = stops.findIndex(([offset]) => offset! >= t)
    const a = stops[Math.max(0, upper - 1)]!
    const b = stops[Math.max(1, upper)]!
    const f = upper <= 0 ? 0 : (t - a[0]!) / (b[0]! - a[0]!)
    for (let channel = 0; channel < 3; channel++)
      data[i * 3 + channel] = Math.round(a[1]![channel]! * (1 - f) + b[1]![channel]! * f)
  }
  return data
}

export function deformationScale(
  positions: Float32Array,
  displacement: Float32Array,
  scale: number,
): number {
  const [lo, hi] = bounds(positions)
  const diagonal = Math.hypot(...hi.map((v, axis) => v - lo[axis]!))
  let maximum = 0
  for (let i = 0; i + 2 < displacement.length; i += 3)
    maximum = Math.max(
      maximum,
      Math.hypot(displacement[i]!, displacement[i + 1]!, displacement[i + 2]!),
    )
  return maximum > 0 ? (0.05 * diagonal * scale) / (5 * maximum) : 0
}
