import { expect, it } from 'vitest'
import {
  errorText,
  hashTab,
  overviewRows,
  rateText,
  slopeTriangle,
  valueText,
  type CaseResult,
} from './data'

const level = (h: number, error: number) => ({
  n: 1,
  h,
  dofs: 1,
  cells: 1,
  solve_time: 0,
  pcg_iterations: 0,
  newton_iterations: 0,
  load_steps: 0,
  values: { u: 1 },
  errors: { u: error },
  curve: [],
})
const note = 'The finest level is not run. It is out of the time budget.'
const item: CaseResult = {
  id: 'X-1',
  physics: 'large_rotation',
  title: 'Test',
  parameters: {},
  quantities: [{ name: 'u', reference: 1, expected_rate: 2, limit: 1 }],
  curve: { columns: [], reference: [] },
  families: [
    { family: 'tet10', note: '', levels: [level(2, 4e-2), level(1, 1e-2)], rates: { u: [2] } },
    { family: 'penta15', note, levels: [level(2, 1e-12)], rates: { u: [] } },
    { family: 'pyra13', note: 'No TRI6 faces.', levels: [], rates: { u: [] } },
    { family: 'mix', note, levels: [level(2, 1e-3), level(1, 1e-12)], rates: { u: [null] } },
  ],
}

it('gives the finest error, the last rate and the note of each family', () => {
  const { rows, notes } = overviewRows([item])
  expect(notes).toEqual([note, 'No TRI6 faces.'])
  expect(rows).toEqual([
    {
      id: 'X-1',
      physics: 'large_rotation',
      quantity: 'u',
      cells: [
        { error: 1e-2, rate: 2, note: 0 },
        { error: 1e-12, rate: null, note: 1 },
        { error: null, rate: null, note: 2 },
        { error: 1e-12, rate: null, note: 1 },
        { error: null, rate: null, note: 0 },
      ],
    },
  ])
  const texts = rows[0]!.cells.map((cell) => [errorText(cell.error, 1e-8), rateText(cell.rate)])
  expect(texts).toEqual([
    ['$1.0 \\times 10^{-2}$', '$2.00$'],
    ['Exact', ''],
    ['Not run', ''],
    ['Exact', ''],
    ['Not run', ''],
  ])
})

it('draws a slope triangle with the expected rate', () => {
  const [a, , c] = slopeTriangle(0.5, 1e-4, 2)
  expect(Math.log(c!.y / a!.y) / Math.log(c!.x / a!.x)).toBeCloseTo(2)
})

it('groups the digits of a report value in threes', () => {
  expect([210000, 0.000123456, 1234.56789, 12].map(valueText)).toEqual([
    '$210\\,000$',
    '$0.000\\,123\\,456$',
    '$1\\,234.57$',
    '$12$',
  ])
})

it('maps a case id hash to the tab of its physics', () => {
  const cases = [{ id: 'AL-1', physics: 'arc_length' }]
  expect(hashTab('AL-1', cases)).toBe('arc-length')
  expect(hashTab('plasticity', cases)).toBe('plasticity')
})
