import { group } from '@/stores/project'

export interface Level {
  n: number
  h: number
  dofs: number
  cells: number
  solve_time: number
  pcg_iterations: number
  newton_iterations: number
  load_steps: number
  values: Record<string, number>
  errors: Record<string, number>
  curve: number[][]
}
export interface FamilyResult {
  family: string
  note: string
  levels: Level[]
  rates: Record<string, (number | null)[]>
}
export interface Quantity {
  name: string
  reference: number
  expected_rate: number | null
  limit: number
}
export interface CaseResult {
  id: string
  physics: string
  title: string
  parameters: Record<string, number>
  quantities: Quantity[]
  curve: { columns: string[]; reference: number[][] }
  families: FamilyResult[]
}
export interface Results {
  solver: { tolerance: number; exact_error: number; threads: number }
  cases: CaseResult[]
}

export const FAMILIES = [
  ['tet10', 'TET10', 'var(--filament)', ''],
  ['penta15', 'PENTA15', 'var(--safe)', '6 3'],
  ['pyra13', 'PYRA13', 'var(--warn)', '2 3'],
  ['mix', 'Mix', 'var(--fail)', '8 3 2 3'],
  ['production', 'Production', 'var(--ink)', '1 2'],
] as const

export const PHYSICS = [
  ['linear', 'Linear elasticity'],
  ['plasticity', 'Plasticity'],
  ['large_rotation', 'Large rotation'],
  ['large_strain', 'Large strain'],
  ['buckling', 'Buckling'],
  ['modal', 'Modal analysis'],
  ['arc_length', 'Arc-length'],
  ['contact', 'Contact'],
] as const

export const physicsName = (physics: string) =>
  PHYSICS.find(([id]) => id === physics)?.[1] ?? physics
export const tabOf = (physics: string) => physics.replace('_', '-')
/** Tab id of a location hash: a tab id, or the tab of the case with this id. */
export const hashTab = (hash: string, cases: readonly { id: string; physics: string }[]) => {
  const item = cases.find(({ id }) => id === hash)
  return item ? tabOf(item.physics) : hash
}

/** Inline TeX of a number text from `group` or `fmt`. */
export const math = (text: string) => `$${text.replace(/\u202f/g, '\\,')}$`
/** Inline TeX of `x` in scientific notation, for example `$1.2 \times 10^{-3}$`. */
export const power = (x: number, digits: number) => {
  const [mantissa, exponent] = x.toExponential(digits).split('e')
  return `$${mantissa} \\times 10^{${Number(exponent)}}$`
}
export const valueText = (value: number) => math(group(String(Number(value.toPrecision(6)))))
export const errorText = (error: number | null, exact: number) =>
  error === null ? 'Not run' : error < exact ? 'Exact' : power(error, 1)
export const rateText = (rate: number | null | undefined, prefix = '') =>
  rate === null || rate === undefined ? '' : `$${prefix}${rate.toFixed(2)}$`

export interface OverviewCell {
  error: number | null
  rate: number | null
  note: number
}

/** The error of the finest level and the last observed rate for each family. `note` is the 1-based index in `notes`, or 0. */
export function overviewRows(cases: CaseResult[]) {
  const notes: string[] = []
  const rows = cases.flatMap((item) =>
    item.quantities.map((quantity) => ({
      id: item.id,
      physics: item.physics,
      quantity: quantity.name,
      cells: FAMILIES.map(([family]): OverviewCell => {
        const result = item.families.find((entry) => entry.family === family)
        if (result?.note && !notes.includes(result.note)) notes.push(result.note)
        return {
          error: result?.levels[result.levels.length - 1]?.errors[quantity.name] ?? null,
          rate: result?.rates[quantity.name]?.slice(-1)[0] ?? null,
          note: result?.note ? notes.indexOf(result.note) + 1 : 0,
        }
      }),
    })),
  )
  return { rows, notes }
}

/** A triangle with the hypotenuse slope `rate` in log-log axes, from `h` to `2h`. */
export const slopeTriangle = (h: number, error: number, rate: number) => [
  { x: h, y: error },
  { x: 2 * h, y: error },
  { x: 2 * h, y: error * 2 ** rate },
  { x: h, y: error },
]
