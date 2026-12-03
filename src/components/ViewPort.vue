<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import { usageBounds } from '@/orientation'
import {
  fmt,
  LOAD_KINDS,
  plural,
  SUPPORT_KINDS,
  UNITS,
  useProjectStore,
  type Load,
  type Support,
} from '@/stores/project'
import { layoutLabels, type LabelState, type Rect } from '@/viewer/labels'
import type { ViewerOverlay } from '@/viewer/overlay'
import {
  deformedResultPoint,
  deformationScale,
  resultGradient,
  safetyMarkerLabel,
  stressScaleTops,
  type Result,
  type ResultField,
} from '@/viewer/result'
import { normalizedBucklingMode, Viewer, type LabelAnchor } from '@/viewer/viewer'
import PickDialog from './PickDialog.vue'

const p = useProjectStore()
const over = ref(false)
const canvas = useTemplateRef('canvas')
const root = useTemplateRef('root')
let viewer: Viewer | undefined
const marker = ref<{ x: number; y: number; visible: boolean } | null>(null)
const anchor = ref<{ x: number; y: number; visible: boolean } | null>(null)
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
const leader = computed(() => {
  const end = anchor.value
  if (!end || !p.pick) return null
  const { x, y } = panel.value
  return { x: end.x > x + PANEL_WIDTH / 2 ? x + PANEL_WIDTH : x, y: y + 22, end }
})
const highlight = ref<{ x: number; y: number; visible: boolean; text: string } | null>(null)
const dialog = useTemplateRef('dialog')
const labelEls = new Map<number, HTMLElement>()
let labelAnchors: LabelAnchor[] = []
let labelCenter: { x: number; y: number } | null = null
let labelStates = new Map<number, LabelState>()
let labelFrame = 0
const labels = ref<
  { id: number; x: number; y: number; w: number; h: number; anchor: LabelAnchor }[]
>([])
const items = computed(() => new Map([...p.supports, ...p.loads].map((item) => [item.id, item])))

function labelText(item: Support | Load) {
  if (!('unit' in item)) return SUPPORT_KINDS[item.kind]
  return `${fmt(item.kind === 'force' ? Math.hypot(...item.vector) : item.value)} ${item.unit}`
}

function labelKind(item: Support | Load) {
  return 'unit' in item ? 'load' : item.kind === 'fixed' ? 'fixed' : 'resting'
}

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
  const rect = (dialog.value?.$el as HTMLElement | undefined)?.getBoundingClientRect()
  if (rect)
    obstacles.push({
      x: rect.left - box.left,
      y: rect.top - box.top,
      w: rect.width,
      h: rect.height,
    })
  const inputs = labelAnchors.map((at) => {
    const element = labelEls.get(at.id)
    const text = items.value.get(at.id)
    return {
      anchor: at,
      w: element?.offsetWidth || 7 * (text ? labelText(text).length : 4) + 18,
      h: element?.offsetHeight || 22,
      state: labelStates.get(at.id),
    }
  })
  const bounds = { w: view.clientWidth, h: view.clientHeight }
  const { states, moving } = layoutLabels(
    inputs,
    obstacles,
    bounds,
    labelCenter ?? { x: bounds.w / 2, y: bounds.h / 2 },
    reduce ? 30 : 1,
  )
  labelStates = new Map(states.map((state, i) => [labelAnchors[i]!.id, state]))
  labels.value = states.map(({ x, y }, i) => ({ x, y, ...inputs[i]!, id: labelAnchors[i]!.id }))
  if (moving && !reduce) kickLabels()
}

function kickLabels() {
  labelFrame ||= requestAnimationFrame(layout)
}
const overlay = ref<ViewerOverlay | null>(null)
const GIZMO_COLORS = ['#dc2626', '#16a34a', '#2563eb']
const result = computed(() => p.result as Result | null)
const displayedMesh = computed(() =>
  p.step === 4 && result.value ? result.value.mesh : p.volumeMesh,
)
const field = computed(() => p.field as ResultField)
const stressRegions = computed(() => {
  const value = result.value
  if (
    field.value !== 'stress' ||
    p.infill >= 100 ||
    !value?.wallStressUsage ||
    !value.coreStressUsage
  )
    return null
  let wallUsage = 0
  let infillUsage = 0
  value.nodeRegions.forEach((region, node) => {
    if (region === 1) infillUsage = Math.max(infillUsage, value.coreStressUsage![node]!)
    else wallUsage = Math.max(wallUsage, value.wallStressUsage![node]!)
  })
  const wallStrength = p.strengthXY
  return {
    wallUsage,
    infillUsage,
    ...stressScaleTops(wallUsage, infillUsage, wallStrength, wallStrength * p.coreStrength),
  }
})
const maximum = computed(() => {
  if (field.value === 'safetyFactor') return 1.5
  if (field.value === 'stress')
    return stressRegions.value?.k ?? Math.min(result.value?.maxVonMises ?? 0, p.strengthXY)
  if (field.value === 'deformation') return result.value?.maxDeformation ?? 0
  return result.value?.maxPlasticStrain ?? 0
})
const bucklingMaximum = computed(() => {
  const buckling = p.buckling
  const mode = p.bucklingMode
  const part = p.part
  if (!buckling || mode === null || !part) return null
  const [lo, hi] = usageBounds(part.mesh.positions, p.rotation)
  const diagonal = Math.hypot(...lo.map((value, axis) => hi[axis]! - value))
  return normalizedBucklingMode(buckling, mode, diagonal)?.max ?? null
})
const stressCapped = computed(
  () =>
    bucklingMaximum.value === null &&
    field.value === 'stress' &&
    (result.value?.maxVonMises ?? 0) > p.strengthXY,
)
const legendMaximum = computed(
  () =>
    bucklingMaximum.value ??
    (field.value === 'plasticStrain' ? 100 * maximum.value : maximum.value),
)
const legendLabel = computed(() =>
  bucklingMaximum.value !== null
    ? 'Buckling mode |φ|'
    : field.value === 'stress'
      ? 'Von Mises stress (MPa)'
      : field.value === 'safetyFactor'
        ? 'Safety factor'
        : field.value === 'deformation'
          ? 'Deformation (mm)'
          : 'Plastic deformation (%)',
)
const legends = computed(() => {
  const regions = stressRegions.value
  if (regions && bucklingMaximum.value === null)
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
const markerText = computed(() => (result.value ? safetyMarkerLabel(result.value) : ''))
const currentDeformation = computed(() => {
  const value = result.value
  return value?.fields
    ? p.largeRotation || p.largeStrain || p.plasticity
      ? p.scale
      : deformationScale(value.mesh.positions, value.fields.displacement, p.scale)
    : 0
})

function resultPoint(value: Result, position: [number, number, number], node: number) {
  return deformedResultPoint(value, position, node, currentDeformation.value)
}

function updateResults() {
  const value = result.value
  viewer?.setOpenFaces(p.step === 4 && value ? value.openFaces : [])
  if (p.step !== 4 || !value?.fields) {
    marker.value = null
    viewer?.setResult(null)
    viewer?.setDeformation(0)
    viewer?.setSlice(null, value, p.rotation)
    viewer?.setResultMarker(null)
    return
  }
  viewer?.setResult(value.fields)
  viewer?.setField(field.value, maximum.value)
  viewer?.setBands(p.bands)
  viewer?.setDeformation(currentDeformation.value)
  viewer?.setSlice(p.step === 4 && value?.fields ? p.slice : null, value, p.rotation)
  viewer?.setResultMarker(
    field.value === 'plasticStrain'
      ? null
      : field.value === 'deformation'
        ? resultPoint(value, value.maxDeformationAt, value.maxDeformationNode)
        : resultPoint(value, value.minSafetyFactorAt, value.minSafetyFactorNode),
  )
}

function showWeakPoint() {
  const value = result.value
  if (value)
    viewer?.showWeakPoint(resultPoint(value, value.minSafetyFactorAt, value.minSafetyFactorNode))
}

function updateSupportsAndLoads() {
  const show = p.step === 2 || p.step === 3
  viewer?.setSupportsAndLoads(show ? p.supports : [], show ? p.loads : [], p.rotation, p.unit)
}

function loadText(load: Load) {
  if (load.kind === 'pressure')
    return `${LOAD_KINDS[load.kind].label}, ${fmt(load.value)} ${load.unit}, ${load.sense}, ${plural(load.target.ids.length, load.target.type)}`
  const magnitude = Math.hypot(...load.vector)
  const direction = load.vector.map((value) => fmt(magnitude ? value / magnitude : 0))
  return `${LOAD_KINDS[load.kind].label}, ${fmt(magnitude)} ${load.unit}, (${direction.join(', ')}), ${plural(load.target.ids.length, load.target.type)}`
}

function onSupportHighlight(event: Event) {
  const detail = (
    event as CustomEvent<{
      target: { type: 'face' | 'edge' | 'vertex'; ids: number[] }
      text: string
      color: 'support' | 'load'
    } | null>
  ).detail
  if (!detail) {
    viewer?.setHighlight([])
    highlight.value = null
    return
  }
  const { target, text, color } = detail
  const candidates = (
    color === 'load' ? p.loads.filter((load) => load.kind === 'force') : p.supports
  ).filter(
    (item) =>
      item.target.type === target.type &&
      item.target.ids.length === target.ids.length &&
      item.target.ids.every((id, index) => id === target.ids[index]),
  )
  const matches = (item: Support | Load) =>
    'unit' in item ? loadText(item) === text : text.startsWith(`${SUPPORT_KINDS[item.kind]},`)
  const item =
    candidates.find(matches) ??
    candidates.find((candidate) => candidate.id === p.openId) ??
    (candidates.length === 1 ? candidates[0] : undefined)
  const targets = target.ids.map((id) => ({ type: target.type, id, color }))
  const radius = item && 'radius' in item && target.type !== 'face' ? item.radius : undefined
  const clip = item?.kind === 'rests' || item?.kind === 'lift'
  if (radius && Number.isFinite(radius)) viewer?.setHighlight(targets, text, radius, clip)
  else viewer?.setHighlight(targets, text)
}

function updateBuckling() {
  viewer?.setBuckling(p.bucklingMode === null ? null : p.buckling, p.bucklingMode ?? 0)
}

function updateLayers() {
  viewer?.setLayers(p.step, p.printDirection, p.lineWidth / UNITS[p.unit])
}

onMounted(() => {
  viewer = new Viewer(canvas.value!, p.select, (position) => (marker.value = position), {
    onHighlightMove: (value) => (highlight.value = value),
    onOverlay: (value) => (overlay.value = value),
    onAnchorMove: (value) => (anchor.value = value),
    onLabels: (value, center) => {
      labelAnchors = value
      labelCenter = center
      kickLabels()
    },
  })
  if (p.part) viewer.setMesh(p.part.mesh)
  viewer.setPoints(p.points)
  viewer.setVolumeMesh(displayedMesh.value)
  viewer.setShowMeshLines(p.step === 3 && p.showMeshLines)
  viewer.setPicking(p.step === 2)
  viewer.setSelection(p.selection)
  updateSupportsAndLoads()
  updateResults()
  updateBuckling()
  updateLayers()
  window.addEventListener('show-weak-point', showWeakPoint)
  window.addEventListener('support-highlight', onSupportHighlight)
})
onBeforeUnmount(() => {
  window.removeEventListener('show-weak-point', showWeakPoint)
  window.removeEventListener('support-highlight', onSupportHighlight)
  cancelAnimationFrame(labelFrame)
  viewer?.dispose()
})
watch(
  () => p.part?.mesh,
  (mesh) => mesh && viewer?.setMesh(mesh, p.simplifying),
  { flush: 'sync' },
)
watch(
  () => p.points,
  (points) => viewer?.setPoints(points),
  { flush: 'sync' },
)
watch(
  () => [p.pick, p.selection] as const,
  ([pick, selection]) => viewer?.setAnchor(pick?.point ?? null, pick ? selection : undefined),
  { deep: true },
)
watch(() => p.pick, kickLabels, { deep: true, flush: 'post' })
watch(displayedMesh, (mesh) => viewer?.setVolumeMesh(mesh))
watch(() => [p.buckling, p.bucklingMode] as const, updateBuckling)
watch(() => [p.step, p.printDirection, p.lineWidth, p.unit] as const, updateLayers, {
  deep: true,
})
watch(
  () =>
    [
      p.step,
      p.result,
      p.strengthXY,
      p.infill,
      p.field,
      p.bands,
      p.scale,
      p.largeRotation,
      p.largeStrain,
      p.plasticity,
      p.volumeMesh,
      p.rotation,
      p.slice.on,
      p.slice.axis,
      p.slice.offset,
      p.slice.flip,
    ] as const,
  updateResults,
)
watch(
  () => [p.step, p.showMeshLines] as const,
  ([step, show]) => viewer?.setShowMeshLines(step === 3 && show),
)
watch(
  () => p.step,
  (step) => {
    viewer?.setPicking(step === 2)
    if (step !== 2) p.select(null)
  },
)
watch(() => [p.step, p.supports, p.loads, p.rotation, p.unit] as const, updateSupportsAndLoads, {
  deep: true,
})
watch(
  () => p.selection,
  (selection) => viewer?.setSelection(selection),
  { deep: true },
)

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
    <svg v-if="p.step === 0 && p.part && overlay?.box" class="bbox" aria-hidden="true">
      <text
        v-for="(line, axis) in overlay.box"
        :key="`labels-${axis}`"
        :x="line.middle.x"
        :y="line.middle.y"
        text-anchor="middle"
        dominant-baseline="middle"
      >
        {{ fmt(p.sizeMm![axis]! / UNITS[p.unit]) }} {{ p.unit }}
      </text>
    </svg>
    <svg v-if="overlay" class="gizmo" viewBox="0 0 80 80" aria-hidden="true">
      <g v-for="(axis, index) in overlay.gizmo" :key="index">
        <line x1="40" y1="40" :x2="axis.x" :y2="axis.y" :stroke="GIZMO_COLORS[index]" />
        <text :x="axis.labelX" :y="axis.labelY" :fill="GIZMO_COLORS[index]" text-anchor="middle">
          {{ 'XYZ'[index] }}
        </text>
      </g>
    </svg>
    <div
      v-if="
        p.step === 4 &&
        (field === 'stress' || field === 'safetyFactor') &&
        result &&
        marker?.visible
      "
      class="marker-label"
      :style="{ left: `${marker.x}px`, top: `${marker.y}px` }"
    >
      {{ markerText }}
    </div>
    <div
      v-if="highlight?.visible && highlight.text && !p.pick"
      class="marker-label"
      :style="{ left: `${highlight.x}px`, top: `${highlight.y}px` }"
    >
      {{ highlight.text }}
    </div>
    <template v-if="labels.length">
      <svg class="label-lines" aria-hidden="true">
        <g
          v-for="label in labels"
          :key="label.id"
          :class="[labelKind(items.get(label.id)!), { behind: label.anchor.hidden }]"
        >
          <line
            :x1="labelEdge(label).x"
            :y1="labelEdge(label).y"
            :x2="label.anchor.x"
            :y2="label.anchor.y"
          />
          <circle :cx="label.anchor.x" :cy="label.anchor.y" r="3" />
        </g>
      </svg>
      <div class="labels" :inert="p.step !== 2">
        <button
          v-for="label in labels"
          :key="label.id"
          :ref="
            (element) =>
              element ? labelEls.set(label.id, element as HTMLElement) : labelEls.delete(label.id)
          "
          type="button"
          class="view-label"
          :class="[
            labelKind(items.get(label.id)!),
            { behind: label.anchor.hidden, active: p.openId === label.id },
          ]"
          :style="{ left: `${label.x}px`, top: `${label.y}px` }"
          @click="p.openItem(label.id)"
        >
          {{ labelText(items.get(label.id)!) }}
        </button>
      </div>
    </template>
    <svg v-if="leader" class="leader" aria-hidden="true">
      <line
        :x1="leader.x"
        :y1="leader.y"
        :x2="leader.end.x"
        :y2="leader.end.y"
        :opacity="leader.end.visible ? 1 : 0.45"
      />
      <circle :cx="leader.end.x" :cy="leader.end.y" r="5" />
    </svg>
    <PickDialog
      v-if="p.pick"
      ref="dialog"
      :style="{ '--x': `${panel.x}px`, '--y': `${panel.y}px` }"
    />
    <p v-if="!p.part" class="empty">Drop an STL file here</p>
    <div v-if="p.step === 4 && result" class="legends">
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
.bbox {
  position: absolute;
  inset: 0;
  width: 100%;
  height: calc(100% - var(--viewer-bottom-inset, 0px));
  pointer-events: none;
}
.bbox text {
  fill: var(--ink);
  font-size: 12px;
  paint-order: stroke;
  stroke: var(--paper);
  stroke-width: 3px;
}
.gizmo {
  position: absolute;
  right: 8px;
  bottom: calc(8px + var(--viewer-bottom-inset, 0px));
  width: 72px;
  height: 72px;
  pointer-events: none;
}
.gizmo line {
  stroke-width: 2;
}
.gizmo text {
  font-size: 12px;
  font-weight: 700;
  dominant-baseline: middle;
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
}
.view-label:hover,
.view-label:focus-visible {
  border-color: var(--c);
}
.view-label.active {
  background: var(--c);
  color: #fff;
}
@media (max-width: 959.98px) {
  .vp.sheet {
    --viewer-bottom-inset: 56dvh;
  }
  .leader line {
    display: none;
  }
}
.marker-label {
  position: absolute;
  transform: translate(-50%, calc(-100% - 10px));
  background: rgba(255, 255, 255, 0.95);
  border: 1px solid var(--line);
  border-radius: 6px;
  padding: 4px 7px;
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
  pointer-events: none;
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
