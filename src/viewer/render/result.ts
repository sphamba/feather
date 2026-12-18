import { bounds } from '@/model/mesh'
import {
  fmt,
  type Result,
  type ResultFields as StoreResultFields,
  type WeakPoint,
} from '@/stores/project'

export type { Result } from '@/stores/project'
export interface ResultFields extends StoreResultFields {
  permanentDisplacement?: Float32Array
}
export type ResultField = 'stress' | 'deformation' | 'safetyFactor' | 'plasticStrain'

const vonMises = (c: ArrayLike<number>, k: number) =>
  Math.sqrt(
    0.5 * ((c[k]! - c[k + 1]!) ** 2 + (c[k + 1]! - c[k + 2]!) ** 2 + (c[k + 2]! - c[k]!) ** 2) +
      3 * (c[k + 3]! ** 2 + c[k + 4]! ** 2 + c[k + 5]! ** 2),
  )

export function stressValues(components: Float32Array): Float32Array {
  const values = new Float32Array(components.length / 6)
  for (let node = 0; node < values.length; node++) values[node] = vonMises(components, node * 6)
  return values
}

/**
 * The largest values over all the steps of a load history: the deformation, the von Mises stress
 * and the plastic strain, and at each node the von Mises stress of the walls and of the infill.
 */
export function historyMaxima(history: NonNullable<Result['history']>) {
  const { scalars, stress, coreStressComponents: core } = history
  const largest = (index: number) => {
    let value = 0
    for (let k = index; k < scalars.length; k += 4) value = Math.max(value, scalars[k]!)
    return value
  }
  const count = stress.length / (scalars.length / 4)
  const wall = new Float32Array(count)
  const infill = core ? new Float32Array(count) : wall
  for (let k = 0; k < stress.length; k++) {
    const node = k % count
    wall[node] = Math.max(wall[node]!, stress[k]!)
    if (core) infill[node] = Math.max(infill[node]!, vonMises(core, k * 6))
  }
  return {
    deformation: largest(1),
    vonMises: largest(2),
    plasticStrain: largest(3),
    wall,
    infill,
  }
}

export function stressScaleTops(
  wallUsage: number,
  infillUsage: number,
  wallStrength: number,
  infillStrength: number,
) {
  const k = Math.min(1, Math.max(wallUsage, infillUsage))
  return { k, wall: k * wallStrength, infill: k * infillStrength }
}

export const safetyMarkerLabel = (point: Pick<WeakPoint, 'safetyFactor' | 'text'>) =>
  `SF ${fmt(point.safetyFactor)}, ${point.text}`

const PLASMA = [
  [0.050383, 0.029803, 0.527975],
  [0.132381, 0.022258, 0.56325],
  [0.193374, 0.018354, 0.59033],
  [0.248032, 0.014439, 0.612868],
  [0.299855, 0.009561, 0.631624],
  [0.35015, 0.004382, 0.646298],
  [0.399411, 0.000859, 0.656133],
  [0.447714, 0.00208, 0.66024],
  [0.494877, 0.01199, 0.657865],
  [0.54057, 0.03495, 0.64864],
  [0.584391, 0.068579, 0.632812],
  [0.625987, 0.103312, 0.611305],
  [0.665129, 0.138566, 0.585582],
  [0.701769, 0.174005, 0.557296],
  [0.736019, 0.209439, 0.527908],
  [0.76809, 0.244817, 0.498465],
  [0.798216, 0.280197, 0.469538],
  [0.826588, 0.315714, 0.441316],
  [0.853319, 0.351553, 0.413734],
  [0.878423, 0.387932, 0.3866],
  [0.901807, 0.425087, 0.359688],
  [0.923287, 0.463251, 0.332801],
  [0.942598, 0.502639, 0.305816],
  [0.959424, 0.543431, 0.278701],
  [0.973416, 0.585761, 0.25154],
  [0.984199, 0.629718, 0.224595],
  [0.991365, 0.675355, 0.198453],
  [0.994474, 0.722691, 0.174381],
  [0.993033, 0.77172, 0.154808],
  [0.986509, 0.822401, 0.143557],
  [0.974443, 0.874622, 0.144061],
  [0.956808, 0.928152, 0.152409],
  [0.940015, 0.975158, 0.131326],
] as const

const SAFETY_COLORS = [
  '#006837',
  '#1a9850',
  '#66bd63',
  '#a6d96a',
  '#d9ef8b',
  '#ffffbf',
  '#fee08b',
  '#fdae61',
  '#f46d43',
  '#d73027',
  '#a50026',
].map((color) => [1, 3, 5].map((offset) => parseInt(color.slice(offset, offset + 2), 16) / 255))

const STOPS = {
  stress: PLASMA,
  deformation: PLASMA,
  safetyFactor: SAFETY_COLORS,
  plasticStrain: PLASMA,
}

export function resultColorMap(field: ResultField): Uint8Array {
  const stops = STOPS[field]
  const data = new Uint8Array(256 * 3)
  for (let i = 0; i < 256; i++) {
    const position =
      field === 'safetyFactor'
        ? ((i === 255 ? 256 : i) / 256) * (stops.length - 1)
        : (i / 255) * (stops.length - 1)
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

export function warpDisplacement(
  fields: Pick<ResultFields, 'displacement' | 'permanentDisplacement'>,
  field: ResultField,
): Float32Array {
  return field === 'plasticStrain'
    ? (fields.permanentDisplacement ?? new Float32Array(fields.displacement.length))
    : fields.displacement
}

/** `position` moved with node `node` of the volume displacement that `field` draws, at `scale`. */
export function deformedResultPoint(
  result: Pick<Result, 'volumeDisplacement' | 'volumePermanentDisplacement'>,
  position: [number, number, number],
  node: number,
  scale: number,
  field: ResultField = 'stress',
): [number, number, number] {
  const displacement = warpDisplacement(
    {
      displacement: result.volumeDisplacement,
      permanentDisplacement: result.volumePermanentDisplacement,
    },
    field,
  )
  return position.map((value, axis) => value + scale * displacement[node * 3 + axis]!) as [
    number,
    number,
    number,
  ]
}

/** The slider scale in [1, 20] that draws the maximum displacement nearest to 5 % of the diagonal. */
export function autoDeformationScale(positions: Float32Array, displacement: Float32Array): number {
  const [lo, hi] = bounds(positions)
  const diagonal = Math.hypot(...hi.map((v, axis) => v - lo[axis]!))
  let maximum = 0
  for (let i = 0; i + 2 < displacement.length; i += 3)
    maximum = Math.max(
      maximum,
      Math.hypot(displacement[i]!, displacement[i + 1]!, displacement[i + 2]!),
    )
  return maximum > 0 ? Math.min(20, Math.max(1, Math.round((0.05 * diagonal) / maximum))) : 1
}
