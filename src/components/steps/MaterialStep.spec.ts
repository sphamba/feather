import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import type { GeneratedMesh } from '@/engine/core'
import { placeOnPlate, type PartMesh } from '@/model/mesh'
import { identityRotation, turnRotation, type Vector3 } from '@/model/orientation'
import {
  updateSafety,
  useProjectStore,
  type MaterialKey,
  type StressResult,
} from '@/stores/project'
import MaterialStep from './MaterialStep.vue'
import ResultsStep from './ResultsStep.vue'

const viewer = vi.hoisted(() => ({
  setPlate: vi.fn<(size: number, sizeMm: number) => void>(),
  setMesh: vi.fn<(mesh: PartMesh, preserveCamera?: boolean) => void>(),
  setLayers: vi.fn<(step: number, direction: Vector3, pitch: number) => void>(),
}))

vi.mock('@/viewer/viewer', () => ({
  Viewer: class {
    setPlate = viewer.setPlate
    setPicking() {}
    setMesh = viewer.setMesh
    setLayers = viewer.setLayers
    dispose() {}
  },
}))

const apps: App[] = []
const hosts: HTMLElement[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  for (const host of hosts) host.remove()
  apps.length = 0
  hosts.length = 0
  vi.clearAllMocks()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function render() {
  vi.stubGlobal('matchMedia', () => ({ matches: true }))
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.step = 1
  const host = document.body.appendChild(document.createElement('div'))
  hosts.push(host)
  const app = createApp(MaterialStep)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  return { host, p }
}

function filamentButton(host: HTMLElement, label: string) {
  return [...host.querySelectorAll<HTMLButtonElement>('.chips button')].find(
    (button) => button.textContent?.trim() === label,
  )!
}

function materialInput(host: HTMLElement, label: string) {
  const container = [...host.querySelectorAll('.material-grid label')].find(
    (item) => item.querySelector('span')!.textContent === label,
  )!
  return container.querySelector<HTMLInputElement>('input')!
}

it('shows six presets and one Custom button with the selected pressed state', async () => {
  const { host, p } = render()
  const buttons = [...host.querySelectorAll<HTMLButtonElement>('.chips button')]
  expect(buttons.map((button) => button.textContent?.trim())).toEqual([
    'PLA',
    'PETG',
    'ABS',
    'Nylon',
    'PC',
    'TPU',
    'Custom',
  ])
  expect(filamentButton(host, 'PLA').getAttribute('aria-pressed')).toBe('true')

  filamentButton(host, 'Custom').click()
  await nextTick()

  expect(p.filament).toBe('Custom')
  expect(filamentButton(host, 'Custom').getAttribute('aria-pressed')).toBe('true')
  expect(host.textContent).toContain('Preset source: Custom values')
})

it('keeps the source, chart and solid filament notice inside the disclosure', async () => {
  const { host } = render()
  const details = host.querySelector<HTMLDetailsElement>('details.material-fields')!
  const chart = host.querySelector('.material-chart')!
  const help = [...host.querySelectorAll('.help')]
  const source = help.find((item) => item.textContent?.startsWith('Preset source:'))!
  const notice = help.find((item) => item.textContent?.includes('Solid filament model.'))!
  const selectedNote = help.find((item) => item.textContent?.startsWith('PLA:'))!

  expect(details.open).toBe(false)
  for (const item of [source, chart, notice]) expect(details.contains(item)).toBe(true)
  expect(details.contains(selectedNote)).toBe(false)
  expect(chart.querySelector('svg')).not.toBeNull()
  expect(chart.textContent).toContain('Solver model')
  expect(chart.textContent).toContain('Strength XY')
  expect(chart.textContent).toContain('Strength Z')
  expect(chart.textContent).toContain('Yield')

  details.open = true
  await nextTick()

  expect(details.open).toBe(true)
  expect(host.querySelector('.material-chart')).toBe(chart)
  expect(notice.textContent).toContain('Plasticity switch in the Solve step')
})

it('shows all fields with units, ranges and the Plasticity hint', () => {
  const { host } = render()
  const fields = [
    ['Elastic modulus (MPa)', '1', '100000'],
    ['Poisson ratio', '0', '0.5'],
    ['Modulus across layers (MPa)', '1', '100000'],
    ['Poisson ratio across layers', '0', '0.5'],
    ['Shear modulus across layers (MPa)', '1', '100000'],
    ['Density (kg/m³)', '1', '25000'],
    ['Yield stress (MPa)', '0.1', '10000'],
    ['Hardening modulus (MPa)', '0', '100000'],
    ['In-plane strength (MPa)', '0.1', '10000'],
    ['Layer strength (MPa)', '0.1', '10000'],
    ['Layer shear strength (MPa)', '0.1', '10000'],
    ['Infill strength exponent', '0.1', '5'],
    ['Infill stiffness exponent', '0.1', '5'],
  ]

  expect(host.querySelectorAll('.material-grid input')).toHaveLength(fields.length)
  for (const [label, min, max] of fields) {
    const input = materialInput(host, label!)
    expect(input.type).toBe('number')
    expect(input.required).toBe(true)
    expect(input.min).toBe(min)
    expect(input.max).toBe(max)
    expect(input.step).toBe('any')
  }
  expect(host.textContent).toContain(
    'The yield and hardening values apply when Plasticity is on. The other values always apply.',
  )
  expect(host.textContent).toContain('Strain (%)')
  expect(host.textContent).toContain('Stress (MPa)')
  const label = host.querySelector('.material-chart svg')!.getAttribute('aria-label')!
  expect(label).toContain('PLA')
  expect(label).toContain('Elastic modulus 2\u202f900 MPa')
  expect(label).toContain('Yield stress 45 MPa')
  expect(label).toContain('In-plane strength 45 MPa')
  expect(label).toContain('Layer strength 26 MPa')
})

it('shows the layer fields only for a layered material, with a note for isotropic laws', async () => {
  const { host, p } = render()
  const box = host.querySelector<HTMLInputElement>('.layered input')!
  expect(box.checked).toBe(true)
  expect(materialInput(host, 'Modulus across layers (MPa)').value).toBe('2500')
  expect(host.textContent).not.toContain('Plasticity and Large strain use')
  p.plasticity = true
  await nextTick()
  expect(host.textContent).toContain('Plasticity and Large strain use')

  box.click()
  await nextTick()
  expect(p.layered).toBe(false)
  expect(host.querySelectorAll('.material-grid input')).toHaveLength(10)
  expect(host.textContent).not.toContain('Plasticity and Large strain use')
})

it('sends every valid field edit to the store action', () => {
  const { host, p } = render()
  const action = vi.spyOn(p, 'editMaterial')
  const edits: [string, MaterialKey, number][] = [
    ['Elastic modulus (MPa)', 'E', 3100],
    ['Poisson ratio', 'nu', 0.4],
    ['Density (kg/m³)', 'density', 1300],
    ['Yield stress (MPa)', 'yield', 50],
    ['Hardening modulus (MPa)', 'hardening', 0],
    ['In-plane strength (MPa)', 'strengthXY', 55],
    ['Layer strength (MPa)', 'strengthZ', 20],
    ['Layer shear strength (MPa)', 'shearZ', 12],
    ['Infill strength exponent', 'infillExponent', 2],
    ['Infill stiffness exponent', 'infillModulusExponent', 1.5],
  ]

  for (const [label, key, value] of edits) {
    const input = materialInput(host, label)
    input.value = String(value)
    input.dispatchEvent(new Event('change'))
    expect(action).toHaveBeenLastCalledWith(key, value)
  }
  expect(action).toHaveBeenCalledTimes(edits.length)
  expect(p.filament).toBe('Custom')
})

it.each([
  ['Poisson ratio', 'nu', '0.5'],
  ['Elastic modulus (MPa)', 'E', ''],
  ['Density (kg/m³)', 'density', '25001'],
] as const)('restores the active value after an invalid %s edit', async (label, key, value) => {
  const { host, p } = render()
  const input = materialInput(host, label)
  const previous = input.value
  const action = vi.spyOn(p, 'editMaterial')

  input.value = value
  input.dispatchEvent(new Event('change'))
  await nextTick()

  expect(action).not.toHaveBeenCalled()
  expect(input.value).toBe(previous)
  expect(p.material[key]).toBe(Number(previous))
  expect(p.filament).toBe('PLA')
})

it('keeps the last valid line width when the field is empty', () => {
  const { host, p } = render()
  const input = host.querySelector<HTMLInputElement>('#line')!
  input.value = '0.5'
  input.dispatchEvent(new Event('input'))
  expect(p.lineWidth).toBe(0.5)
  input.value = ''
  input.dispatchEvent(new Event('input'))
  input.dispatchEvent(new Event('change'))
  expect(p.lineWidth).toBe(0.5)
  expect(input.value).toBe('0.5')
})

it('restores every field when a preset is selected', async () => {
  const { host, p } = render()
  p.editMaterial('E', 3100)
  p.editMaterial('nu', 0.4)
  p.editMaterial('density', 1300)
  p.editMaterial('yield', 50)
  p.editMaterial('hardening', 0)
  p.editMaterial('strengthXY', 55)
  p.editMaterial('strengthZ', 20)
  p.editMaterial('infillExponent', 2)
  p.editMaterial('infillModulusExponent', 1.5)

  filamentButton(host, 'PETG').click()
  await nextTick()

  const expected: [string, string][] = [
    ['Elastic modulus (MPa)', '1600'],
    ['Poisson ratio', '0.38'],
    ['Density (kg/m³)', '1270'],
    ['Yield stress (MPa)', '35'],
    ['Hardening modulus (MPa)', '20'],
    ['In-plane strength (MPa)', '38'],
    ['Layer strength (MPa)', '25'],
    ['Layer shear strength (MPa)', '14'],
    ['Infill strength exponent', '1.89'],
    ['Infill stiffness exponent', '1.37'],
  ]
  for (const [label, value] of expected) expect(materialInput(host, label!).value).toBe(value)
})

it('puts the filament, the infill, the walls and the print direction in substeps, with walls closed', () => {
  const { host } = render()
  const substeps = [...host.querySelectorAll<HTMLDetailsElement>('details.substep')]
  expect(substeps.map((item) => item.querySelector('summary b')!.firstChild!.textContent)).toEqual([
    'Filament',
    'Infill',
    'Walls',
    'Print direction',
  ])
  expect(substeps.map((item) => item.open)).toEqual([true, true, false, true])
  expect(substeps[0]!.querySelector('.chips')).not.toBeNull()
  expect(substeps[0]!.querySelector('details.material-fields')).not.toBeNull()
  expect(substeps[1]!.querySelector('#infill')).not.toBeNull()
  expect(host.querySelectorAll('#infill')).toHaveLength(1)
})

it('warns next to the infill title when the infill is less than 100 %', async () => {
  const { host, p } = render()
  const warning = () => host.querySelector('summary .info-tip.warn')
  p.infill = 20
  await nextTick()
  expect(warning()!.getAttribute('aria-label')).toBe('Experimental feature')
  expect(
    document.getElementById(warning()!.getAttribute('aria-describedby')!)!.textContent,
  ).toMatch(/Experimental feature/)
  p.infill = 100
  await nextTick()
  expect(warning()).toBeNull()
})

it('sets the infill slider in steps of 5 % and keeps a loaded value that is not a step', async () => {
  const { host, p } = render()
  const slider = host.querySelector<HTMLInputElement>('#infill')!
  expect([slider.min, slider.max, slider.step]).toEqual(['5', '100', '5'])
  p.infill = 23
  await nextTick()
  expect(host.querySelector('output[for="infill"]')!.textContent).toBe('23 %')
  slider.value = '100'
  slider.dispatchEvent(new Event('input'))
  expect(p.infill).toBe(100)
})

it('shows a status spinner in the Walls field while the infill is calculated', async () => {
  const { host, p } = render()
  const status = () => host.querySelector('[role="status"]')
  await nextTick()
  expect(status()).toBeNull()
  p.infillBusy = true
  await nextTick()
  expect(status()!.textContent!.trim()).toBe('Calculating the infill…')
  expect(status()!.querySelector('.spinner')!.getAttribute('aria-hidden')).toBe('true')
  expect(status()!.closest('details')!.querySelector('summary b')!.textContent).toBe('Walls')
  p.infillBusy = false
  await nextTick()
  expect(status()).toBeNull()
})

it('shows the infill compliance and weakness factors from the infill and the exponents', async () => {
  const { host, p } = render()
  const details = host.querySelector('details.material-fields')!
  const help = (text: string) => () =>
    [...host.querySelectorAll('.help')].find((item) => item.textContent?.trim().startsWith(text))
  const line = help('Infill is weaker than solid walls')
  const compliant = help('Infill is more compliant than solid walls')

  p.infill = 100
  await nextTick()
  expect(line()).toBeUndefined()
  expect(compliant()).toBeUndefined()
  p.infill = 20
  await nextTick()
  expect(details.contains(line()!)).toBe(false)
  expect(compliant()!.nextElementSibling).toBe(line())
  expect(compliant()!.querySelector('b')!.textContent).toBe('9.1x')
  expect(line()!.querySelector('b')!.textContent).toBe(`${Math.round(1 / (1.32 * 0.2 ** 1.89))}x`)

  const input = materialInput(host, 'Infill strength exponent')
  input.value = '1'
  input.dispatchEvent(new Event('change'))
  await nextTick()
  expect(line()!.textContent).toBe('Infill is weaker than solid walls 3.8x')

  p.infill = 70
  await nextTick()
  expect(line()!.textContent).toBe('Infill is weaker than solid walls 1.1x')

  p.infill = 75
  await nextTick()
  expect(line()).toBeUndefined()
})

it('shows the angle next to the print direction turn buttons', async () => {
  const { host, p } = render()
  const input = host.querySelector<HTMLInputElement>('input[aria-label="Turn angle in degrees"]')!
  expect(input.value).toBe('90')

  input.value = '45'
  input.dispatchEvent(new Event('input'))
  input.dispatchEvent(new Event('change'))
  await nextTick()
  Array.from(host.querySelectorAll('button'))
    .find((button) => button.textContent?.trim() === 'Turn around X')!
    .click()

  expect(p.printDirection[0]).toBeCloseTo(0)
  expect(p.printDirection[1]).toBeCloseTo(Math.SQRT1_2)
  expect(p.printDirection[2]).toBeCloseTo(Math.SQRT1_2)
})

it('scales the plate to file units and updates it when the unit changes', async () => {
  const { p } = render()
  expect(viewer.setPlate).toHaveBeenLastCalledWith(200, 200)

  p.unit = 'cm'
  await nextTick()

  expect(viewer.setPlate).toHaveBeenLastCalledWith(20, 200)
})

it('spins the displayed part around plate Z without changing the layer direction', async () => {
  const { host, p } = render()
  const mesh: PartMesh = {
    positions: new Float32Array([0, 0, 0, 2, 0, 0, 0, 1, 0]),
    normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
    indices: new Uint32Array([0, 1, 2]),
    faceIds: new Uint32Array([0, 0, 0]),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array([0]),
    vertexPositions: new Float32Array(),
    faceCount: 1,
    edgeCount: 0,
  }
  p.part = { name: 'triangle.stl', triangles: 1, size: [2, 1, 0], mesh, bytes: new Uint8Array() }
  await nextTick()
  const before =
    viewer.setMesh.mock.calls[viewer.setMesh.mock.calls.length - 1]![0].positions.slice()
  const direction = viewer.setLayers.mock.calls[viewer.setLayers.mock.calls.length - 1]![1]

  Array.from(host.querySelectorAll('button'))
    .find((button) => button.textContent?.trim() === 'Turn around Z')!
    .click()
  await nextTick()

  expect(p.printRotation).toEqual(turnRotation(identityRotation(), 2, 90))
  expect(p.printDirection).toEqual([0, 0, 1])
  const placed = viewer.setMesh.mock.calls[viewer.setMesh.mock.calls.length - 1]![0]
  expect(placed.positions).not.toEqual(before)
  expect(placed.positions).toEqual(placeOnPlate(mesh, p.printRotation).positions)
  expect(viewer.setLayers.mock.calls[viewer.setLayers.mock.calls.length - 1]![1]).toEqual(direction)
})

it('clips the linear-only line above the y range and ignores the Plasticity switch', async () => {
  const { host, p } = render()
  const chart = host.querySelector('.material-chart')!
  const linear = chart.querySelector('polyline[stroke-dasharray="6 4"]')!
  const points = linear.getAttribute('points')!.split(' ')
  const end = points[points.length - 1]!.split(',')

  expect(Number(end[1])).toBeLessThan(8)
  expect(linear.closest('g[clip-path]')).not.toBeNull()
  expect(chart.querySelector('clipPath rect')!.getAttribute('y')).toBe('8')
  expect(chart.querySelector('circle')!.closest('g[clip-path]')).toBeNull()

  p.plasticity = true
  await nextTick()
  expect(linear.getAttribute('points')).toBe(points.join(' '))
})

it('applies an option in the Material step with the infill and the face at once for reduced motion', async () => {
  vi.stubGlobal('matchMedia', () => ({ matches: true }))
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  const bottomAndSide = [
    [0, 0, 0, 0, 1, 0, 1, 1, 0],
    [0, 0, 0, 1, 1, 0, 1, 0, 0],
    [1, 0, 0, 1, 1, 0, 1, 1, 1],
    [1, 0, 0, 1, 1, 1, 1, 0, 1],
  ]
  const mesh: PartMesh = {
    positions: new Float32Array(bottomAndSide.flat()),
    normals: new Float32Array(36),
    indices: new Uint32Array(Array.from({ length: 12 }, (_, i) => i)),
    faceIds: new Uint32Array([0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1]),
    edgePositions: new Float32Array(),
    edgeIds: new Uint32Array(),
    triangleFace: new Uint32Array([0, 0, 1, 1]),
    vertexPositions: new Float32Array(),
    faceCount: 2,
    edgeCount: 0,
  }
  p.part = { name: 'part', triangles: 4, size: [1, 1, 1], mesh, bytes: new Uint8Array() }
  await nextTick()
  p.step = 4
  const stress = {
    mesh: { positions: new Float32Array(3), wallVolume: 1, coreVolume: 1 } as GeneratedMesh,
    stressComponents: new Float32Array([0, 0, 10, 0, 0, 0, 0, 0, 0.2, 0, 0, 0]),
    coreStressComponents: new Float32Array([0, 0, 0.2, 0, 0, 0, 0, 0, 0.2, 0, 0, 0]),
    nodeRegions: new Uint8Array([0, 1]),
    nodePositions: new Float32Array(6),
    surfaceNodes: new Uint32Array([0, 1]),
    warnings: [],
    maxStrain: 0,
    maxPlasticStrain: 0,
    maxDeformation: 1,
    maxVonMises: 10,
    loadFraction: 1,
    fields: {},
  } as unknown as StressResult
  p.result = updateSafety(stress, p.printDirection, 45, 26, 14, 0.2)

  const results = document.createElement('div')
  const material = document.body.appendChild(document.createElement('div'))
  hosts.push(material)
  for (const [component, host] of [
    [ResultsStep, results],
    [MaterialStep, material],
  ] as const) {
    const app = createApp(component)
    apps.push(app)
    app.use(pinia)
    app.mount(host)
  }
  const scroll = vi.fn<() => void>()
  material.querySelector<HTMLElement>('.plate-scene')!.scrollIntoView = scroll
  const line = results.querySelector('.advice-line')!
  expect(line.textContent).toContain(
    'To use less material: 10 % infill, the 2nd largest flat face (+X side) on the plate, SF ≈',
  )
  line.querySelector('button')!.click()
  await new Promise((resolve) => setTimeout(resolve))

  expect(p.step).toBe(1)
  expect(scroll).toHaveBeenCalled()
  expect(p.infill).toBe(10)
  expect(p.printDirection.map((value) => Math.round(value))).toEqual([-1, 0, 0])
})
