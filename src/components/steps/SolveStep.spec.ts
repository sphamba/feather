import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import type { GeneratedMesh } from '@/model/mesh'
import { useProjectStore } from '@/stores/project'
import SolveStep from './SolveStep.vue'

const askConfirm = vi.hoisted(() => vi.fn<(options: unknown) => Promise<boolean>>())
vi.mock('@/ui/dialog', () => ({ askConfirm }))
const initGpu = vi.hoisted(() => vi.fn<() => Promise<string>>())
vi.mock('@/engine/core', async (original) => {
  const core = await original<typeof import('@/engine/core')>()
  return { ...core, createCore: () => ({ ...core.createCore(), initGpu }) }
})

const mounted: { app: App; host: HTMLElement }[] = []

afterEach(() => {
  for (const { app, host } of mounted) {
    app.unmount()
    host.remove()
  }
  mounted.length = 0
  askConfirm.mockReset()
  initGpu.mockReset()
  localStorage.clear()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function mountSolveStep() {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp(SolveStep)
  mounted.push({ app, host })
  app.use(pinia)
  app.mount(host)
  return { p, host }
}

function solveSwitch(host: HTMLElement, label: string) {
  return Array.from(host.querySelectorAll<HTMLInputElement>('input[role="switch"]')).find(
    (input) => input.parentElement!.textContent!.trim() === label,
  )!
}

const switches = [
  { label: 'Large rotations', mode: 'largeRotation', state: 'largeRotation' },
  { label: 'Large strain', mode: 'largeStrain', state: 'largeStrain' },
  { label: 'Follow snap-through (arc-length)', mode: 'arcLength', state: 'arcLength' },
  { label: 'Plasticity', mode: 'plasticity', state: 'plasticity' },
  { label: 'Buckling', mode: 'buckling', state: 'bucklingEnabled' },
  { label: 'Modal', mode: 'modal', state: 'modalEnabled' },
] as const

it.each([
  ['Buckling', 'bucklingModes'],
  ['Modal', 'modalModes'],
] as const)(
  'shows the %s mode count under the option and keeps it from 1 to 10',
  async (label, key) => {
    const { p, host } = mountSolveStep()
    expect(host.querySelector(`#${key}`)).toBeNull()
    solveSwitch(host, label).click()
    await nextTick()
    const input = host.querySelector<HTMLInputElement>(`#${key}`)!
    expect(input.value).toBe('3')
    expect([input.min, input.max]).toEqual(['1', '10'])
    for (const [typed, expected] of [
      ['12', 10],
      ['0', 1],
      ['4.6', 5],
      ['', 1],
    ] as const) {
      input.value = typed
      input.dispatchEvent(new Event('change'))
      expect(p[key]).toBe(expected)
      expect(input.value).toBe(String(expected))
    }
  },
)

it('shows Permanent deformation under Plasticity only, on by default', async () => {
  const { p, host } = mountSolveStep()
  expect(solveSwitch(host, 'Permanent deformation')).toBeUndefined()
  solveSwitch(host, 'Plasticity').click()
  await nextTick()
  const input = solveSwitch(host, 'Permanent deformation')
  expect(input.checked).toBe(true)
  input.click()
  expect(p.plasticUnload).toBe(false)
})

it.each(switches)(
  'turns $label on and off with real input clicks',
  async ({ label, mode, state }) => {
    const { p, host } = mountSolveStep()
    const input = solveSwitch(host, label)
    const setSolveMode = vi.spyOn(p, 'setSolveMode')

    expect(input.checked).toBe(false)
    input.click()
    expect(input.checked).toBe(true)
    expect(setSolveMode).toHaveBeenLastCalledWith(mode, true)
    await nextTick()
    expect(p[state]).toBe(true)

    input.click()
    expect(input.checked).toBe(false)
    expect(setSolveMode).toHaveBeenLastCalledWith(mode, false)
    await nextTick()
    expect(p[state]).toBe(false)
  },
)

it.each(switches)('applies $label without asking when a study exists', async ({ label, state }) => {
  const { p, host } = mountSolveStep()
  const entry = {
    elements: 1,
    nodes: 10,
    stress: 1,
    safetyFactor: 2,
    at: [0, 0, 0] as [number, number, number],
  }
  p.study = [entry, { ...entry, elements: 2 }]
  p.buckling = { factors: new Float64Array([2]), modes: new Float32Array(9) }
  const study = p.study
  const buckling = p.buckling
  const input = solveSwitch(host, label)

  input.click()
  expect(input.checked).toBe(true)
  await nextTick()

  expect(askConfirm).not.toHaveBeenCalled()
  expect(input.checked).toBe(true)
  expect(p[state]).toBe(true)
  expect(p.study).toBe(study)
  expect(p.buckling).toBe(buckling)
})

it('includes large rotations in large strain and disables the rotation switch', async () => {
  const { p, host } = mountSolveStep()
  const rotations = solveSwitch(host, 'Large rotations')

  p.largeStrain = true
  await nextTick()

  expect(rotations.checked).toBe(true)
  expect(rotations.disabled).toBe(true)
  expect(rotations.parentElement!.nextElementSibling!.textContent).toBe(
    'Large strain includes large rotations.',
  )
})

it('includes large rotations in the snap-through path and disables the rotation switch', async () => {
  const { p, host } = mountSolveStep()
  const rotations = solveSwitch(host, 'Large rotations')

  solveSwitch(host, 'Follow snap-through (arc-length)').click()
  await nextTick()

  expect(p.largeRotation).toBe(false)
  expect(rotations.checked).toBe(true)
  expect(rotations.disabled).toBe(true)
  expect(rotations.parentElement!.nextElementSibling!.textContent).toBe(
    'The snap-through path includes large rotations.',
  )
})

const sections = (host: HTMLElement) =>
  [...host.querySelectorAll<HTMLDetailsElement>('details.substep')].slice(1).map((details) => ({
    open: details.open,
    title: details.querySelector('summary b')!.textContent,
    summary: details.querySelector('summary .sum')!.textContent,
    warn: details.querySelector('summary .warn') !== null,
  }))

it('puts the options in closed sections with a one-line summary', async () => {
  const { p, host } = mountSolveStep()
  expect(sections(host)).toEqual([
    { open: false, title: 'Physics', summary: 'Linear', warn: false },
    { open: false, title: 'Extra checks', summary: 'None', warn: false },
    { open: false, title: 'Compute', summary: 'GPU not available', warn: false },
  ])

  p.arcLength = true
  p.plasticity = true
  p.bucklingEnabled = true
  p.modalEnabled = true
  p.modalModes = 1
  await nextTick()
  expect(sections(host).map(({ summary }) => summary)).toEqual([
    'Snap-through, Plasticity with permanent deformation',
    'Buckling (3 modes), Modal (1 mode)',
    'GPU not available',
  ])

  p.arcLength = false
  p.largeRotation = true
  p.plasticUnload = false
  await nextTick()
  expect(sections(host)[0]!.summary).toBe('Large rotations, Plasticity')
})

it('flags a GPU fallback in the Compute summary', async () => {
  vi.stubGlobal('navigator', { ...navigator, gpu: {} })
  const { p, host } = mountSolveStep()
  expect(sections(host)[2]).toMatchObject({ summary: 'GPU off', warn: false })

  p.solve.gpu = { tangent: 'cpu', solver: 'cpu', fallback: 'The GPU failed.' }
  await nextTick()
  expect(sections(host)[2]).toMatchObject({ summary: 'GPU off, GPU warning', warn: true })
})

it('leaves the fine mesh on curved surfaces off by default', async () => {
  const { p, host } = mountSolveStep()
  const box = [...host.querySelectorAll('label')]
    .find((label) => label.textContent?.includes('Fine mesh on curved surfaces'))!
    .querySelector('input')!

  expect(box.checked).toBe(false)
  box.click()
  await nextTick()
  expect(p.followCurvature).toBe(true)
})

it('sets the solve tolerances and rejects values out of range', async () => {
  const { p, host } = mountSolveStep()
  const input = host.querySelector<HTMLInputElement>('#newtonTolerance')!
  const box = input.parentElement!.querySelector<HTMLInputElement>('input[type="checkbox"]')!
  expect([input.disabled, box.checked, input.value]).toEqual([true, true, '1e-6'])
  p.plasticity = true
  await nextTick()
  expect(input.value).toBe('1e-5')

  box.click()
  await nextTick()
  expect([p.newtonTolerance, input.disabled]).toEqual([1e-5, false])
  for (const [value, stored] of [
    ['1e-9', 1e-9],
    ['1', 1e-9],
    ['1e-13', 1e-9],
  ] as const) {
    input.value = value
    input.dispatchEvent(new Event('change'))
    expect(p.newtonTolerance).toBe(stored)
  }
  expect(input.value).toBe('1e-9')
  box.click()
  expect(p.newtonTolerance).toBeNull()
})

it('clears the volume mesh when the mesh size changes', async () => {
  const { p } = mountSolveStep()
  p.volumeMesh = { nodeCount: 1 } as GeneratedMesh
  p.meshSize = 2
  expect(p.volumeMesh).toBeNull()
  p.volumeMesh = { nodeCount: 1 } as GeneratedMesh
  p.meshSize = null
  expect(p.volumeMesh).toBeNull()
})

it('labels tetrahedra, prisms and pyramids in the volume mesh', async () => {
  const { p, host } = mountSolveStep()
  p.volumeMesh = {
    nodeCount: 12345,
    tetCount: 2,
    prismCount: 3,
    pyramidCount: 2,
    passes: 1,
  } as GeneratedMesh
  await nextTick()

  expect(host.textContent).toContain(
    '12\u202f345 nodes, 2 tetrahedra, 3 prisms, 2 pyramids, 1 pass.',
  )
})

it('leaves run controls and active progress to StepActions but keeps error alerts', async () => {
  const { p, host } = mountSolveStep()
  p.solve.running = true
  p.solve.progress = 0.2
  p.solve.stage = 'Solving'
  p.solve.error = 'Solve failed.'
  p.bucklingCheck.running = true
  p.bucklingCheck.progress = 0.65
  p.bucklingCheck.stage = 'Buckling modes'
  p.bucklingCheck.error = 'Buckling failed.'
  p.modalCheck.error = 'Vibration failed.'
  await nextTick()

  expect(host.textContent).not.toContain('Run simulation')
  expect(host.textContent).not.toContain('Buckling modes')
  expect(host.querySelector('[role="progressbar"]')).toBeNull()
  expect(Array.from(host.querySelectorAll('[role="alert"]'), (alert) => alert.textContent)).toEqual(
    ['Solve failed.', 'Buckling failed.', 'Vibration failed.'],
  )
})

const gpuBox = (host: HTMLElement) =>
  [...host.querySelectorAll('label')]
    .find((label) => label.textContent?.trim() === 'Use the GPU')!
    .querySelector('input')!

const help = () => document.getElementById('gpu-help')!.textContent!.trim()

it('disables the GPU with the reason when the browser has no WebGPU', () => {
  const { host } = mountSolveStep()
  const box = gpuBox(host)

  expect(box.checked).toBe(false)
  expect(box.disabled).toBe(true)
  expect(document.getElementById(box.getAttribute('aria-describedby')!)!.textContent).toBe(
    'This browser has no WebGPU.',
  )
})

it('turns the GPU on, stores it and tells what runs on the GPU', async () => {
  vi.stubGlobal('navigator', { ...navigator, gpu: {} })
  initGpu.mockResolvedValue('adapter')
  const { p, host } = mountSolveStep()
  const box = gpuBox(host)

  expect(box.disabled).toBe(false)
  expect(help()).toBe('Runs parts of the solve on the graphics card.')
  box.click()
  await vi.waitFor(() => expect(p.gpu.enabled).toBe(true))
  await nextTick()
  expect(box.checked).toBe(true)
  expect(initGpu).toHaveBeenCalledOnce()
  expect(JSON.parse(localStorage.getItem('feather-gpu')!)).toEqual({
    enabled: true,
    tangent: 'auto',
    solver: 'auto',
  })
  expect(help()).toBe('Generate the mesh to see what runs on the GPU.')

  p.volumeMesh = {
    nodeCount: 4000,
    tetCount: 1,
    prismCount: 0,
    pyramidCount: 0,
    passes: 1,
  } as GeneratedMesh
  p.plasticity = true
  await nextTick()
  expect(help()).toBe(
    'The element tangents and the multigrid preconditioner run on the GPU in single precision. The residual and the outer iterations of the linear solve stay on the CPU in double precision.',
  )
})

it('shows the GPU variants of the last solve and the fallback', async () => {
  const { p, host } = mountSolveStep()
  p.solve.gpu = { tangent: 'f32', solver: 'mixed', fallback: null }
  await nextTick()
  expect(host.querySelector('[role="status"]')!.textContent!.replace(/\s+/g, ' ').trim()).toBe(
    'Last solve: element tangent GPU f32, linear solve GPU mixed.',
  )
  expect(host.querySelector('[aria-label="GPU warnings"]')).toBeNull()

  p.solve.gpu = { tangent: 'cpu', solver: 'cpu', fallback: 'The GPU failed.' }
  await nextTick()
  expect(host.querySelector('[aria-label="GPU warnings"]')!.textContent).toBe('The GPU failed.')
})

it('disables the GPU with the reason when the GPU does not start', async () => {
  vi.stubGlobal('navigator', { ...navigator, gpu: {} })
  initGpu.mockRejectedValue(new Error('No adapter.'))
  const { p, host } = mountSolveStep()
  const box = gpuBox(host)

  box.click()
  await vi.waitFor(() => expect(p.gpu.error).toBe('The GPU did not start (No adapter).'))
  await nextTick()
  expect(box.checked).toBe(false)
  expect(box.disabled).toBe(true)
  expect(document.getElementById('gpu-help')!.textContent!.trim()).toBe(p.gpu.error)
})

it('keeps the advanced overrides closed by default and stores them', async () => {
  vi.stubGlobal('navigator', { ...navigator, gpu: {} })
  localStorage.setItem('feather-gpu', JSON.stringify({ enabled: true, tangent: 'auto' }))
  const { p, host } = mountSolveStep()
  const details = [...host.querySelectorAll('details')].find(
    (element) => element.querySelector('summary')!.textContent === 'Advanced',
  )!
  const tangent = host.querySelector<HTMLSelectElement>('#gpu-tangent')!

  expect(details.open).toBe(false)
  expect(tangent.disabled).toBe(false)
  expect([...tangent.options].map((option) => option.text)).toEqual([
    'Auto',
    'CPU',
    'GPU f32',
    'GPU mixed',
  ])
  expect(
    [...host.querySelector<HTMLSelectElement>('#gpu-solver')!.options].map((o) => o.text),
  ).toEqual(['Auto', 'CPU', 'GPU mixed', 'GPU f32'])
  tangent.value = 'mixed'
  tangent.dispatchEvent(new Event('change'))
  await nextTick()
  expect(p.gpu.tangent).toBe('mixed')
  expect(JSON.parse(localStorage.getItem('feather-gpu')!).tangent).toBe('mixed')
})

it('shows the slice with a volume mesh, and its color and whole element options when it is on', async () => {
  const { p, host } = mountSolveStep()
  const text = () => host.textContent!
  await nextTick()
  expect(solveSwitch(host, 'Slice')).toBeUndefined()

  p.volumeMesh = {
    nodeCount: 1,
    tetCount: 1,
    prismCount: 0,
    pyramidCount: 0,
    passes: 1,
  } as GeneratedMesh
  await nextTick()
  expect(solveSwitch(host, 'Slice')).toBeDefined()
  expect(text()).not.toContain('Color by')
  expect(text()).not.toContain('Show whole elements')

  solveSwitch(host, 'Slice').click()
  await nextTick()
  expect(p.slice.on).toBe(true)
  expect(text()).toContain('Color by')
  expect(text()).toContain('Show whole elements')
})
