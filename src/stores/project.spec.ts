import { readFileSync } from 'node:fs'
import { initSync } from '@wasm'
import { createPinia, setActivePinia } from 'pinia'
import { beforeAll, beforeEach, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { useProjectStore } from './project'

vi.mock('@/core', async () => {
  const { load_stl } = await import('@wasm')
  const { toMesh } = await import('@/mesh')
  return { loadStl: async (bytes: Uint8Array) => toMesh(load_stl(bytes)) }
})

beforeAll(() => initSync({ module: readFileSync('crates/core/pkg/feather_core_bg.wasm') }))
beforeEach(() => setActivePinia(createPinia()))

const cube = () => new Uint8Array(readFileSync('assets/cube_ascii.stl'))

it('imports an STL file and converts the size to mm', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  expect(p.part).toMatchObject({ name: 'cube.stl', triangles: 12 })
  p.unit = 'cm'
  expect(p.sizeMm).toEqual([20, 20, 20])
  expect(p.summaries[0]).toBe('cube.stl, 20 × 20 × 20 mm')
})

it('shows an error for an invalid file', async () => {
  const p = useProjectStore()
  await p.importBytes('bad.stl', new Uint8Array([1, 2, 3]))
  expect(p.part).toBeNull()
  expect(p.error).not.toBe('')
})

it('swaps the other two axes when the part turns', () => {
  const p = useProjectStore()
  p.turn(0)
  expect(p.axes).toEqual([0, 2, 1])
})

it('solves only when the setup is complete, and clears the result on change', async () => {
  vi.useFakeTimers()
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  expect(p.canSolve).toBe(false)
  p.addSupport('fixed')
  p.addLoad('weight')
  expect(p.canSolve).toBe(true)
  p.runSolve()
  vi.runAllTimers()
  expect(p.step).toBe(4)
  expect(p.verdict).toBe('Near the limit')
  p.loads[0]!.value = 2
  await nextTick()
  expect(p.result).toBeNull()
  vi.useRealTimers()
})
