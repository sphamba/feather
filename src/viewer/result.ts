import { bounds } from '@/mesh'

export type { Result, ResultFields } from '@/stores/project'
export type ResultField = 'stress' | 'bend'

const INFERNO = [
  [0.001462, 0.000466, 0.013866],
  [0.013995, 0.011225, 0.071862],
  [0.042253, 0.028139, 0.141141],
  [0.081962, 0.043328, 0.215289],
  [0.129285, 0.047293, 0.290788],
  [0.183429, 0.040329, 0.354971],
  [0.238273, 0.036621, 0.396353],
  [0.290763, 0.045644, 0.418637],
  [0.3415, 0.062325, 0.429425],
  [0.391453, 0.080927, 0.433109],
  [0.441207, 0.099338, 0.431594],
  [0.491022, 0.117179, 0.425552],
  [0.54092, 0.134729, 0.415123],
  [0.590734, 0.152563, 0.40029],
  [0.640135, 0.171438, 0.381065],
  [0.688653, 0.192239, 0.357603],
  [0.735683, 0.215906, 0.330245],
  [0.775059, 0.239667, 0.303526],
  [0.817341, 0.270954, 0.27039],
  [0.855992, 0.307038, 0.235133],
  [0.890341, 0.347957, 0.198286],
  [0.919879, 0.393389, 0.16007],
  [0.944285, 0.442772, 0.120354],
  [0.963387, 0.495462, 0.079073],
  [0.977092, 0.55085, 0.03905],
  [0.985315, 0.608422, 0.024202],
  [0.987945, 0.667748, 0.058329],
  [0.984865, 0.728427, 0.120785],
  [0.976108, 0.789974, 0.196018],
  [0.962517, 0.851476, 0.285546],
  [0.948683, 0.910473, 0.395289],
  [0.95174, 0.960587, 0.524203],
  [0.988362, 0.998364, 0.644924],
] as const

const STOPS = { stress: INFERNO, bend: INFERNO }

export function resultColorMap(field: ResultField): Uint8Array {
  const stops = STOPS[field]
  const data = new Uint8Array(256 * 3)
  for (let i = 0; i < 256; i++) {
    const position = (i / 255) * (stops.length - 1)
    const a = stops[Math.floor(position)]!
    const b = stops[Math.ceil(position)]!
    const f = position % 1
    for (let channel = 0; channel < 3; channel++)
      data[i * 3 + channel] = Math.round((a[channel]! * (1 - f) + b[channel]! * f) * 255)
  }
  return data
}

export function resultGradient(field: ResultField, bands: number): string {
  const map = resultColorMap(field)
  const count = bands || 256
  const stops: string[] = []
  for (let i = 0; i < count; i++) {
    const index = bands ? Math.round(((i + 0.5) / bands) * 255) : i
    const color = `rgb(${map[index * 3]}, ${map[index * 3 + 1]}, ${map[index * 3 + 2]})`
    const start = (i * 100) / count
    stops.push(`${color} ${start}%`)
    if (bands) stops.push(`${color} ${((i + 1) * 100) / count}%`)
  }
  return `linear-gradient(90deg, ${stops.join(', ')})`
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
