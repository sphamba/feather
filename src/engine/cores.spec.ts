import { expect, it } from 'vitest'
import { searchCores } from './cores'

function run(max: number, rate: (n: number) => number) {
  const counts: number[] = []
  const search = searchCores(max)
  let step = search.next()
  while (!step.done) {
    counts.push(step.value)
    step = search.next(rate(step.value))
  }
  return { counts, result: step.value }
}

it.each([
  [16, (n: number) => Math.min(n, 6), [1, 2, 4, 8, 16, 6, 5], 6],
  [16, (n: number) => Math.min(n, 3) - 0.01 * n, [1, 2, 4, 8, 3], 3],
  [16, (n: number) => n, [1, 2, 4, 8, 16, 12, 14, 15], 16],
  [6, (n: number) => Math.min(n, 5), [1, 2, 4, 6, 5], 5],
  [1, (n: number) => n, [1], 1],
  [16, () => 1, [1, 2], 1],
])('searches %i threads', (max, rate, counts, result) => {
  expect(run(max, rate)).toEqual({ counts, result })
})
