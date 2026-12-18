import { expect, it } from 'vitest'
import { DEFAULT_GPU, GPU_MIN_DOFS, gpuPlan, gpuRule, gpuText, type GpuCase } from './gpu'

const linear: GpuCase = {
  dofs: GPU_MIN_DOFS.mixed.many,
  largeDeformation: false,
  plasticity: false,
  couplings: false,
  pressure: false,
  threads: 8,
}
const large = { ...linear, dofs: GPU_MIN_DOFS.f32.many, largeDeformation: true }
const plastic = { ...linear, plasticity: true }
const on = { ...DEFAULT_GPU, enabled: true }

it.each([
  ['a small linear case', { ...linear, dofs: GPU_MIN_DOFS.mixed.many - 1 }, 'cpu', 'cpu'],
  ['a linear case', linear, 'cpu', 'mixed'],
  ['a linear case on 1 thread', { ...linear, dofs: 10_000, threads: 1 }, 'cpu', 'mixed'],
  ['a linear contact case', { ...linear, couplings: true }, 'cpu', 'mixed'],
  ['a small large deformation case', { ...large, dofs: 4_999 }, 'cpu', 'cpu'],
  ['a large deformation case', large, 'f32', 'f32'],
  ['a large deformation case on 1 thread', { ...large, dofs: 3_500, threads: 1 }, 'f32', 'f32'],
  ['a small plastic case', { ...plastic, dofs: 19_999 }, 'cpu', 'cpu'],
  ['a plastic case', plastic, 'f32', 'mixed'],
  ['a small case with contact pairs', { ...large, couplings: true }, 'cpu', 'cpu'],
  ['a case with contact pairs', { ...large, couplings: true, dofs: 20_000 }, 'f32', 'mixed'],
  ['a pressure at large deformation', { ...large, pressure: true, dofs: 20_000 }, 'f32', 'mixed'],
] as const)('maps %s to the tangent %s and the solver %s', (_, c, tangent, solver) => {
  expect(gpuRule(c)).toEqual({ tangent, solver })
})

it('keeps all parts on the CPU when the GPU is off', () => {
  expect(gpuPlan(DEFAULT_GPU, large)).toEqual({ tangent: 'cpu', solver: 'cpu' })
})

it('applies the overrides and keeps the linear tangent on the CPU', () => {
  const settings = { enabled: true, tangent: 'mixed', solver: 'cpu' } as const
  expect(gpuPlan(settings, large)).toEqual({ tangent: 'mixed', solver: 'cpu' })
  expect(gpuPlan(settings, linear)).toEqual({ tangent: 'cpu', solver: 'cpu' })
  expect(gpuPlan({ ...settings, solver: 'auto' }, linear)).toEqual({
    tangent: 'cpu',
    solver: 'mixed',
  })
  expect(gpuPlan({ ...settings, solver: 'f32' }, { ...large, pressure: true }).solver).toBe('mixed')
})

it('tells what runs on the GPU', () => {
  expect(gpuText(on, large)).toBe(
    'The element tangents and the linear solve run on the GPU in single precision. The residual stays on the CPU in double precision.',
  )
  expect(gpuText(on, { ...large, pressure: true, dofs: 20_000 })).toBe(
    'The element tangents and the multigrid preconditioner run on the GPU in single precision. The residual and the outer iterations of the linear solve stay on the CPU in double precision.',
  )
  expect(gpuText({ ...on, tangent: 'mixed' }, { ...large, pressure: true, dofs: 20_000 })).toBe(
    'The element matrices and the multigrid preconditioner run on the GPU in single precision. The residual, the material tangent and the outer iterations of the linear solve stay on the CPU in double precision.',
  )
  expect(gpuText(on, linear)).toBe(
    'The multigrid preconditioner runs on the GPU in single precision. The stiffness matrix and the outer iterations of the linear solve stay on the CPU in double precision.',
  )
  expect(gpuText({ ...on, solver: 'cpu' }, large)).toBe(
    'The element tangents run on the GPU in single precision. The residual and the linear solve stay on the CPU in double precision.',
  )
})

it('tells why nothing runs on the GPU', () => {
  expect(gpuText(on, { ...large, dofs: 4500 })).toBe(
    'This case is too small for the GPU (4 500 of 5 000 degrees of freedom). All parts run on the CPU.',
  )
  expect(gpuText({ ...on, tangent: 'cpu', solver: 'cpu' }, large)).toBe(
    'The overrides keep all parts on the CPU.',
  )
  expect(gpuText({ ...on, tangent: 'f32', solver: 'cpu' }, linear)).toBe(
    'The overrides keep all parts on the CPU.',
  )
})
