import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, toRaw, type App } from 'vue'
import viewPortSource from './ViewPort.vue?raw'
import gizmoSource from './AxesGizmo.vue?raw'
import type { BucklingData } from '@/engine/core'
import type { GeneratedMesh, PartMesh } from '@/model/mesh'
import {
  updateSafety,
  useProjectStore,
  type Load,
  type Result,
  type Support,
} from '@/stores/project'
import { safetyMarkerLabel, type ResultField } from '@/viewer/render/result'
import type { LabelAnchor } from '@/viewer/viewer'

const viewerMocks = vi.hoisted(() => ({
  setResultMarkers: vi.fn<(positions: number[][], labelPoints?: number[][]) => void>(),
  setVolumeMesh: vi.fn<(mesh: unknown) => void>(),
  setModeShape: vi.fn<(result: BucklingData | null, mode: number) => void>(),
  setField: vi.fn<(field: ResultField, max: number) => void>(),
  setDeformation: vi.fn<(scale: number) => void>(),
  setResult: vi.fn<(fields: unknown) => void>(),
  setSlice:
    vi.fn<(settings: unknown, result: unknown, rotation: unknown, mesh?: unknown) => void>(),
  setHighlight: vi.fn<(...args: unknown[]) => void>(),
  setAnchor: vi.fn<(...args: unknown[]) => void>(),
  setPicking: vi.fn<(...args: unknown[]) => void>(),
  setInfillEdges: vi.fn<(positions: Float32Array) => void>(),
  turnTo: vi.fn<(...args: unknown[]) => void>(),
  showMotion: vi.fn<(...args: unknown[]) => void>(),
  setForces: vi.fn<(loads: Float32Array, reactions: Float32Array, labels: unknown[]) => void>(),
  onOverlay:
    vi.fn<
      (options: {
        onOverlay?: (overlay: { box: []; gizmo: [] }) => void
        onAnchorMove?: (positions: { x: number; y: number; visible: boolean }[]) => void
        onLabels?: (labels: LabelAnchor[], center: { x: number; y: number } | null) => void
      }) => void
    >(),
}))

vi.mock('@/viewer/viewer', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/viewer/viewer')>()
  return {
    ...actual,
    Viewer: function (
      _canvas: HTMLCanvasElement,
      _select: unknown,
      options: { onOverlay?: (overlay: { box: []; gizmo: [] }) => void },
    ) {
      viewerMocks.onOverlay(options)
      return new Proxy(
        {},
        {
          get: (_, key) => {
            if (key === 'setModeShape') return viewerMocks.setModeShape
            if (key === 'setVolumeMesh') return viewerMocks.setVolumeMesh
            if (key === 'setField') return viewerMocks.setField
            if (key === 'setResultMarkers') return viewerMocks.setResultMarkers
            if (key === 'setDeformation') return viewerMocks.setDeformation
            if (key === 'setResult') return viewerMocks.setResult
            if (key === 'setSlice') return viewerMocks.setSlice
            if (key === 'setHighlight') return viewerMocks.setHighlight
            if (key === 'setAnchor') return viewerMocks.setAnchor
            if (key === 'setPicking') return viewerMocks.setPicking
            if (key === 'setInfillEdges') return viewerMocks.setInfillEdges
            if (key === 'turnTo') return viewerMocks.turnTo
            if (key === 'showMotion') return viewerMocks.showMotion
            if (key === 'setForces') return viewerMocks.setForces
            return vi.fn<() => void>()
          },
        },
      )
    },
  }
})

vi.stubGlobal('WebGL2RenderingContext', new Proxy({}, { get: (_, key) => key }))
vi.stubGlobal(
  'matchMedia',
  vi.fn(() => ({ matches: false })),
)

const apps: App[] = []
const styles: HTMLStyleElement[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  for (const style of styles) style.remove()
  apps.length = 0
  styles.length = 0
  document.body.replaceChildren()
  viewerMocks.setResultMarkers.mockClear()
  viewerMocks.setVolumeMesh.mockClear()
  viewerMocks.setModeShape.mockClear()
  viewerMocks.setField.mockClear()
  viewerMocks.setDeformation.mockClear()
  viewerMocks.setResult.mockClear()
  viewerMocks.setSlice.mockClear()
  viewerMocks.setHighlight.mockClear()
  viewerMocks.setAnchor.mockClear()
  viewerMocks.setPicking.mockClear()
  viewerMocks.setInfillEdges.mockClear()
  viewerMocks.turnTo.mockClear()
  viewerMocks.showMotion.mockClear()
  viewerMocks.setForces.mockClear()
  viewerMocks.onOverlay.mockReset()
})

function stressResult(maxVonMises: number): Result {
  return {
    mesh: { positions: new Float32Array([0, 0, 0, 20, 0, 0]), indices: new Uint32Array() },
    fields: {
      displacement: new Float32Array(3),
      deformation: new Float32Array(1),
      stress: new Float32Array([maxVonMises]),
      safetyFactor: new Float32Array([2]),
    },
    nodePositions: new Float32Array(3),
    volumeDisplacement: new Float32Array(3),
    stressComponents: new Float32Array(6),
    nodeRegions: new Uint8Array([0]),
    surfaceNodes: new Uint32Array([0]),
    minSafetyFactor: 0.5,
    minSafetyFactorAt: [0, 0, 0],
    minSafetyFactorNode: 0,
    minSafetyStress: maxVonMises,
    fi: new Float32Array([2]),
    cause: new Uint8Array([1]),
    detail: new Uint8Array([0]),
    maxDeformationAt: [0, 0, 0],
    maxDeformationNode: 0,
    maxVonMises,
    maxDeformation: 3,
    loadFraction: 1,
    maxStrain: 0,
    maxPlasticStrain: 0,
    openFaces: new Uint32Array(),
  } as Result
}

async function showWeakLabels(host: HTMLElement, count: number) {
  const frames: FrameRequestCallback[] = []
  const frame = vi
    .spyOn(window, 'requestAnimationFrame')
    .mockImplementation((callback) => frames.push(callback))
  viewerMocks.onOverlay.mock.lastCall![0].onLabels!(
    Array.from({ length: count }, (_, index) => ({
      id: -2 - index,
      x: 100 + 50 * index,
      y: 200,
      visible: true,
      hidden: index > 0,
      ends: [{ x: 100 + 50 * index, y: 200, visible: true, hidden: index > 0 }],
    })),
    { x: 500, y: 400 },
  )
  while (frames.length) frames.shift()!(0)
  frame.mockRestore()
  await nextTick()
  return [...host.querySelectorAll<HTMLElement>('.view-label.weak')]
}

function regionalStressResult(wall: number, infill: number): Result {
  return {
    ...stressResult(Math.max(wall, infill)),
    stressComponents: new Float32Array([0, 0, wall, 0, 0, 0, 0, 0, wall, 0, 0, 0]),
    coreStressComponents: new Float32Array([0, 0, infill, 0, 0, 0, 0, 0, infill, 0, 0, 0]),
    nodeRegions: new Uint8Array([0, 1]),
    wallStressUsage: new Float32Array([wall / 50, wall / 50]),
    coreStressUsage: new Float32Array([infill / 50, infill / 50]),
  }
}

it('shows the infill stress legend below full infill only when the slice is on', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.infill = 100
  p.result = regionalStressResult(20, 3)
  p.step = 4

  const host = document.createElement('div')
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  await nextTick()

  expect(host.querySelectorAll('.legend')).toHaveLength(1)
  expect(host.querySelector('.legend b')!.textContent).toBe('Von Mises stress (MPa)')

  p.infill = 99
  await nextTick()
  expect(Array.from(host.querySelectorAll('.legend b'), (label) => label.textContent)).toEqual([
    'Von Mises stress walls (MPa)',
  ])

  p.slice.on = true
  await nextTick()
  expect(Array.from(host.querySelectorAll('.legend b'), (label) => label.textContent)).toEqual([
    'Von Mises stress walls (MPa)',
    'Von Mises stress infill (MPa)',
  ])
})

it.each([
  { wall: 60, infill: 20, cappedRegion: 0 },
  { wall: 20, infill: 60, cappedRegion: 1 },
])(
  'shows a cap mark only for the $cappedRegion regional legend',
  async ({ wall, infill, cappedRegion }) => {
    const pinia = createPinia()
    setActivePinia(pinia)
    const p = useProjectStore()
    p.infill = 99
    p.slice.on = true
    p.strengthXY = 50
    p.result = regionalStressResult(wall, infill)
    p.step = 4

    const host = document.createElement('div')
    const app = createApp((await import('./ViewPort.vue')).default)
    apps.push(app)
    app.use(pinia)
    app.mount(host)
    await nextTick()

    const legends = host.querySelectorAll('.legend')
    for (const [index, legend] of legends.entries())
      expect(legend.querySelector('.ends')!.textContent).toBe(
        index === cappedRegion ? '025≥ 50' : '02550',
      )
  },
)

it('caps the stress colour range and legend without changing the maximum marker', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.strengthXY = 40
  p.result = updateSafety(stressResult(90), p.printDirection, 40, p.strengthZ, p.shearZ, 1)
  p.step = 4
  p.bands = 5

  const host = document.createElement('div')
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  await nextTick()

  expect(viewerMocks.setField).toHaveBeenLastCalledWith('stress', 40)
  expect(host.querySelector('.ends')!.textContent).toBe('0≥ 40')
  expect(viewerMocks.setResultMarkers).toHaveBeenLastCalledWith([[0, 0, 0]], [[0, 0, 0]])
  const [label] = await showWeakLabels(host, 1)
  expect(label!.textContent!.trim()).toBe('SF ∞, material yields in tension')

  p.bands = 0
  await nextTick()
  expect(host.querySelector('.ends')!.textContent).toBe('020≥ 40')

  p.strengthXY = 100
  await nextTick()
  expect(viewerMocks.setField).toHaveBeenLastCalledWith('stress', 90)
  expect(host.querySelector('.ends')!.textContent).toBe('04590')
  expect(host.querySelector('.view-label.weak')!.textContent!.trim()).toBe(
    'SF ∞, material yields in tension',
  )
})

it('shows safety factor with a fixed range, SF labels and the weak-point label', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.result = stressResult(90)
  p.step = 4
  p.field = 'safetyFactor'
  p.bands = 3

  const host = document.createElement('div')
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  await nextTick()

  expect(viewerMocks.setField).toHaveBeenLastCalledWith('safetyFactor', 1.5)
  expect(host.querySelector('.legend b')!.textContent).toBe('Safety factor')
  expect(host.querySelector('.ends')!.textContent).toBe('∞210.67')
  const tickPositions = () =>
    Array.from(host.querySelectorAll<HTMLElement>('.ends span'), (tick) => tick.style.left)
  const positions = ['0%', '33.3333%', '66.6667%', '100%']
  expect(tickPositions()).toEqual(positions)
  const [label] = await showWeakLabels(host, 1)
  expect(label!.textContent!.trim()).toBe('SF 0.5, layers pull apart')

  p.bands = 0
  await nextTick()
  expect(tickPositions()).toEqual(positions)
})

it('floats one weak-point label per slider point with a line to its point', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.part = {
    name: 'part.stl',
    triangles: 1,
    size: [10, 0, 0],
    mesh: {
      positions: new Float32Array([0, 0, 0, 20, 0, 0]),
      vertexPositions: new Float32Array(),
    } as PartMesh,
    bytes: new Uint8Array(),
  }
  p.result = {
    ...stressResult(90),
    nodePositions: new Float32Array([0, 0, 0, 20, 0, 0, 40, 0, 0]),
    fi: new Float32Array([2, 1, 0.5]),
    cause: new Uint8Array([1, 1, 1]),
    detail: new Uint8Array([0, 0, 0]),
  }
  await nextTick()
  p.step = 4
  p.field = 'safetyFactor'
  const host = document.createElement('div')
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  await nextTick()

  expect(viewerMocks.setResultMarkers.mock.lastCall![0]).toHaveLength(1)
  expect(await showWeakLabels(host, 1)).toHaveLength(1)
  expect(host.querySelector('.marker-label')).toBeNull()

  p.weakPointCount = 3
  await nextTick()
  expect(viewerMocks.setResultMarkers.mock.lastCall![0]).toHaveLength(3)
  expect(viewerMocks.setResultMarkers.mock.lastCall![1]).toEqual([
    [0, 0, 0],
    [20, 0, 0],
    [40, 0, 0],
  ])
  const labels = await showWeakLabels(host, 3)
  expect(labels.map((label) => label.textContent!.trim())).toEqual(
    p.weakPoints.map(safetyMarkerLabel),
  )
  expect(labels.map((label) => label.classList.contains('behind'))).toEqual([false, true, true])
  const lines = [...host.querySelectorAll('.label-lines .weak line')]
  expect(lines.map((line) => line.getAttribute('x2'))).toEqual(['100', '150', '200'])

  p.field = 'deformation'
  await nextTick()
  expect(viewerMocks.setResultMarkers).toHaveBeenLastCalledWith([[0, 0, 0]], [])
})

it('shows the normalized phi legend only for an available buckling mode', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.part = {
    name: 'part.stl',
    triangles: 1,
    size: [20, 0, 0],
    mesh: {
      positions: new Float32Array([0, 0, 0, 20, 0, 0]),
      vertexPositions: new Float32Array(),
    } as PartMesh,
    bytes: new Uint8Array(),
  }
  p.result = {
    mesh: { positions: new Float32Array([0, 0, 0, 20, 0, 0]), indices: new Uint32Array() },
    fields: {
      displacement: new Float32Array(3),
      deformation: new Float32Array(1),
      stress: new Float32Array(1),
      plasticStrain: new Float32Array([0.05]),
    },
    nodePositions: new Float32Array(3),
    fi: new Float32Array(1),
    cause: new Uint8Array(1),
    detail: new Uint8Array(1),
    volumeDisplacement: new Float32Array(3),
    minSafetyFactorAt: [0, 0, 0],
    minSafetyFactorNode: 0,
    maxDeformationAt: [0, 0, 0],
    maxDeformationNode: 0,
    maxVonMises: 40,
    maxDeformation: 3,
    maxPlasticStrain: 0.24,
    loadFraction: 1,
    maxStrain: 0,
    openFaces: new Uint32Array(),
  } as Result
  p.step = 4
  p.buckling = {
    factors: new Float64Array([2, 4]),
    modes: new Float32Array([1, 0, 0, 3, 4, 0]),
  }
  p.bucklingMode = 1

  const host = document.createElement('div')
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  p.step = 4
  await nextTick()

  expect(viewerMocks.setModeShape).toHaveBeenLastCalledWith(p.buckling, 1, false)
  expect(host.querySelector('.legend b')!.textContent).toBe('Buckling mode |φ|')
  expect(host.querySelector('.ends')!.textContent).toBe('012')
  expect(host.querySelector('.legend')!.textContent).not.toMatch(/MPa|mm/)

  p.bucklingMode = 0
  await nextTick()
  expect(viewerMocks.setModeShape).toHaveBeenLastCalledWith(p.buckling, 0, false)

  p.buckling = null
  await nextTick()
  expect(viewerMocks.setModeShape).toHaveBeenLastCalledWith(null, 0, false)
  expect(p.bucklingMode).toBeNull()
  expect(host.querySelector('.legend b')!.textContent).toBe('Von Mises stress (MPa)')
  expect(host.querySelector('.ends')!.textContent).toBe('02040')

  p.field = 'deformation'
  await nextTick()
  expect(host.querySelector('.legend b')!.textContent).toBe('Deformation (mm)')
  expect(host.querySelector('.ends')!.textContent).toBe('01.53')

  p.field = 'plasticStrain'
  await nextTick()
  expect(host.querySelector('.legend b')!.textContent).toBe(
    'Plastic deformation (%), permanent shape not available',
  )
  expect(host.querySelector('.ends')!.textContent).toBe('01224')

  p.result = {
    ...p.result,
    fields: { ...p.result.fields!, permanentDisplacement: new Float32Array(3) },
  } as Result
  await nextTick()
  expect(host.querySelector('.legend b')!.textContent).toBe('Plastic deformation (%)')
})

it('highlights the hovered item before the open item and turns the camera to a shown item', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.step = 2
  p.loads = [
    {
      id: 7,
      kind: 'force',
      unit: 'N',
      vector: [0, 0, -10],
      target: { type: 'edge', ids: [3] },
      radius: 0.25,
    },
    {
      id: 8,
      kind: 'force',
      unit: 'N',
      vector: [0, 0, -20],
      target: { type: 'edge', ids: [3] },
      radius: 0.5,
    },
  ]
  p.openId = 7
  const host = document.createElement('div')
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  await nextTick()
  expect(viewerMocks.setHighlight).toHaveBeenLastCalledWith(
    [{ type: 'edge', id: 3, color: 'load' }],
    undefined,
    0.25,
    false,
  )

  p.hoverId = 8
  await nextTick()
  expect(viewerMocks.setHighlight).toHaveBeenLastCalledWith(
    [{ type: 'edge', id: 3, color: 'load' }],
    undefined,
    0.5,
    false,
  )

  p.hoverId = null
  p.openId = null
  await nextTick()
  expect(viewerMocks.setHighlight).toHaveBeenLastCalledWith([])

  window.dispatchEvent(new CustomEvent('show-item', { detail: 8 }))
  expect(viewerMocks.turnTo).toHaveBeenCalledWith({ type: 'edge', ids: [3] }, expect.any(Object))
})

function displacedResult(maximum: number): Result {
  return {
    mesh: { positions: new Float32Array([0, 0, 0, 20, 0, 0]), indices: new Uint32Array() },
    fields: {
      displacement: new Float32Array([0, 0, 0, maximum, 0, 0]),
      deformation: new Float32Array([0, maximum]),
      stress: new Float32Array(2),
    },
    nodePositions: new Float32Array([0, 0, 0, 20, 0, 0]),
    fi: new Float32Array(2),
    cause: new Uint8Array(2),
    detail: new Uint8Array(2),
    volumeDisplacement: new Float32Array([0, 0, 0, maximum, 0, 0]),
    minSafetyFactorAt: [0, 0, 0],
    minSafetyFactorNode: 0,
    maxDeformationAt: [20, 0, 0],
    maxDeformationNode: 1,
    maxVonMises: 40,
    maxDeformation: maximum,
    loadFraction: 1,
    maxStrain: 0,
    openFaces: new Uint32Array(),
  } as Result
}

it.each(['linear', 'largeRotation', 'largeStrain', 'plasticity'] as const)(
  'passes the selected scale directly to the viewer for a %s result',
  async (mode) => {
    const pinia = createPinia()
    setActivePinia(pinia)
    const p = useProjectStore()
    if (mode !== 'linear') p[mode] = true
    p.scale = 1
    p.field = 'deformation'
    p.result = displacedResult(2)
    p.step = 4

    const host = document.createElement('div')
    const app = createApp((await import('./ViewPort.vue')).default)
    apps.push(app)
    app.use(pinia)
    app.mount(host)
    await nextTick()

    expect(viewerMocks.setDeformation).toHaveBeenLastCalledWith(1)
    expect(viewerMocks.setResultMarkers.mock.lastCall![0]).toEqual([[22, 0, 0]])
    p.scale = 3
    await nextTick()
    expect(viewerMocks.setDeformation).toHaveBeenLastCalledWith(3)
    expect(viewerMocks.setResultMarkers.mock.lastCall![0]).toEqual([[26, 0, 0]])
  },
)

const forceLoad = (value: number): Load => ({
  id: 2,
  kind: 'force',
  target: { type: 'face', ids: [1] },
  unit: 'N',
  vector: [0, 0, value],
})

it('draws the reaction arrows and load chips of an outdated result with the solved loads and frame', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  const support: Support = { id: 1, kind: 'fixed', target: { type: 'face', ids: [0] } }
  p.part = {
    name: 'plate',
    triangles: 2,
    size: [2, 2, 0],
    bytes: new Uint8Array(),
    mesh: {
      positions: new Float32Array([0, 0, 0, 2, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 0, 0, 2, 0]),
      normals: new Float32Array(Array.from({ length: 6 }, () => [0, 0, 1]).flat()),
      indices: new Uint32Array([0, 1, 2, 3, 4, 5]),
      faceIds: new Uint32Array([0, 0, 0, 1, 1, 1]),
      edgePositions: new Float32Array(),
      edgeIds: new Uint32Array(),
      triangleFace: new Uint32Array([0, 1]),
      vertexPositions: new Float32Array(),
      faceCount: 2,
      edgeCount: 0,
    } as PartMesh,
  }
  p.supports = [support]
  p.loads = [forceLoad(10)]
  p.rotation = [0, -1, 0, 1, 0, 0, 0, 0, 1]
  p.result = {
    ...displacedResult(0),
    surfaceNodes: Uint32Array.of(0, 1),
    reactions: [{ id: 1, force: [5, 0, 0] }],
  }
  p.solvedSetup = JSON.stringify({
    part: { unit: 'mm' },
    orientation: { rotation: [1, 0, 0, 0, 1, 0, 0, 0, 1] },
    points: [],
    supports: [support],
    loads: [forceLoad(5)],
  })
  p.step = 4
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  const host = document.createElement('div')
  app.mount(host)
  await nextTick()
  expect(p.settingsChanged).toBe(true)
  const [, reaction, labels] = viewerMocks.setForces.mock.lastCall!
  expect(labels.map((label) => (label as { id: number }).id)).toEqual([1, 2])
  const radius = Math.hypot(2, 2) / 2
  expect(reaction[3]! - reaction[0]!).toBeCloseTo(0.4 * radius)
  expect(reaction[4]! - reaction[1]!).toBeCloseTo(0)

  const frames: FrameRequestCallback[] = []
  const frame = vi
    .spyOn(window, 'requestAnimationFrame')
    .mockImplementation((callback) => frames.push(callback))
  viewerMocks.onOverlay.mock.lastCall![0].onLabels!(
    [1, 2].map((id) => {
      const end = { x: 100 * id, y: 200, visible: true, hidden: false }
      return { id, ...end, ends: [end] }
    }),
    { x: 500, y: 400 },
  )
  while (frames.length) frames.shift()!(0)
  frame.mockRestore()
  await nextTick()
  const chips = [...host.querySelectorAll<HTMLElement>('.view-label.force')]
  expect(chips.map((chip) => [chip.className, chip.textContent!.trim(), chip.dataset.tip])).toEqual(
    [
      ['view-label force fixed', '5 N', 'x: 5 N, y: 0 N, z: 0 N'],
      ['view-label force load', '5 N', 'x: 0 N, y: 0 N, z: 5 N'],
    ],
  )
})

it('warps a new result with a changed displacement at the same scale', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.scale = 20
  p.field = 'deformation'
  p.slice.on = true
  p.result = displacedResult(1)
  p.step = 4
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(document.createElement('div'))
  await nextTick()
  expect(viewerMocks.setDeformation).toHaveBeenLastCalledWith(20)
  expect(viewerMocks.setResultMarkers.mock.lastCall![0]).toEqual([[40, 0, 0]])

  const next = displacedResult(2)
  p.result = next
  await nextTick()
  expect(p.scale).toBe(20)
  expect(toRaw(viewerMocks.setResult.mock.lastCall![0])).toBe(next.fields)
  expect(viewerMocks.setDeformation).toHaveBeenLastCalledWith(20)
  expect(toRaw(viewerMocks.setSlice.mock.lastCall![1])).toBe(next)
  expect(viewerMocks.setResultMarkers.mock.lastCall![0]).toEqual([[60, 0, 0]])
})

it('applies the viewer bottom inset to the canvas and overlays', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.part = {
    name: 'part.stl',
    triangles: 1,
    size: [20, 0, 0],
    mesh: {
      positions: new Float32Array([0, 0, 0, 20, 0, 0]),
      vertexPositions: new Float32Array(),
    } as PartMesh,
    bytes: new Uint8Array(),
  }
  viewerMocks.onOverlay.mockImplementation((options) => options.onOverlay?.({ box: [], gizmo: [] }))
  const host = document.createElement('div')
  host.style.setProperty('--viewer-bottom-inset', '88px')
  const style = document.head.appendChild(document.createElement('style'))
  style.textContent = [viewPortSource, gizmoSource]
    .map((source) => source.match(/<style scoped>([\s\S]*?)<\/style>/)![1]!)
    .join('\n')
  styles.push(style)
  document.body.append(host)
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  host.querySelector<HTMLElement>('.vp')!.style.height = '932px'
  await nextTick()

  for (const selector of ['canvas', '.bbox'])
    expect(getComputedStyle(host.querySelector(selector)!).height).toBe('calc(100% - 88px)')
  expect(getComputedStyle(host.querySelector('.gizmo')!).bottom).toBe('96px')

  p.result = {
    mesh: { positions: new Float32Array([0, 0, 0, 20, 0, 0]), indices: new Uint32Array() },
    fields: {
      displacement: new Float32Array(6),
      deformation: new Float32Array(2),
      stress: new Float32Array(2),
    },
    nodePositions: new Float32Array(6),
    fi: new Float32Array(2),
    cause: new Uint8Array(2),
    detail: new Uint8Array(2),
    volumeDisplacement: new Float32Array(6),
    minSafetyFactorAt: [0, 0, 0],
    minSafetyFactorNode: 0,
    maxDeformationAt: [0, 0, 0],
    maxDeformationNode: 0,
    maxVonMises: 40,
    maxDeformation: 3,
    loadFraction: 1,
    maxStrain: 0,
    maxPlasticStrain: 0,
    openFaces: new Uint32Array(),
  } as Result
  p.step = 4
  await nextTick()
  expect(getComputedStyle(host.querySelector('.legends')!).bottom).toBe('104px')
})

it('places the pick dialog beside the click and draws the leader to the anchor', async () => {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.step = 2
  const host = document.createElement('div')
  document.body.append(host)
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  const root = host.querySelector<HTMLElement>('.vp')!
  Object.defineProperties(root, { clientWidth: { value: 1000 }, clientHeight: { value: 800 } })
  const options = viewerMocks.onOverlay.mock.calls[0]![0]

  p.select({ type: 'face', id: 0 }, false, { point: [1, 2, 3], screen: [700, 400] })
  await nextTick()
  const dialog = host.querySelector<HTMLElement>('[role="dialog"]')!
  expect(dialog.style.getPropertyValue('--x')).toBe('16px')
  expect(dialog.style.getPropertyValue('--y')).toBe('280px')
  expect(root.classList).toContain('sheet')
  expect(viewerMocks.setAnchor).toHaveBeenLastCalledWith([1, 2, 3], { type: 'face', ids: [0] }, 0)
  expect(host.querySelector('.leader')).toBeNull()

  options.onAnchorMove!([{ x: 800, y: 300, visible: false }])
  await nextTick()
  const line = host.querySelector('.leader line')!
  expect(['x1', 'y1', 'x2', 'y2', 'opacity'].map((key) => line.getAttribute(key))).toEqual([
    '312',
    '302',
    '800',
    '300',
    '0.45',
  ])
  expect(host.querySelectorAll('.leader line')).toHaveLength(1)

  options.onAnchorMove!([
    { x: 800, y: 300, visible: true },
    { x: 100, y: 500, visible: false },
    { x: 600, y: 200, visible: true },
  ])
  await nextTick()
  const ends = (selector: string) =>
    [...host.querySelectorAll(selector)].map((element) =>
      ['x1', 'y1', 'x2', 'y2', 'cx', 'cy'].flatMap((key) => element.getAttribute(key) ?? []),
    )
  expect(ends('.leader line')).toEqual([
    ['312', '302', '800', '300'],
    ['16', '302', '100', '500'],
    ['312', '302', '600', '200'],
  ])
  expect(ends('.leader circle')).toEqual([
    ['800', '300'],
    ['100', '500'],
    ['600', '200'],
  ])

  p.closePick()
  await nextTick()
  expect(host.querySelector('[role="dialog"]')).toBeNull()
  expect(host.querySelector('.leader')).toBeNull()
  expect(viewerMocks.setAnchor).toHaveBeenLastCalledWith(null, undefined, undefined)
})

it('shows a value label for each item with a leader line and opens its dialog on click', async () => {
  const frames: FrameRequestCallback[] = []
  const frame = vi
    .spyOn(window, 'requestAnimationFrame')
    .mockImplementation((callback) => frames.push(callback))
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.step = 2
  p.supports = [{ id: 1, kind: 'fixed', target: { type: 'face', ids: [0] } }]
  p.loads = [
    { id: 2, kind: 'force', unit: 'N', vector: [0, 0, -200], target: { type: 'face', ids: [1] } },
  ]
  const host = document.createElement('div')
  document.body.append(host)
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  const canvas = host.querySelector('canvas')!
  Object.defineProperties(canvas, { clientWidth: { value: 1000 }, clientHeight: { value: 800 } })
  const options = viewerMocks.onOverlay.mock.calls[0]![0]

  options.onLabels!(
    [
      {
        id: 1,
        x: 300,
        y: 500,
        visible: true,
        hidden: true,
        ends: [{ x: 300, y: 500, visible: true, hidden: true }],
      },
      {
        id: 2,
        x: 700,
        y: 300,
        visible: true,
        hidden: false,
        ends: [
          { x: 650, y: 280, visible: true, hidden: false },
          { x: 750, y: 320, visible: true, hidden: true },
        ],
      },
    ],
    { x: 500, y: 400 },
  )
  while (frames.length) frames.shift()!(0)
  await nextTick()
  const labels = [...host.querySelectorAll<HTMLButtonElement>('.view-label')]
  expect(labels.map((label) => label.textContent!.trim())).toEqual(['Fixed', '200 N'])
  expect(labels.every((label) => label.querySelector('svg'))).toBe(true)
  expect(labels[0]!.classList).toContain('behind')
  expect(labels[1]!.classList).not.toContain('behind')
  expect(parseFloat(labels[0]!.style.left)).toBeLessThan(300)
  expect(parseFloat(labels[1]!.style.left)).toBeGreaterThan(700)
  expect(host.querySelectorAll('.label-lines .fixed line')).toHaveLength(1)
  const lines = [...host.querySelectorAll('.label-lines .load line')]
  expect(lines.map((line) => [line.getAttribute('x2'), line.getAttribute('y2')])).toEqual([
    ['650', '280'],
    ['750', '320'],
  ])
  expect(lines.map((line) => line.classList.contains('behind'))).toEqual([false, true])
  expect(new Set(lines.map((line) => line.getAttribute('x1'))).size).toBe(1)
  expect(host.querySelectorAll('.label-lines .load circle')).toHaveLength(2)

  labels[0]!.dispatchEvent(new MouseEvent('mouseenter'))
  await nextTick()
  expect(p.hoverId).toBe(1)
  expect(labels[0]!.classList).toContain('active')
  labels[0]!.dispatchEvent(new MouseEvent('mouseleave'))
  await nextTick()
  expect(p.hoverId).toBeNull()
  expect(labels[0]!.classList).not.toContain('active')

  labels[1]!.click()
  await nextTick()
  expect(p.openId).toBe(2)
  expect(host.querySelector('[role="dialog"]')).not.toBeNull()
  expect(host.querySelector('.view-label.active')!.textContent!.trim()).toBe('200 N')
  frame.mockRestore()
})

it('lays out the free-body badge with the labels, shows the motion and marks failed items', async () => {
  const frames: FrameRequestCallback[] = []
  const frame = vi
    .spyOn(window, 'requestAnimationFrame')
    .mockImplementation((callback) => frames.push(callback))
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  p.step = 2
  p.supports = [{ id: 1, kind: 'rests', target: { type: 'face', ids: [0] } }]
  const freeMode = { vector: [1, 0, 0, 0, 0, 0], center: [1, 2, 3] }
  Object.defineProperties(p, {
    freeMode: { configurable: true, value: freeMode },
    itemErrors: { configurable: true, value: new Map([[1, 'Resting support: Select one face.']]) },
  })
  const host = document.createElement('div')
  document.body.append(host)
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(host)
  const canvas = host.querySelector('canvas')!
  Object.defineProperties(canvas, { clientWidth: { value: 1000 }, clientHeight: { value: 800 } })
  viewerMocks.onOverlay.mock.calls[0]![0].onLabels!(
    [
      {
        id: 1,
        x: 500,
        y: 600,
        visible: true,
        hidden: false,
        ends: [{ x: 500, y: 600, visible: true, hidden: false }],
      },
    ],
    { x: 500, y: 400 },
  )
  while (frames.length) frames.shift()!(0)
  await nextTick()

  const badge = host.querySelector<HTMLElement>('.badge')!
  expect(badge.textContent).toContain(p.supportChecks[2]!.text)
  expect(host.querySelectorAll('.label-lines .error')).toHaveLength(2)
  expect(parseFloat(badge.style.top)).toBeLessThan(400)
  badge.querySelector('button')!.click()
  expect(viewerMocks.showMotion).toHaveBeenCalledWith(freeMode.vector, freeMode.center)

  const label = host.querySelector<HTMLElement>('.view-label')!
  expect(label.classList).toContain('error')
  expect(label.textContent!.trim()).toBe('! Resting')
  expect(label.dataset.tip).toBe('Resting support: Select one face.')
  frame.mockRestore()
})

function volumeMesh(triangles: number) {
  return {
    positions: new Float32Array(3),
    indices: new Uint32Array(3 * triangles),
  } as GeneratedMesh
}

async function mountViewPort(setup: (p: ReturnType<typeof useProjectStore>) => void) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const p = useProjectStore()
  setup(p)
  const app = createApp((await import('./ViewPort.vue')).default)
  apps.push(app)
  app.use(pinia)
  app.mount(document.body.appendChild(document.createElement('div')))
  await nextTick()
  return p
}

it('shades the original part in steps 0 to 2 and the tets in step 3', async () => {
  const mesh = volumeMesh(1)
  const p = await mountViewPort((project) => (project.volumeMesh = mesh))
  for (const step of [0, 1, 2, 3, 2, 1, 0, 3]) {
    p.step = step
    await nextTick()
    expect(viewerMocks.setVolumeMesh).toHaveBeenLastCalledWith(step === 3 ? mesh : null)
  }
})

it('shows the infill edges in the part frame, also after a print direction change', async () => {
  const p = await mountViewPort(() => {})
  expect(viewerMocks.setInfillEdges).toHaveBeenLastCalledWith(new Float32Array())
  const edges = new Float32Array([0.5, 0.2, 0, 1.5, 0.2, 0])
  p.infillEdges = edges
  await nextTick()
  expect(viewerMocks.setInfillEdges).toHaveBeenLastCalledWith(edges)
  const calls = viewerMocks.setInfillEdges.mock.calls.length
  p.printRotation = [0, 1, 0, -1, 0, 0, 0, 0, 1]
  await nextTick()
  expect(viewerMocks.setInfillEdges).toHaveBeenCalledTimes(calls)
  p.infillEdges = new Float32Array()
  await nextTick()
  expect(viewerMocks.setInfillEdges).toHaveBeenLastCalledWith(new Float32Array())
})

it('shows the upload spinner on the step only for a large mesh and uploads the newest mesh', async () => {
  const frames: FrameRequestCallback[] = []
  vi.spyOn(window, 'requestAnimationFrame').mockImplementation((callback) => frames.push(callback))
  const flush = async () => {
    while (frames.length) frames.shift()!(0)
    await nextTick()
  }
  const { MESH_UPLOAD_SPINNER_TRIANGLES } = await import('@/viewer/viewer')
  const small = volumeMesh(1)
  const large = volumeMesh(MESH_UPLOAD_SPINNER_TRIANGLES + 1)
  const result = { ...stressResult(10), mesh: volumeMesh(MESH_UPLOAD_SPINNER_TRIANGLES + 1) }
  const p = await mountViewPort((project) => {
    project.volumeMesh = small
    project.step = 2
  })

  p.step = 3
  await nextTick()
  expect(p.uploadingMesh).toBe(false)
  expect(viewerMocks.setVolumeMesh).toHaveBeenLastCalledWith(small)

  p.step = 2
  p.volumeMesh = large
  await nextTick()
  p.step = 3
  await nextTick()
  expect(p.uploadingMesh).toBe(true)
  expect(viewerMocks.setVolumeMesh).not.toHaveBeenCalledWith(large)
  await flush()
  expect(viewerMocks.setVolumeMesh).toHaveBeenLastCalledWith(large)
  expect(p.uploadingMesh).toBe(false)

  p.result = result
  p.step = 2
  await nextTick()
  p.step = 3
  await nextTick()
  p.step = 4
  await nextTick()
  expect(p.uploadingMesh).toBe(true)
  await flush()
  expect(viewerMocks.setVolumeMesh).toHaveBeenLastCalledWith(result.mesh)
  expect(
    viewerMocks.setVolumeMesh.mock.calls.filter(([mesh]) => toRaw(mesh) === large),
  ).toHaveLength(1)
  expect(p.uploadingMesh).toBe(false)

  p.step = 3
  await nextTick()
  p.step = 2
  await nextTick()
  expect(p.uploadingMesh).toBe(false)
  await flush()
  expect(viewerMocks.setVolumeMesh).toHaveBeenLastCalledWith(null)
  expect(
    viewerMocks.setVolumeMesh.mock.calls.filter(([mesh]) => toRaw(mesh) === large),
  ).toHaveLength(1)
  expect(p.uploadingMesh).toBe(false)
})

function smallPart(p: ReturnType<typeof useProjectStore>) {
  p.part = {
    name: 'part.stl',
    triangles: 1,
    size: [1, 1, 1],
    mesh: {
      positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 1]),
      vertexPositions: new Float32Array(),
    } as PartMesh,
    bytes: new Uint8Array(),
  }
  p.step = 0
}

it('highlights the faces below the slider size and picks faces only when Simplify is open and the slider is hidden', async () => {
  const p = await mountViewPort(smallPart)
  expect(viewerMocks.setPicking).toHaveBeenLastCalledWith(false, true)
  p.simplifyOpen = true
  await nextTick()
  expect(viewerMocks.setPicking).toHaveBeenLastCalledWith(true, true)

  p.faceSizes = new Float64Array([0.01, 1, 0.2, 0.5])
  p.showSmallFaces = true
  p.smallFacesT = 0.5
  await nextTick()
  expect(viewerMocks.setPicking).toHaveBeenLastCalledWith(false, true)
  expect(viewerMocks.setHighlight).toHaveBeenLastCalledWith([
    { type: 'face', id: 0 },
    { type: 'face', id: 2 },
  ])
  p.smallFacesT = 0.1
  await nextTick()
  expect(viewerMocks.setHighlight).toHaveBeenLastCalledWith([{ type: 'face', id: 0 }])

  p.showSmallFaces = false
  await nextTick()
  expect(viewerMocks.setHighlight).toHaveBeenLastCalledWith([])
  expect(viewerMocks.setPicking).toHaveBeenLastCalledWith(true, true)
})

it('deletes all the faces selected in the Part step in one deletion from the panel', async () => {
  const p = await mountViewPort(smallPart)
  const deleteFaces = vi.spyOn(p, 'deleteFaces').mockResolvedValue(undefined)
  p.select({ type: 'face', id: 2 }, false, { point: [1, 2, 3], screen: [100, 100] })
  p.select({ type: 'face', id: 4 }, true, { point: [4, 5, 6], screen: [200, 200] })
  await nextTick()
  const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!
  expect(viewerMocks.setAnchor).toHaveBeenLastCalledWith(
    [4, 5, 6],
    { type: 'face', ids: [2, 4] },
    4,
  )
  const remove = [...dialog.querySelectorAll('button')].find(
    (b) => b.textContent?.trim() === 'Delete',
  )!
  remove.click()
  expect(deleteFaces).toHaveBeenCalledExactlyOnceWith([2, 4])
})

const legend = () => document.querySelector('.legend')

it('shows the element and print types of the Solve slice with their counts, and the aspect ratio ramp', async () => {
  const flat = [0, 0, 0, 1, 0, 0, 0, 1, 0, 0.3, 0.3, 0.01]
  const mesh = {
    positions: new Float32Array(flat),
    indices: new Uint32Array(),
    nodes: new Float64Array([...flat, ...Array.from({ length: 18 }, () => 0)]),
    tets: Uint32Array.from({ length: 10 }, (_, node) => node),
    prisms: Uint32Array.from({ length: 15 }, (_, node) => node + 10),
    pyramids: new Uint32Array(),
    rawCells: new Uint8Array([0]),
    boundaryTriangles: new Uint32Array(),
    tetCount: 12345,
    prismCount: 1,
    pyramidCount: 0,
  } as unknown as GeneratedMesh
  const p = await mountViewPort((project) => {
    project.volumeMesh = mesh
    project.step = 3
  })
  expect(legend()).toBeNull()

  p.slice.on = true
  await nextTick()
  expect(toRaw(viewerMocks.setSlice.mock.lastCall![3])).toBe(mesh)
  expect(legend()!.querySelector('b')!.textContent).toBe('Element type')
  expect(Array.from(legend()!.querySelectorAll('.type'), (row) => row.textContent)).toEqual([
    'Tetrahedron12 345',
    'Prism1',
  ])

  p.slice.colorBy = 'print'
  await nextTick()
  expect(legend()!.querySelector('b')!.textContent).toBe('Print type')
  expect(Array.from(legend()!.querySelectorAll('.type'), (row) => row.textContent)).toEqual([
    'Infill1',
    'Wall12 345',
  ])

  p.slice.colorBy = 'aspect'
  await nextTick()
  expect(legend()!.querySelector('b')!.textContent).toBe('Aspect ratio')
  expect(legend()!.querySelector('.ends')!.textContent).toBe('1≥ 10')
  expect(legend()!.querySelector('.type')!.textContent!.trim()).toBe('Prism, pyramid (not rated)')
})
