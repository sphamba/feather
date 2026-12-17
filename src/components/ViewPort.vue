<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import { partToUsage, usageBounds, type Vector3 } from '@/orientation'
import {
  fmt,
  LAYER_HEIGHT,
  UNITS,
  useProjectStore,
  valueText,
  verdictClass,
  type Load,
  type Support,
} from '@/stores/project'
import type { studySetup } from '@/stores/use-studies'
import {
  ASPECT_RATIO_MAX,
  ELEMENT_COLORS,
  ELEMENT_NAMES,
  meshSliceData,
  PRINT_NAMES,
} from '@/viewer/slice'
import { layoutLabels, type LabelState, type Rect } from '@/viewer/labels'
import { loadArrows, loadResultant, reactionArrows } from '@/viewer/symbols'
import type { ViewerOverlay } from '@/viewer/overlay'
import { sizeCircle } from '@/viewer/size-circle'
import {
  deformedResultPoint,
  historyMaxima,
  resultGradient,
  safetyMarkerLabel,
  stressScaleTops,
  type Result,
  type ResultField,
} from '@/viewer/result'
import {
  highlightCenter,
  MARKER_LABEL,
  MESH_UPLOAD_SPINNER_TRIANGLES,
  normalizedMode,
  Viewer,
  type LabelAnchor,
} from '@/viewer/viewer'
import AxesGizmo from './AxesGizmo.vue'
import KindIcon from './KindIcon.vue'
import PickDialog from './PickDialog.vue'

/** With manualSymbols, the parent sets the supports and loads of the view. */
const { manualSymbols = false } = defineProps<{ manualSymbols?: boolean }>()
const p = useProjectStore()
const over = ref(false)
const canvas = useTemplateRef('canvas')
const thumb = useTemplateRef('thumb')
const root = useTemplateRef('root')
let viewer: Viewer | undefined
let thumbViewer: Viewer | undefined
const panelAnchors = ref<{ x: number; y: number; visible: boolean }[]>([])
const PANEL_WIDTH = 296
const panel = computed(() => {
  const screen = p.pick?.screen
  const width = root.value?.clientWidth ?? 0
  const height = root.value?.clientHeight ?? 0
  const x = screen && screen[0] > width / 2 ? 0 : width
  const y = screen ? screen[1] - 120 : 16
  return {
    x: Math.max(16, Math.min(x, width - PANEL_WIDTH - 16)),
    y: Math.max(16, Math.min(y, height - 380)),
  }
})
const leaders = computed(() => {
  if (!p.pick) return []
  const { x, y } = panel.value
  return panelAnchors.value.map((end) => ({
    x: end.x > x + PANEL_WIDTH / 2 ? x + PANEL_WIDTH : x,
    y: y + 22,
    end,
  }))
})
const dialog = useTemplateRef('dialog')
const legendBox = useTemplateRef('legends')
const BADGE = -1
/** In the open Optimize subsection, the part shows with its features and without the result, as in the Supports step. */
const frozenView = computed(() => p.step === 4 && p.optimizeOpen)
const picking = computed(
  () =>
    [
      p.step === 2 || (p.step === 0 && p.simplifyOpen && !p.showSmallFaces) || frozenView.value,
      p.step === 0 || !!p.pick?.sideB,
    ] as const,
)
const badgeShown = computed(() => p.step === 2 && !!p.freeMode)
const labelEls = new Map<number, HTMLElement>()
let labelAnchors: LabelAnchor[] = []
let labelCenter: { x: number; y: number } | null = null
let labelStates = new Map<number, LabelState>()
let labelFrame = 0
const labels = ref<
  { id: number; x: number; y: number; w: number; h: number; anchor: LabelAnchor }[]
>([])
const items = computed(() => new Map([...p.supports, ...p.loads].map((item) => [item.id, item])))

function iconKind(item: Support | Load) {
  return item.kind === 'displacement' ? item.kind : 'unit' in item ? 'load' : item.kind
}

function labelKind(item: Support | Load) {
  if (item.kind === 'displacement') return item.kind
  return 'unit' in item ? 'load' : item.kind === 'fixed' ? 'fixed' : 'resting'
}

function labelText(id: number) {
  const chip = forces.value?.chips.get(id)
  if (chip) return chip.text
  const item = items.value.get(id)
  const point = p.weakPoints[MARKER_LABEL - id]
  return item ? valueText(item) : point ? safetyMarkerLabel(point) : ''
}

function lineKind(id: number) {
  const chip = forces.value?.chips.get(id)
  if (chip) return chip.kind
  const item = items.value.get(id)
  return id === BADGE || p.itemErrors.has(id) ? 'error' : item ? labelKind(item) : 'weak'
}

const labelRef = (id: number) => (element: unknown) =>
  element ? labelEls.set(id, element as HTMLElement) : labelEls.delete(id)

function labelEdge({ x, y, w, h, anchor: at }: (typeof labels.value)[number]) {
  return {
    x: Math.max(x - w / 2, Math.min(x + w / 2, at.x)),
    y: Math.max(y - h / 2, Math.min(y + h / 2, at.y)),
  }
}

function layout() {
  labelFrame = 0
  const view = canvas.value
  const box = root.value?.getBoundingClientRect()
  if (!view || !box) return
  const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches
  const obstacles: Rect[] = []
  for (const element of [dialog.value?.$el as HTMLElement | undefined, legendBox.value]) {
    const rect = element?.getBoundingClientRect()
    if (rect)
      obstacles.push({
        x: rect.left - box.left,
        y: rect.top - box.top,
        w: rect.width,
        h: rect.height,
      })
  }
  const center = labelCenter ?? { x: view.clientWidth / 2, y: view.clientHeight / 2 }
  const badgeEnd = { ...center, visible: true, hidden: false }
  const anchors =
    badgeShown.value && labelCenter
      ? [...labelAnchors, { id: BADGE, ...badgeEnd, ends: [badgeEnd] }]
      : labelAnchors
  const inputs = anchors.map((at) => {
    const element = labelEls.get(at.id)
    return {
      anchor: at,
      w: element?.offsetWidth || (at.id === BADGE ? 240 : 7 * labelText(at.id).length + 34),
      h: element?.offsetHeight || (at.id === BADGE ? 64 : 22),
      state: labelStates.get(at.id),
    }
  })
  const bounds = { w: view.clientWidth, h: view.clientHeight }
  const { states, moving } = layoutLabels(inputs, obstacles, bounds, center, reduce ? 30 : 1)
  labelStates = new Map(states.map((state, i) => [anchors[i]!.id, state]))
  labels.value = states.map(({ x, y }, i) => ({ x, y, ...inputs[i]!, id: anchors[i]!.id }))
  if (moving && !reduce) kickLabels()
}

const itemLabels = computed(() =>
  labels.value.filter((label) => items.value.has(label.id) && !forces.value?.chips.has(label.id)),
)
const forceLabels = computed(() =>
  labels.value.flatMap((label) => {
    const chip = forces.value?.chips.get(label.id)
    return chip ? [{ ...label, ...chip }] : []
  }),
)
const weakLabels = computed(() =>
  labels.value.filter((label) => p.weakPoints[MARKER_LABEL - label.id]),
)
const badge = computed(() =>
  badgeShown.value ? labels.value.find((label) => label.id === BADGE) : undefined,
)

function showMotion() {
  if (p.freeMode) viewer?.showMotion(p.freeMode.vector, p.freeMode.center)
}

function kickLabels() {
  labelFrame ||= requestAnimationFrame(layout)
}
const overlay = ref<ViewerOverlay | null>(null)
const symmetryOutline = computed(() =>
  overlay.value && viewer && frozenView.value && p.symmetryPlane
    ? viewer
        .project(p.symmetryPlane.corners)
        .map(({ x, y }) => `${x},${y}`)
        .join(' ')
    : '',
)
const result = computed(() => p.result as Result | null)
const shown = computed(() => p.shownResult as Result | null)
/** The result of the slice. A history with values on the surface only keeps the result. */
const sliced = computed(() => (result.value?.history?.surface ? result.value : shown.value))
const meshAt = (step: number) =>
  step === 4 && result.value ? result.value.mesh : step === 3 ? p.volumeMesh : null
const displayedMesh = computed(() =>
  frozenView.value || p.optimizePreview ? null : meshAt(p.step),
)
const showEdges = computed(() => p.step !== 4 || p.showInitialShape || frozenView.value)
const field = computed(() => p.field as ResultField)
const linesAt = (step: number) =>
  step === 3 ? p.showMeshLines : step === 4 && p.showResultMeshLines
const meshLines = computed(() => linesAt(p.step))
const history = computed(() => result.value?.history)
const peaks = computed(() => (history.value ? historyMaxima(history.value) : null))
const top = computed(() => {
  const value = result.value
  return (
    peaks.value ?? {
      vonMises: value?.maxVonMises ?? 0,
      deformation: value?.maxDeformation ?? 0,
      plasticStrain: value?.maxPlasticStrain ?? 0,
    }
  )
})
const stressRegions = computed(() => {
  const value = result.value
  if (
    field.value !== 'stress' ||
    p.infill >= 100 ||
    !value?.wallStressUsage ||
    !value.coreStressUsage
  )
    return null
  const peak = peaks.value
  const wallStrength = p.strengthXY
  const infillStrength = wallStrength * p.coreStrength
  let wallUsage = 0
  let infillUsage = 0
  value.nodeRegions.forEach((region, node) => {
    if (region === 1)
      infillUsage = Math.max(
        infillUsage,
        peak ? peak.infill[node]! / infillStrength : value.coreStressUsage![node]!,
      )
    else
      wallUsage = Math.max(
        wallUsage,
        peak ? peak.wall[node]! / wallStrength : value.wallStressUsage![node]!,
      )
  })
  return {
    wallUsage,
    infillUsage,
    ...stressScaleTops(wallUsage, infillUsage, wallStrength, infillStrength),
  }
})
const maximum = computed(() => {
  if (field.value === 'safetyFactor') return 1.5
  if (field.value === 'stress')
    return stressRegions.value?.k ?? Math.min(top.value.vonMises, p.strengthXY)
  if (field.value === 'deformation') return top.value.deformation
  return top.value.plasticStrain
})
const shownMode = () =>
  p.modalMode !== null
    ? { data: p.modal, mode: p.modalMode, animate: p.modalPlaying }
    : { data: p.buckling, mode: p.bucklingMode, animate: false }
const modeMaximum = computed(() => {
  const { data, mode } = shownMode()
  const part = p.part
  if (!data || mode === null || !part) return null
  const [lo, hi] = usageBounds(part.mesh.positions, p.rotation)
  const diagonal = Math.hypot(...lo.map((value, axis) => hi[axis]! - value))
  return normalizedMode(data, mode, diagonal)?.max ?? null
})
const stressCapped = computed(
  () => modeMaximum.value === null && field.value === 'stress' && top.value.vonMises > p.strengthXY,
)
const legendMaximum = computed(
  () =>
    modeMaximum.value ?? (field.value === 'plasticStrain' ? 100 * maximum.value : maximum.value),
)
const legendLabel = computed(() =>
  modeMaximum.value !== null
    ? p.modalMode !== null
      ? 'Vibration mode |φ|'
      : 'Buckling mode |φ|'
    : field.value === 'stress'
      ? 'Von Mises stress (MPa)'
      : field.value === 'safetyFactor'
        ? 'Safety factor'
        : field.value === 'deformation'
          ? 'Deformation (mm)'
          : result.value?.fields?.permanentDisplacement || !p.plasticUnload
            ? 'Plastic deformation (%)'
            : 'Plastic deformation (%), permanent shape not available',
)
const legends = computed(() => {
  const regions = stressRegions.value
  if (regions && modeMaximum.value === null)
    return [
      {
        label: 'Von Mises stress walls (MPa)',
        maximum: regions.wall,
        capped: regions.wallUsage > 1,
      },
      ...(p.step === 4 && p.slice.on
        ? [
            {
              label: 'Von Mises stress infill (MPa)',
              maximum: regions.infill,
              capped: regions.infillUsage > 1,
            },
          ]
        : []),
    ]
  return [{ label: legendLabel.value, maximum: legendMaximum.value, capped: stressCapped.value }]
})
const ramp = computed(() => resultGradient(field.value, p.bands))
const elementTypes = computed(() => {
  const mesh = p.volumeMesh
  return mesh
    ? [mesh.tetCount, mesh.prismCount, mesh.pyramidCount]
        .map((count, type) => ({ name: ELEMENT_NAMES[type]!, color: ELEMENT_COLORS[type]!, count }))
        .filter((type) => type.count > 0)
    : []
})
const printTypes = computed(() => {
  const mesh = p.volumeMesh
  if (!mesh) return []
  const infill = mesh.rawCells.filter((raw) => raw === 0).length
  const total = mesh.tetCount + mesh.prismCount + mesh.pyramidCount
  return [infill, total - infill]
    .map((count, type) => ({ name: PRINT_NAMES[type]!, color: ELEMENT_COLORS[type]!, count }))
    .filter((type) => type.count > 0)
})
const aspectRamp = computed(() => resultGradient('stress', p.bands))
const aspectCapped = computed(
  () =>
    !!p.volumeMesh &&
    meshSliceData(p.volumeMesh).aspectRatios.some((ratio) => !(ratio <= ASPECT_RATIO_MAX)),
)
const currentDeformation = computed(() => (result.value?.fields ? p.scale : 0))

function resultPoint(value: Result, position: [number, number, number], node: number) {
  return deformedResultPoint(value, position, node, currentDeformation.value, field.value)
}

/** The surface node of `value` nearest to `point` and the squared distance to it. */
function nearestNode(value: Result, point: ArrayLike<number>) {
  let best = 0
  let distance = Infinity
  for (const node of value.surfaceNodes) {
    const d = [0, 1, 2].reduce(
      (sum, axis) => sum + (value.nodePositions[node * 3 + axis]! - point[axis]!) ** 2,
      0,
    )
    if (d < distance) [best, distance] = [node, d]
  }
  return [best, distance] as const
}

const forcesShown = computed(
  () =>
    p.step === 4 &&
    !frozenView.value &&
    p.showForces &&
    modeMaximum.value === null &&
    !!shown.value?.fields &&
    !!p.part,
)
/** The items, frame and mesh with picked points of the shown result: the solved settings when they changed. */
const forceSetup = computed(() => {
  const solved =
    p.settingsChanged && p.solvedSetup
      ? (JSON.parse(p.solvedSetup) as ReturnType<typeof studySetup>)
      : null
  const points = solved?.points ?? p.points
  const mesh = p.part!.mesh
  const rotation = solved?.orientation.rotation ?? p.rotation
  const [lo, hi] = usageBounds(mesh.positions, rotation)
  return {
    supports: solved?.supports ?? p.supports,
    loads: solved?.loads ?? p.loads,
    rotation,
    unit: solved?.part.unit ?? p.unit,
    mesh: {
      ...mesh,
      vertexPositions: Float32Array.from([...mesh.vertexPositions, ...points]),
    },
    radius: Math.hypot(...lo.map((value, axis) => hi[axis]! - value)) / 2,
  }
})
/** The load arrows and the node of each arrow end on the surface. */
const loadLines = computed(() => {
  const value = result.value
  if (!forcesShown.value || !value) return null
  const { loads, mesh, rotation, unit, radius } = forceSetup.value
  const lines = loadArrows(loads, mesh, rotation, unit, radius)
  const nodes = Array.from({ length: lines.length / 6 }, (_, k) => {
    const [tail, head] = [0, 3].map((end) => nearestNode(value, lines.subarray(6 * k + end)))
    return tail![1] <= head![1] ? tail![0] : head![0]
  })
  return { lines, nodes }
})
/** The load and reaction arrows of the shown result, moved by the shown displacement, and a chip for each reaction and load. */
const forces = computed(() => {
  const value = shown.value
  if (!forcesShown.value || !value || !loadLines.value) return null
  const move = (points: ArrayLike<number>, node: number) =>
    Array.from({ length: points.length / 3 }, (_, k) =>
      resultPoint(value, Array.from(points).slice(3 * k, 3 * k + 3) as Vector3, node),
    ).flat()
  const { lines, nodes } = loadLines.value
  const loads = new Float32Array(
    nodes.flatMap((node, k) => move(lines.subarray(6 * k, 6 * k + 6), node)),
  )
  const { supports, loads: solvedLoads, mesh, rotation, unit, radius } = forceSetup.value
  const arrows = reactionArrows(
    value.reactions ?? [],
    [...supports, ...solvedLoads],
    mesh,
    rotation,
    unit,
    radius,
  ).map((arrow) => ({ ...arrow, line: move(arrow.line, nearestNode(value, arrow.point)[0]) }))
  const loadChips = solvedLoads.flatMap((load) => {
    if (load.kind === 'displacement') return []
    const { type, ids } = load.target
    const center = highlightCenter(
      mesh,
      ids.map((id) => ({ type, id })),
    )
    if (!center) return []
    const [node] = nearestNode(value, center)
    const point = Array.from(value.nodePositions.subarray(3 * node, 3 * node + 3))
    const force = partToUsage(loadResultant(load, mesh, rotation, unit), rotation)
    return [{ id: load.id, point, force, kind: 'load' }]
  })
  const chips = [...arrows.map((arrow) => ({ ...arrow, kind: 'fixed' })), ...loadChips]
  return {
    loads,
    reactions: new Float32Array(arrows.flatMap(({ line }) => line)),
    labels: chips.map(({ id, point }) => ({
      id,
      point: move(point, nearestNode(value, point)[0]),
      at: point,
    })),
    chips: new Map(
      chips.map(({ id, force, kind }) => [
        id,
        {
          text: `${fmt(Math.hypot(...force))} N`,
          tip: force.map((part, axis) => `${'xyz'[axis]}: ${fmt(part)} N`).join(', '),
          kind,
        },
      ]),
    ),
  }
})

function updateForces() {
  const value = forces.value
  viewer?.setForces(
    value?.loads ?? new Float32Array(),
    value?.reactions ?? new Float32Array(),
    value?.labels ?? [],
  )
}

function showResults(v: Viewer, step: number) {
  const value = shown.value
  if (step !== 4 || !value?.fields || (v === viewer && frozenView.value)) {
    const mesh = step === 3 && v === viewer ? p.volumeMesh : null
    v.setResult(null)
    v.setDeformation(0)
    if (mesh) {
      v.setField('stress', 1)
      v.setBands(p.bands)
    }
    v.setSlice(mesh && p.slice, result.value, p.rotation, mesh)
    v.setResultMarkers([])
    return
  }
  v.setResult(value.fields)
  v.setField(field.value, maximum.value)
  v.setBands(p.bands)
  v.setDeformation(currentDeformation.value)
  v.setSlice(v === viewer ? p.slice : null, sliced.value, p.rotation)
  v.setResultMarkers(
    field.value === 'plasticStrain'
      ? []
      : field.value === 'deformation'
        ? [resultPoint(value, value.maxDeformationAt, value.maxDeformationNode)]
        : p.weakPoints.map((point) => resultPoint(value, point.at, point.node)),
    field.value === 'stress' || field.value === 'safetyFactor'
      ? p.weakPoints.map((point) => point.at)
      : [],
  )
}

function updateResults() {
  if (viewer) showResults(viewer, p.step)
}

function showWeakPoint() {
  const value = result.value
  if (value)
    viewer?.showWeakPoint(resultPoint(value, value.minSafetyFactorAt, value.minSafetyFactorNode))
}

let turned: unknown
p.$onAction(({ name, after }) => {
  if (name === 'turn') after(() => (turned = p.rotation))
})

function showSupportsAndLoads(v: Viewer | undefined, step: number, animate = false) {
  const show = !manualSymbols && (step === 2 || step === 3)
  v?.setSupportsAndLoads(show ? p.supports : [], show ? p.loads : [], p.rotation, p.unit, animate)
}

function updateSupportsAndLoads() {
  showSupportsAndLoads(viewer, p.step, turned === p.rotation)
  turned = undefined
}

function updateHighlight() {
  if (p.step === 0 && p.showSmallFaces)
    return viewer?.setHighlight(p.smallFaces.map((id) => ({ type: 'face' as const, id })))
  if (frozenView.value)
    return viewer?.setHighlight([
      ...p.lockedFeatures.map((feature) => ({ ...feature, color: 'support' as const })),
      ...p.frozen,
    ])
  const item = items.value.get(p.hoverId ?? p.openId ?? -1)
  if (!item) return viewer?.setHighlight([])
  const { type, ids } = item.target
  const color = 'unit' in item ? 'load' : 'support'
  const radius = 'radius' in item && type !== 'face' ? item.radius : undefined
  viewer?.setHighlight(
    ids.map((id) => ({ type, id, color })),
    undefined,
    radius && Number.isFinite(radius) ? radius : undefined,
    item.kind === 'rests' || item.kind === 'lift',
  )
}

function showItem(event: Event) {
  const item = items.value.get((event as CustomEvent<number>).detail)
  const w = canvas.value?.clientWidth ?? 0
  const h = canvas.value?.clientHeight ?? 0
  const { x } = panel.value
  const free = window.matchMedia('(max-width: 959.98px)').matches
    ? undefined
    : x > w / 2
      ? { x: 0, y: 0, w: x, h }
      : { x: x + PANEL_WIDTH, y: 0, w: w - x - PANEL_WIDTH, h }
  if (item) viewer?.turnTo(item.target, free)
}

function updateModeShape() {
  const { data, mode, animate } = shownMode()
  viewer?.setModeShape(mode === null ? null : data, mode ?? 0, animate)
}

function showLayers(v: Viewer | undefined, step: number) {
  v?.setLayers(step, p.printDirection, LAYER_HEIGHT / UNITS[p.unit])
}

function updateLayers() {
  showLayers(viewer, p.step)
}

/** Renders the last step of the study with the default camera in a 500 px square view. */
function thumbnail() {
  if (!p.part || !thumb.value) return ''
  const v = (thumbViewer ??= new Viewer(thumb.value, () => {}))
  const step = p.result ? 4 : p.volumeMesh ? 3 : 2
  v.setMesh(p.part.mesh)
  v.setPoints(p.points)
  v.setVolumeMesh(meshAt(step))
  v.setShowMeshLines(linesAt(step))
  v.setShowEdges(step !== 4 || p.showInitialShape)
  showSupportsAndLoads(v, step)
  showLayers(v, step)
  showResults(v, step)
  return v.snapshot()
}

onMounted(() => {
  viewer = new Viewer(canvas.value!, p.select, {
    onOverlay: (value) => (overlay.value = value),
    onAnchorMove: (value) => (panelAnchors.value = value),
    onLabels: (value, center) => {
      labelAnchors = value
      labelCenter = center
      kickLabels()
    },
  })
  if (p.part) viewer.setMesh(p.part.mesh)
  viewer.setInfillEdges(p.infillEdges)
  viewer.setPoints(p.points)
  viewer.setVolumeMesh(displayedMesh.value)
  viewer.setShowMeshLines(meshLines.value)
  viewer.setShowEdges(showEdges.value)
  viewer.setPicking(...picking.value)
  viewer.setSelection(p.selection)
  updateSupportsAndLoads()
  updateHighlight()
  updateResults()
  updateModeShape()
  updateLayers()
  updateForces()
  p.setThumbnailCapture(thumbnail)
  window.addEventListener('show-weak-point', showWeakPoint)
  window.addEventListener('show-item', showItem)
})
onBeforeUnmount(() => {
  upload++
  p.uploadingMesh = false
  p.setThumbnailCapture(() => '')
  window.removeEventListener('show-weak-point', showWeakPoint)
  window.removeEventListener('show-item', showItem)
  cancelAnimationFrame(labelFrame)
  viewer?.dispose()
  thumbViewer?.dispose()
})
watch(
  () => p.part?.mesh,
  (mesh) => mesh && viewer?.setMesh(mesh, p.simplifying),
  { flush: 'sync' },
)
watch(
  () => p.optimizePreview,
  (positions) => {
    if (positions) viewer?.setPreview(positions)
    else if (p.part) viewer?.setMesh(p.part.mesh, true)
  },
  { flush: 'sync' },
)
watch(
  () => p.infillEdges,
  (edges) => viewer?.setInfillEdges(edges),
)
watch(
  () => p.points,
  (points) => viewer?.setPoints(points),
  { flush: 'sync' },
)
watch(
  () => [p.pick, p.selection] as const,
  ([pick, selection]) =>
    viewer?.setAnchor(pick?.point ?? null, pick ? selection : undefined, pick?.pointId),
  { deep: true },
)
watch(() => p.pick, kickLabels, { deep: true, flush: 'post' })
watch(badgeShown, kickLabels, { flush: 'post' })
watch(
  () =>
    [
      p.hoverId,
      p.openId,
      items.value,
      p.step,
      p.showSmallFaces,
      p.smallFaces,
      p.optimizeOpen,
      p.frozen,
      p.lockedFeatures,
    ] as const,
  updateHighlight,
  { deep: true },
)
let upload = 0
watch(displayedMesh, async (mesh) => {
  const id = ++upload
  if (mesh && mesh.indices.length / 3 > MESH_UPLOAD_SPINNER_TRIANGLES) {
    p.uploadingMesh = true
    viewer?.setVolumeMesh(null)
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
    if (id !== upload) return
  }
  viewer?.setVolumeMesh(mesh)
  updateResults()
  p.uploadingMesh = false
})
watch(
  () => [p.buckling, p.bucklingMode, p.modal, p.modalMode, p.modalPlaying] as const,
  updateModeShape,
)
watch(() => [p.step, p.printDirection, p.lineWidth, p.unit] as const, updateLayers, {
  deep: true,
})
watch(
  () =>
    [
      p.step,
      frozenView.value,
      p.shownResult,
      p.weakPointCount,
      p.strengthXY,
      p.infill,
      p.field,
      p.bands,
      p.scale,
      p.largeRotation,
      p.largeStrain,
      p.arcLength,
      p.plasticity,
      p.volumeMesh,
      p.rotation,
      p.slice.on,
      p.slice.axis,
      p.slice.offset,
      p.slice.flip,
      p.slice.colorBy,
      p.slice.whole,
    ] as const,
  updateResults,
)
watch(forces, updateForces)
watch(meshLines, (show) => viewer?.setShowMeshLines(show))
watch(showEdges, (show) => viewer?.setShowEdges(show))
watch(sizeCircle, (mm) => viewer?.setSizeCircle(mm))
watch(
  () => p.step,
  () => p.select(null),
)
watch(picking, (value) => viewer?.setPicking(...value))
watch(() => [p.step, p.supports, p.loads, p.rotation, p.unit] as const, updateSupportsAndLoads, {
  deep: true,
})
watch(
  () => p.selection,
  (selection) => viewer?.setSelection(selection),
  { deep: true },
)

defineExpose({ viewer: () => viewer })

function drop(e: DragEvent) {
  over.value = false
  const file = e.dataTransfer?.files[0]
  if (file) p.importFile(file)
}
</script>

<template>
  <section
    ref="root"
    class="vp"
    :class="{ over, sheet: p.pick }"
    aria-label="3D view"
    @dragover.prevent="over = true"
    @dragleave="over = false"
    @drop.prevent="drop"
  >
    <canvas ref="canvas" aria-hidden="true" />
    <canvas ref="thumb" class="thumb" aria-hidden="true" />
    <svg v-if="p.step === 0 && p.part && overlay?.box" class="bbox" aria-hidden="true">
      <text
        v-for="(label, axis) in overlay.box"
        :key="`labels-${axis}`"
        :x="label.x"
        :y="label.y"
        :text-anchor="label.anchor"
        :opacity="label.opacity"
        dominant-baseline="middle"
      >
        {{ fmt(p.sizeMm![axis]! / UNITS[p.unit]) }} {{ p.unit }}
      </text>
    </svg>
    <svg v-if="symmetryOutline" class="bbox" aria-hidden="true">
      <polygon class="symmetry" :points="symmetryOutline" />
    </svg>
    <AxesGizmo v-if="overlay" :axes="overlay.gizmo" />
    <template v-if="labels.length">
      <svg class="label-lines" aria-hidden="true">
        <g v-for="label in labels" :key="label.id" :class="lineKind(label.id)">
          <template v-for="(end, index) in label.anchor.ends" :key="index">
            <line
              :class="{ behind: end.hidden }"
              :x1="labelEdge(label).x"
              :y1="labelEdge(label).y"
              :x2="end.x"
              :y2="end.y"
            />
            <circle :class="{ behind: end.hidden }" :cx="end.x" :cy="end.y" r="3" />
          </template>
        </g>
      </svg>
      <div class="labels" :inert="p.step !== 2 && p.step !== 4">
        <div
          v-if="badge"
          :ref="labelRef(BADGE)"
          class="badge"
          role="status"
          :style="{ left: `${badge.x}px`, top: `${badge.y}px` }"
        >
          <b><span class="bang" aria-hidden="true">!</span>{{ p.supportChecks[2]!.text }}</b>
          <button type="button" @click="showMotion">▶ Show the motion</button>
        </div>
        <button
          v-for="label in itemLabels"
          :key="label.id"
          :ref="labelRef(label.id)"
          type="button"
          class="view-label"
          :class="[
            labelKind(items.get(label.id)!),
            {
              error: p.itemErrors.has(label.id),
              behind: label.anchor.hidden,
              active: p.openId === label.id || p.hoverId === label.id,
            },
          ]"
          :style="{ left: `${label.x}px`, top: `${label.y}px` }"
          :data-tip="p.itemErrors.get(label.id)"
          @click="p.openItem(label.id)"
          @mouseenter="p.hoverId = label.id"
          @mouseleave="p.hoverId === label.id && (p.hoverId = null)"
        >
          <KindIcon :kind="iconKind(items.get(label.id)!)" />
          <template v-if="p.itemErrors.has(label.id)">!</template>
          {{ valueText(items.get(label.id)!) }}
        </button>
        <div
          v-for="label in forceLabels"
          :key="label.id"
          :ref="labelRef(label.id)"
          class="view-label force"
          :class="[label.kind, { behind: label.anchor.hidden }]"
          :style="{ left: `${label.x}px`, top: `${label.y}px` }"
          :data-tip="label.tip"
          data-tip-keys
        >
          {{ label.text }}
        </div>
        <div
          v-for="label in weakLabels"
          :key="label.id"
          :ref="labelRef(label.id)"
          class="view-label weak"
          :class="[
            verdictClass(p.weakPoints[MARKER_LABEL - label.id]!.safetyFactor),
            { behind: label.anchor.hidden },
          ]"
          :style="{ left: `${label.x}px`, top: `${label.y}px` }"
        >
          {{ labelText(label.id) }}
        </div>
      </div>
    </template>
    <svg v-if="leaders.length" class="leader" aria-hidden="true">
      <template v-for="(leader, index) in leaders" :key="index">
        <line
          :x1="leader.x"
          :y1="leader.y"
          :x2="leader.end.x"
          :y2="leader.end.y"
          :opacity="leader.end.visible ? 1 : 0.45"
        />
        <circle :cx="leader.end.x" :cy="leader.end.y" r="5" />
      </template>
    </svg>
    <PickDialog
      v-if="p.pick"
      ref="dialog"
      :style="{ '--x': `${panel.x}px`, '--y': `${panel.y}px` }"
    />
    <p v-if="!p.part && !p.loading" class="empty">Drop an STL or FEA file here</p>
    <div v-if="p.step === 4 && result && !frozenView" ref="legends" class="legends">
      <div v-for="legend in legends" :key="legend.label" class="legend">
        <b>{{ legend.label }}</b>
        <div class="ramp" :style="{ background: ramp }" />
        <div class="ends" :class="{ ticks: field === 'safetyFactor' }">
          <template v-if="field === 'safetyFactor'">
            <span style="left: 0%">∞</span><span style="left: 33.3333%">2</span
            ><span style="left: 66.6667%">1</span><span style="left: 100%">0.67</span>
          </template>
          <template v-else>
            <span>0</span><span v-if="!p.bands">{{ fmt(legend.maximum / 2) }}</span
            ><span>{{ legend.capped ? '≥ ' : '' }}{{ fmt(legend.maximum) }}</span>
          </template>
        </div>
      </div>
    </div>
    <div v-else-if="p.step === 3 && p.volumeMesh && p.slice.on" ref="legends" class="legends">
      <div v-if="p.slice.colorBy === 'aspect'" class="legend">
        <b>Aspect ratio</b>
        <div class="ramp" :style="{ background: aspectRamp }" />
        <div class="ends">
          <span>1</span><span>{{ aspectCapped ? '≥ ' : '' }}{{ ASPECT_RATIO_MAX }}</span>
        </div>
        <div v-if="p.volumeMesh.prismCount || p.volumeMesh.pyramidCount" class="type">
          <span class="swatch" :style="{ background: ELEMENT_COLORS[3] }" />Prism, pyramid (not
          rated)
        </div>
      </div>
      <div v-else class="legend">
        <b>{{ p.slice.colorBy === 'print' ? 'Print type' : 'Element type' }}</b>
        <div
          v-for="type in p.slice.colorBy === 'print' ? printTypes : elementTypes"
          :key="type.name"
          class="type"
        >
          <span class="swatch" :style="{ background: type.color }" />{{ type.name
          }}<span class="count">{{ fmt(type.count) }}</span>
        </div>
      </div>
    </div>
    <div v-if="p.loading" class="busy" role="status">
      <span class="spinner" /><span class="sr-only">Loading the file</span>
    </div>
  </section>
</template>

<style scoped>
.vp {
  position: relative;
  min-height: 320px;
  overflow: hidden;
  background-color: var(--paper);
  background-image: radial-gradient(#cfd6dd 1px, transparent 1px);
  background-size: 18px 18px;
}
.vp.over {
  outline: 3px dashed var(--filament);
  outline-offset: -12px;
}
canvas {
  position: absolute;
  inset: 0;
  width: 100%;
  height: calc(100% - var(--viewer-bottom-inset, 0px));
  touch-action: none;
}
.thumb {
  width: 500px;
  height: 500px;
  visibility: hidden;
  pointer-events: none;
}
.bbox {
  position: absolute;
  inset: 0;
  width: 100%;
  height: calc(100% - var(--viewer-bottom-inset, 0px));
  pointer-events: none;
}
.symmetry {
  fill: var(--filament);
  fill-opacity: 0.15;
  stroke: var(--filament);
  stroke-width: 1.5;
}
.bbox text {
  fill: var(--ink);
  font-size: 12px;
  paint-order: stroke;
  stroke: var(--paper);
  stroke-width: 3px;
}
.empty {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  color: var(--muted);
  font-size: 18px;
  pointer-events: none;
}
.leader {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
}
.leader line {
  stroke: var(--ink);
  stroke-width: 1.2;
  stroke-dasharray: 4 3;
}
.leader circle {
  fill: var(--ink);
  stroke: #fff;
  stroke-width: 2;
}
.label-lines {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
}
.label-lines g {
  --c: #2747d8;
}
.label-lines .fixed,
.view-label.fixed {
  --c: #157a52;
}
.label-lines .resting,
.view-label.resting {
  --c: #a87400;
}
.label-lines .displacement,
.view-label.displacement {
  --c: var(--displacement);
}
.label-lines .error,
.view-label.error {
  --c: var(--fail);
}
.label-lines .weak,
.view-label.weak {
  --c: var(--ink);
}
.label-lines line {
  stroke: var(--c);
  stroke-width: 1.2;
  stroke-dasharray: 4 3;
}
.label-lines circle {
  fill: var(--c);
  stroke: none;
}
.behind {
  opacity: 0.45;
}
@media (prefers-reduced-motion: no-preference) {
  .label-lines line,
  .label-lines circle,
  .view-label {
    transition: opacity 0.12s ease-out;
  }
}
.labels {
  position: absolute;
  inset: 0;
  pointer-events: none;
}
.view-label {
  --c: #2747d8;
  position: absolute;
  transform: translate(-50%, -50%);
  pointer-events: auto;
  background: rgba(255, 255, 255, 0.95);
  color: var(--c);
  border: 1px solid color-mix(in srgb, var(--c) 45%, transparent);
  border-radius: 999px;
  padding: 4px 10px;
  font: inherit;
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 4px;
}
.view-label.force {
  cursor: default;
}
.view-label:hover,
.view-label:focus-visible {
  border-color: var(--c);
}
.view-label svg {
  font-size: 16px;
}
.badge {
  position: absolute;
  transform: translate(-50%, -50%);
  pointer-events: auto;
  display: grid;
  justify-items: start;
  gap: 6px;
  width: max-content;
  max-width: 260px;
  padding: 10px 12px;
  border: 1px solid var(--fail);
  border-radius: 10px;
  background: #fff;
  box-shadow: 0 6px 18px rgb(24 33 43 / 14%);
  color: var(--fail);
  font-size: 13px;
}
.badge b {
  display: flex;
  align-items: center;
  gap: 8px;
}
.bang {
  display: grid;
  place-items: center;
  width: 18px;
  height: 18px;
  flex: none;
  border-radius: 50%;
  background: var(--fail);
  color: #fff;
  font-size: 12px;
}
.badge button {
  padding: 0;
  border: 0;
  background: none;
  color: var(--filament);
  font: inherit;
  cursor: pointer;
}
.view-label.active {
  background: var(--c);
  color: #fff;
  opacity: 1;
}
@media (max-width: 959.98px) {
  .vp.sheet {
    --viewer-bottom-inset: 56dvh;
  }
  .leader line {
    display: none;
  }
}
.view-label.weak {
  border-color: var(--c);
  background: color-mix(in srgb, var(--c) 60%, #fff);
  color: var(--ink);
  pointer-events: none;
}
.view-label.weak.safe {
  --c: var(--safe);
}
.view-label.weak.near {
  --c: var(--warn);
}
.view-label.weak.fail {
  --c: var(--fail);
}
.view-label.weak.behind {
  opacity: 1;
  border-style: dashed;
}
.legends {
  position: absolute;
  left: 16px;
  bottom: calc(16px + var(--viewer-bottom-inset, 0px));
  display: grid;
  gap: 8px;
  width: 230px;
  max-width: calc(100% - 32px);
}
.legend {
  background: rgba(255, 255, 255, 0.92);
  border: 1px solid var(--line);
  border-radius: 10px;
  padding: 10px 12px;
  font-size: 12px;
}
.ramp {
  height: 10px;
  border-radius: 3px;
  margin: 6px 0 4px;
}
.ends {
  display: flex;
  justify-content: space-between;
  color: var(--muted);
}
.type {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 4px;
}
.swatch {
  width: 10px;
  height: 10px;
  border-radius: 2px;
  flex: none;
}
.count {
  margin-left: auto;
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}
.ends.ticks {
  display: block;
  position: relative;
}
.ends.ticks span {
  position: absolute;
  transform: translateX(-50%);
}
.ends.ticks span:first-child {
  position: static;
  transform: none;
}
.ends.ticks span:last-child {
  transform: translateX(-100%);
}
</style>
