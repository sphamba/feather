import { createPinia, getActivePinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import type { BucklingData, ModalData } from '@/engine/core'
import type { PartMesh } from '@/model/mesh'
import { useProjectStore, type Load, type PrintOption, type Result } from '@/stores/project'
import { closeFold } from '@/study/storage'
import ResultsStep from './ResultsStep.vue'

const viewerMocks = vi.hoisted(() => ({
  setModeShape:
    vi.fn<(result: BucklingData | ModalData | null, mode: number, animate: boolean) => void>(),
}))

const printAdvice = vi.hoisted(() => ({ options: [] as PrintOption[] }))
vi.mock('@/stores/project', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/stores/project')>()),
  printCandidates: () => [],
  printOptions: () => printAdvice.options,
}))

vi.mock('@/viewer/viewer', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/viewer/viewer')>()
  return {
    ...actual,
    Viewer: function () {
      return new Proxy(
        {},
        {
          get: (_, key) => {
            if (key === 'setModeShape') return viewerMocks.setModeShape
            return vi.fn<() => void>()
          },
        },
      )
    },
  }
})

vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
const media = vi.hoisted(() => ({ reduced: false }))
vi.stubGlobal(
  'matchMedia',
  vi.fn((query: string) => ({ matches: query.includes('reduced-motion') && media.reduced })),
)

const apps: App[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  apps.length = 0
  viewerMocks.setModeShape.mockClear()
  printAdvice.options = []
})

function render(
  safetyFactor: number,
  weakestCause: Result['weakestCause'],
  outdated = false,
  buckling?: BucklingData,
  overrides: Partial<Result> = {},
  largeRotation = false,
  largeStrain = false,
  plasticity = false,
) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.largeRotation = largeRotation
  p.largeStrain = largeStrain
  p.plasticity = plasticity
  p.result = {
    minSafetyFactor: safetyFactor,
    minSafetyFactorNode: 0,
    weakestCause,
    detail: new Uint8Array([1]),
    maxDeformation: 1,
    maxVonMises: 2,
    loadFraction: 1,
    maxStrain: 0,
    warnings: [],
    ...overrides,
  } as Result
  if (outdated) p.solvedSetup = '{}'
  if (buckling) p.buckling = buckling

  const host = document.createElement('div')
  const app = createApp(ResultsStep)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  return host
}

it.each([
  ['layers', 'Will break: the layers shear apart.'],
  ['infill', 'Will break: the infill fails at the walls.'],
  ['material', 'Will break: the material yields in compression.'],
] as const)('describes future failure below the safety limit for %s', (cause, expected) => {
  const host = render(0.5, cause)
  expect(host.querySelector('.safety p')!.textContent).toBe(expected)
})

it.each([
  ['layers', 2.5, 'Strong enough. At 2.5× the load, the layers shear apart first.'],
  ['infill', 1.5, 'Near the limit. At 1.5× the load, the infill fails at the walls first.'],
  ['material', 3, 'Strong enough. At 3× the load, the material yields in compression first.'],
] as const)('describes the first failure above the safety limit for %s', (cause, sf, expected) => {
  const host = render(sf, cause)
  expect(host.querySelector('.safety p')!.textContent).toBe(expected)
})

it.each([
  [0.8, 'fail', 'Buckling at 0.8× the load. The part buckles before it gets to this load.'],
  [
    1,
    'near',
    'Buckling at 1× the load. Real parts buckle at a lower load than this value (small defects). Keep a margin of at least 3.',
  ],
  [
    3,
    'near',
    'Buckling at 3× the load. Real parts buckle at a lower load than this value (small defects). Keep a margin of at least 3.',
  ],
  [4.2, 'safe', 'Buckling at 4.2× the load.'],
  [null, 'safe', 'No buckling under this load.'],
] as const)('shows the buckling threshold text for %s', (factor, color, expected) => {
  const factors = factor === null ? new Float64Array() : new Float64Array([factor])
  const host = render(5, 'material', false, { factors, modes: new Float32Array() })
  const line = host.querySelector('.buckling-result')!
  expect(line.textContent!.replace(/\s+/g, ' ').trim()).toBe(expected)
  expect(line.classList).toContain(color)
})

it('makes buckling the first failure below the safety factor', () => {
  const host = render(5, 'material', false, {
    factors: new Float64Array([4.2]),
    modes: new Float32Array(),
  })
  expect(host.querySelector('.safety p')!.textContent).toBe(
    'Strong enough. At 4.2× the load, the part buckles first.',
  )
})

it('offers only the available positive buckling modes and selects through the store', () => {
  const host = render(5, 'material', false, {
    factors: new Float64Array([2, 4]),
    modes: new Float32Array([1, 0, 0, 0, 1, 0]),
  })
  const p = useProjectStore()
  const select = host.querySelector<HTMLSelectElement>('#mode')!
  expect(Array.from(select.options, (option) => option.textContent?.trim())).toEqual([
    'Mode 1, 2× the load',
    'Mode 2, 4× the load',
  ])
  expect(p.bucklingMode).toBe(0)

  select.selectedIndex = 1
  select.dispatchEvent(new Event('change'))
  expect(p.bucklingMode).toBe(1)
  expect(host.textContent).not.toContain('Pause')
})

async function renderModal() {
  const host = render(5, 'material')
  const p = useProjectStore()
  const modal = {
    frequencies: new Float64Array([124, 310]),
    modes: new Float32Array([1, 0, 0, 0, 1, 0]),
  }
  p.modal = modal
  p.step = 4
  const viewApp = createApp((await import('@/components/view/ViewPort.vue')).default)
  apps.push(viewApp)
  viewApp.use(getActivePinia()!)
  viewApp.mount(document.createElement('div'))
  await nextTick()
  return { host, p, modal }
}

it('lists the vibration modes in Hz and animates them with a play and pause toggle', async () => {
  const { host, p, modal } = await renderModal()
  const select = host.querySelector<HTMLSelectElement>('#mode')!
  expect(Array.from(select.options, (option) => option.textContent?.trim())).toEqual([
    'Mode 1, 124 Hz',
    'Mode 2, 310 Hz',
  ])
  expect(host.textContent).toContain('Lowest natural frequency: 124 Hz.')
  expect(host.textContent).toContain('The loads and the contacts do not change the frequencies.')
  expect(viewerMocks.setModeShape).toHaveBeenLastCalledWith(modal, 0, true)

  const toggle = Array.from(host.querySelectorAll('button')).find(
    (button) => button.textContent?.trim() === 'Pause',
  )!
  toggle.click()
  await nextTick()
  expect(p.modalPlaying).toBe(false)
  expect(toggle.textContent?.trim()).toBe('Play')
  expect(viewerMocks.setModeShape).toHaveBeenLastCalledWith(modal, 0, false)

  select.selectedIndex = 1
  select.dispatchEvent(new Event('change'))
  await nextTick()
  expect(p.modalMode).toBe(1)
  expect(viewerMocks.setModeShape).toHaveBeenLastCalledWith(modal, 1, false)
})

it('shows buckling and vibration in Show and keeps one mode shape at a time', async () => {
  const { host, p, modal } = await renderModal()
  p.buckling = { factors: new Float64Array([2]), modes: new Float32Array(3) }
  await nextTick()
  const click = (label: string) =>
    Array.from(host.querySelectorAll('[aria-label="Show"] button'))
      .find((button) => button.textContent?.trim() === label)!
      .dispatchEvent(new Event('click'))
  click('Buckling')
  await nextTick()
  expect([p.bucklingMode, p.modalMode]).toEqual([0, null])
  click('Vibration')
  await nextTick()
  expect([p.bucklingMode, p.modalMode]).toEqual([null, 0])
  expect(viewerMocks.setModeShape).toHaveBeenLastCalledWith(modal, 0, true)
})

it('hides the play toggle when the user prefers reduced motion', async () => {
  media.reduced = true
  try {
    const { host } = await renderModal()
    expect(host.querySelector('#mode')).not.toBeNull()
    expect(host.textContent).not.toMatch(/Pause|Play/)
  } finally {
    media.reduced = false
  }
})

it('returns to normal results without deleting buckling data', async () => {
  const host = render(5, 'material', false, {
    factors: new Float64Array([2, 4]),
    modes: new Float32Array([1, 0, 0, 0, 1, 0]),
  })
  const p = useProjectStore()
  const buckling = p.buckling
  p.step = 4
  const viewApp = createApp((await import('@/components/view/ViewPort.vue')).default)
  apps.push(viewApp)
  viewApp.use(getActivePinia()!)
  viewApp.mount(document.createElement('div'))
  await nextTick()
  expect(p.bucklingMode).toBe(0)
  expect(viewerMocks.setModeShape).toHaveBeenLastCalledWith(buckling, 0, false)

  const deformation = Array.from(host.querySelectorAll('[aria-label="Show"] button')).find(
    (button) => button.textContent?.trim() === 'Deformation',
  )
  expect(deformation).toBeDefined()
  deformation!.dispatchEvent(new Event('click'))
  await nextTick()

  expect(host.querySelector('#mode')).toBeNull()
  expect(host.querySelector('#scale')).not.toBeNull()
  expect(host.querySelector('.buckling-result')).not.toBeNull()
  expect(p.bucklingMode).toBeNull()
  expect(p.buckling).toBe(buckling)
  expect(viewerMocks.setModeShape).toHaveBeenLastCalledWith(null, 0, false)
})

it.each([
  { largeRotation: false, largeStrain: false, plasticity: false, showsAdvice: true },
  { largeRotation: true, largeStrain: false, plasticity: false, showsAdvice: false },
  { largeRotation: false, largeStrain: true, plasticity: false, showsAdvice: false },
  { largeRotation: false, largeStrain: false, plasticity: true, showsAdvice: false },
])('shows large-rotation advice only when both nonlinear modes are off', (modes) => {
  const angle = (10 * Math.PI) / 180
  const host = render(
    2.5,
    'material',
    false,
    undefined,
    {
      maxDeformation: 0,
      mesh: {
        positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]),
        indices: new Uint32Array([0, 1, 2]),
      } as Result['mesh'],
      fields: {
        displacement: new Float32Array([0, 0, 0, 0, 0, 0, 0, Math.cos(angle) - 1, Math.sin(angle)]),
        deformation: new Float32Array(3),
        stress: new Float32Array(3),
        safetyFactor: new Float32Array(3),
      },
    },
    modes.largeRotation,
    modes.largeStrain,
    modes.plasticity,
  )
  const advice = 'The part turns a lot. Solve again with Large rotations for an accurate result.'
  const messages = Array.from(host.querySelectorAll('p'), (p) =>
    p.textContent!.replace(/\s+/g, ' ').trim(),
  )
  const button = Array.from(host.querySelectorAll('button')).find(
    (candidate) => candidate.textContent?.trim() === 'Solve with Large rotations',
  )
  expect(messages.includes(advice)).toBe(modes.showsAdvice)
  expect(button !== undefined).toBe(modes.showsAdvice)

  const run = vi.spyOn(useProjectStore(), 'runLargeRotationSolve').mockResolvedValue(true)
  button?.dispatchEvent(new Event('click'))
  expect(run).toHaveBeenCalledTimes(Number(modes.showsAdvice))
})

it('gives no large-rotation advice for a large translation with no rotation', async () => {
  const host = render(2.5, 'material', false, undefined, {
    maxDeformation: 0.5,
    mesh: {
      positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 1]),
      indices: new Uint32Array([0, 1, 2]),
    } as Result['mesh'],
    fields: {
      displacement: new Float32Array([0.5, 0, 0, 0.5, 0, 0, 0.5, 0, 0]),
      deformation: new Float32Array(3),
      stress: new Float32Array(3),
      safetyFactor: new Float32Array(3),
    },
  })
  const p = useProjectStore()
  Object.defineProperty(p, 'sizeMm', { configurable: true, value: [1, 1, 1] })
  p.result = { ...p.result! }
  await nextTick()
  expect(host.textContent).not.toContain('The part turns a lot')
})

it('shows the estimate disclaimer with a link to the validation report', () => {
  const link = render(2.5, 'material').querySelector<HTMLAnchorElement>('.safety .disclaimer a')!
  expect(link.closest('p')!.textContent!.replace(/\s+/g, ' ').trim()).toBe(
    'Estimate only, not certified. Validation',
  )
  expect(link.getAttribute('href')).toBe(`${import.meta.env.BASE_URL}validation_report.html`)
  expect(link.target).toBe('_blank')
})

it.each([
  { largeRotation: true, largeStrain: false, showsNote: true },
  { largeRotation: true, largeStrain: true, showsNote: false },
])('shows the large-strain note only without large strain', (modes) => {
  const host = render(
    2.5,
    'material',
    false,
    undefined,
    { maxStrain: 0.031 },
    modes.largeRotation,
    modes.largeStrain,
  )
  const note = 'The strain is large. The material model is not accurate at this strain.'
  const messages = Array.from(host.querySelectorAll('p'), (p) =>
    p.textContent!.replace(/\s+/g, ' ').trim(),
  )
  expect(messages.includes(note)).toBe(modes.showsNote)
})

it('shows the plastic deformation field and notes only when they are available', async () => {
  const fields = {
    displacement: new Float32Array(3),
    deformation: new Float32Array(1),
    stress: new Float32Array(1),
    safetyFactor: new Float32Array(1),
    plasticStrain: new Float32Array([0.01234]),
  }
  const host = render(
    2.5,
    'material',
    false,
    undefined,
    { maxPlasticStrain: 0.01234, fields },
    false,
    false,
    true,
  )
  const p = useProjectStore()
  const fieldButtons = () =>
    Array.from(host.querySelectorAll('[aria-label="Show"] button'), (button) =>
      button.textContent?.trim(),
    )
  expect(fieldButtons()).toEqual(['Stress', 'Deformation', 'Safety factor', 'Plastic deformation'])
  expect(host.textContent).toContain('The part yields. The permanent strain is up to 1.2 %.')
  expect(host.textContent).toContain('The permanent deformation is not available.')
  p.plasticUnload = false
  await nextTick()
  expect(host.textContent).not.toContain('The permanent deformation is not available.')
  expect(fieldButtons()).toContain('Plastic deformation')
  p.plasticUnload = true

  Array.from(host.querySelectorAll('[aria-label="Show"] button'))
    .find((button) => button.textContent?.trim() === 'Plastic deformation')!
    .dispatchEvent(new Event('click'))
  await nextTick()
  expect(p.field).toBe('plasticStrain')

  p.result = {
    ...p.result!,
    fields: { ...fields, permanentDisplacement: new Float32Array(3) },
  }
  await nextTick()
  expect(host.textContent).not.toContain('The permanent deformation is not available.')

  p.result = { ...p.result!, maxPlasticStrain: 0 }
  await nextTick()
  expect(host.textContent).not.toContain('The part yields.')
  expect(fieldButtons()).toEqual(['Stress', 'Deformation', 'Safety factor'])
  expect(p.field).toBe('stress')
})

it('offers Buckling only when a buckling result was computed', async () => {
  const host = render(5, 'material')
  const p = useProjectStore()
  const fieldButtons = () =>
    Array.from(host.querySelectorAll('[aria-label="Show"] button'), (button) =>
      button.textContent?.trim(),
    )
  expect(fieldButtons()).toEqual(['Stress', 'Deformation', 'Safety factor'])

  p.buckling = { factors: new Float64Array([2]), modes: new Float32Array(3) }
  await nextTick()
  expect(fieldButtons()).toEqual(['Stress', 'Deformation', 'Safety factor', 'Buckling'])
})

it('defaults to three bands for safety factor and ten for other fields', async () => {
  const host = render(2.5, 'material')
  const p = useProjectStore()
  const click = (group: string, label: string) => {
    Array.from(host.querySelectorAll(`[aria-label="${group}"] button`))
      .find((button) => button.textContent?.trim() === label)!
      .dispatchEvent(new Event('click'))
  }

  click('Show', 'Safety factor')
  await nextTick()
  click('Color scale', 'Bands')
  await nextTick()
  expect(p.field).toBe('safetyFactor')
  expect(p.bands).toBe(3)

  click('Show', 'Stress')
  click('Color scale', 'Continuous')
  click('Color scale', 'Bands')
  await nextTick()
  expect(p.bands).toBe(10)
})

it('shows the load fraction of a partial result', () => {
  const host = render(2.5, 'material', false, undefined, { loadFraction: 0.625 })
  expect(
    Array.from(host.querySelectorAll('p'), (p) => p.textContent!.replace(/\s+/g, ' ').trim()),
  ).toContain('The result is at 62.5 % of the load')
})

it.each([
  [1, 'The load went down after 67.9 % and came back to 100 % of the load in 18 steps.'],
  [0.452, 'The load path stopped after 200 steps at 45.2 % of the load.'],
])('shows the note of the load path at %s of the load', async (loadFraction, note) => {
  const host = render(2.5, 'material', false, undefined, { loadFraction, note })
  useProjectStore().arcLength = true
  await nextTick()
  const messages = Array.from(host.querySelectorAll('p'), (p) =>
    p.textContent!.replace(/\s+/g, ' ').trim(),
  )
  expect(messages).toContain(note)
  expect(messages).not.toContain('The result is at 45.2 % of the load')
})

it('shows mesh warnings without reporting an error', () => {
  const warning = 'The mesh volume is different from the part volume by 1.2 %.'
  const host = render(2.5, 'material', false, undefined, { warnings: [warning] })

  expect(host.querySelector('[aria-label="Mesh warnings"]')!.textContent).toBe(warning)
  expect(host.querySelector('[role="alert"]')).toBeNull()
})

it('formats small and large slice offsets in the shared output', async () => {
  const host = render(2.5, 'material', false, undefined, {
    mesh: {
      positions: new Float32Array([0, 0, 0, 1000, 1000, 1000]),
    } as Result['mesh'],
  })
  const p = useProjectStore()
  p.slice.on = true
  await nextTick()
  const output = host.querySelector<HTMLOutputElement>('output[for="slice-offset"]')!

  p.slice.offset = 0.5
  await nextTick()
  expect(output.textContent).toBe('0.5 mm')

  p.slice.offset = 1000
  await nextTick()
  expect(output.textContent).toBe('1\u202f000.0 mm')
})

const option = (infill: number, safetyFactor: number): PrintOption => ({
  face: null,
  rank: 0,
  direction: [0, 0, 1],
  infill,
  safetyFactor,
})

it('puts the slice in Display and folds the print advice above the export', async () => {
  printAdvice.options = [option(30, 2.1)]
  const host = render(1.2, 'material', false, undefined, {
    mesh: { positions: new Float32Array(6) } as Result['mesh'],
  })
  const p = useProjectStore()
  p.part = {
    name: 'part.stl',
    triangles: 0,
    size: [1, 1, 1],
    mesh: { positions: new Float32Array(), vertexPositions: new Float32Array() } as PartMesh,
    bytes: new Uint8Array(),
  }
  p.slice.on = true
  await nextTick()
  const blocks = Array.from(host.children).slice(-5)
  expect(blocks.map((block) => block.querySelector('summary b')!.textContent)).toEqual([
    'Display',
    'Refine',
    'Optimize',
    'Print advice',
    'Export',
  ])
  const toggles = Array.from(blocks[0]!.querySelectorAll('.toggle'), (label) =>
    label.textContent!.trim(),
  )
  expect(toggles).toEqual(['Show initial shape', 'Show forces', 'Show mesh lines', 'Slice'])
  expect(blocks[0]!.querySelector('#slice-offset')).not.toBeNull()
  expect(blocks[0]!.textContent).toContain('Swap side')
  const optimize = blocks[2] as HTMLDetailsElement
  const detail = optimize.querySelector<HTMLInputElement>('#detail-size')!
  expect(detail.disabled).toBe(true)
  expect(detail.value).toBe('')
  expect(optimize.textContent).toContain(
    'Default: the simulation mesh. Refine simulation or a smaller mesh size in the Solve step gives more detail.',
  )
  const useDefault = detail.nextElementSibling!.querySelector('input')!
  const toggleDefault = async (checked: boolean) => {
    useDefault.checked = checked
    useDefault.dispatchEvent(new Event('change'))
    await nextTick()
  }
  await toggleDefault(false)
  expect(p.detailSize).not.toBeNull()
  expect(detail.disabled).toBe(false)
  await toggleDefault(true)
  expect(p.detailSize).toBeNull()
  optimize.open = true
  closeFold('optimize')
  expect(optimize.open).toBe(false)
  expect(optimize.querySelector('summary .sum')!.textContent).toBe('Not optimized')
  const fold = blocks[3] as HTMLDetailsElement
  expect(fold.matches('details.substep')).toBe(true)
  expect(fold.open).toBe(false)
  expect(fold.querySelector('summary .sum')!.textContent).toBe('30 % infill, SF ≈ 2.1')

  printAdvice.options = [option(100, 0.8)]
  p.targetSafety = 3
  await nextTick()
  expect(fold.querySelector('summary .sum')!.textContent).toBe('Not strong enough')

  p.solvedSetup = '{}'
  await nextTick()
  expect(host.querySelector('details.advice')).toBeNull()
})

it('groups the safety card and stats in the Safety substep without an inline outdated note', () => {
  const host = render(2.5, 'material', true)
  const field = host.querySelector('.safety')!.parentElement!
  const safety = host.firstElementChild as HTMLDetailsElement
  expect(safety.contains(field)).toBe(true)
  expect(safety.open).toBe(true)
  expect(safety.classList).toContain('outdated')
  expect(safety.querySelector('.badge')!.textContent).toBe('!')
  expect(safety.querySelector('summary .sum')!.textContent).toBe('SF 2.5×, strong enough')
  expect(host.textContent).not.toContain('Outdated: a new simulation is in progress.')
  expect(Array.from(field.children).map((child) => child.tagName)).toEqual(['DIV', 'DIV', 'DL'])
  expect(field.querySelector<HTMLInputElement>('#weak-points')!.value).toBe('1')
})

it('shows the reaction force of each displacement and its component along the displacement', async () => {
  const host = render(3, 'material', false, undefined, {
    reactions: [
      { id: 1, force: [0, 0, -12.5] },
      { id: 2, force: [3, 0, -4] },
    ],
  })
  const p = useProjectStore(getActivePinia())
  p.loads = [1, 2].map((id): Load => ({
    id,
    kind: 'displacement',
    target: { type: 'face', ids: [id] },
    unit: 'mm',
    vector: [0, 0, -1],
    others: 'free',
  }))
  await nextTick()
  const rows = [...host.querySelectorAll('dl > div')]
    .map((row) => row.textContent!.replace(/\s+/g, ' ').trim())
    .filter((text) => text.startsWith('Reaction force'))
  expect(rows).toEqual([
    'Reaction force 1 ? 12.5 N',
    'Reaction force 2 ? 5 N (4 N along the displacement)',
  ])
})
