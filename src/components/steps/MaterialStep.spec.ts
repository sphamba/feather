import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { useProjectStore, type MaterialKey } from '@/stores/project'
import MaterialStep from './MaterialStep.vue'

vi.mock('@/viewer/viewer', () => ({
  Viewer: class {
    setPlate() {}
    setPicking() {}
    setMesh() {}
    setLayers() {}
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

it('shows all seven fields with units, ranges and the Plasticity hint', () => {
  const { host } = render()
  const fields = [
    ['Elastic modulus (MPa)', '1', '100000'],
    ['Poisson ratio', '0', '0.5'],
    ['Density (kg/m³)', '1', '25000'],
    ['Yield stress (MPa)', '0.1', '10000'],
    ['Hardening modulus (MPa)', '0', '100000'],
    ['In-plane strength (MPa)', '0.1', '10000'],
    ['Layer strength (MPa)', '0.1', '10000'],
  ]

  expect(host.querySelectorAll('.material-grid input')).toHaveLength(7)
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
  expect(label).toContain('Elastic modulus 2,900 MPa')
  expect(label).toContain('Yield stress 45 MPa')
  expect(label).toContain('In-plane strength 51 MPa')
  expect(label).toContain('Layer strength 17 MPa')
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
  ]

  for (const [label, key, value] of edits) {
    const input = materialInput(host, label)
    input.value = String(value)
    input.dispatchEvent(new Event('change'))
    expect(action).toHaveBeenLastCalledWith(key, value)
  }
  expect(action).toHaveBeenCalledTimes(7)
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

it('restores every field when a preset is selected', async () => {
  const { host, p } = render()
  p.editMaterial('E', 3100)
  p.editMaterial('nu', 0.4)
  p.editMaterial('density', 1300)
  p.editMaterial('yield', 50)
  p.editMaterial('hardening', 0)
  p.editMaterial('strengthXY', 55)
  p.editMaterial('strengthZ', 20)

  filamentButton(host, 'PETG').click()
  await nextTick()

  const expected: [string, string][] = [
    ['Elastic modulus (MPa)', '1600'],
    ['Poisson ratio', '0.38'],
    ['Density (kg/m³)', '1270'],
    ['Yield stress (MPa)', '35'],
    ['Hardening modulus (MPa)', '20'],
    ['In-plane strength (MPa)', '47'],
    ['Layer strength (MPa)', '18'],
  ]
  for (const [label, value] of expected) expect(materialInput(host, label!).value).toBe(value)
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
  expect(p.printDirection[1]).toBeCloseTo(-Math.SQRT1_2)
  expect(p.printDirection[2]).toBeCloseTo(Math.SQRT1_2)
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
