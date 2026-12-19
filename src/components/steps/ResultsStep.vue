<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import { vSliderValue } from '@/ui/slider-value'
import { vSizeCircle } from '@/viewer/overlay/size-circle'
import { download, downloadStudy } from '@/study/files'
import { vFold } from '@/study/storage'
import {
  faceName,
  fmt,
  fmt1,
  LOAD_KINDS,
  plural,
  printCandidates,
  printOptions,
  UNITS,
  useProjectStore,
  verdictClass,
  type Feature,
  type PrintOption,
  type SymmetryAxis,
} from '@/stores/project'
import { historyCurves, lerp, resultStep, stepAt, stepCount } from '@/stores/logic/history'
import { resultVtu } from '@/study/vtu'
import ConvergenceChart from '@/components/charts/ConvergenceChart.vue'
import InfoTip from '@/components/controls/InfoTip.vue'
import LineChart, { chartTicks } from '@/components/charts/LineChart.vue'
import SegmentedControl from '@/components/controls/SegmentedControl.vue'
import SubStep from '@/components/app/SubStep.vue'

const p = useProjectStore()
const base = import.meta.env.BASE_URL

function surfaceNormal(
  positions: Float32Array,
  a: number,
  b: number,
  c: number,
  displacement?: Float32Array,
): [number, number, number] {
  const at = (index: number, axis: number) =>
    positions[index * 3 + axis]! + (displacement?.[index * 3 + axis] ?? 0)
  const u = [0, 1, 2].map((axis) => at(b, axis) - at(a, axis))
  const v = [0, 1, 2].map((axis) => at(c, axis) - at(a, axis))
  return [
    u[1]! * v[2]! - u[2]! * v[1]!,
    u[2]! * v[0]! - u[0]! * v[2]!,
    u[0]! * v[1]! - u[1]! * v[0]!,
  ]
}

const needsLargeRotation = computed(() => {
  const result = p.result
  if (p.largeRotation || p.largeStrain || p.arcLength || p.plasticity || !result) return false
  const positions = result.mesh?.positions
  const indices = result.mesh?.indices
  const displacement = result.fields?.displacement
  if (!positions || !indices || !displacement || displacement.length < positions.length)
    return false
  let maximum = 0
  for (let i = 0; i + 2 < indices.length; i += 3) {
    const a = indices[i]!
    const b = indices[i + 1]!
    const c = indices[i + 2]!
    if ((Math.max(a, b, c) + 1) * 3 > positions.length) continue
    const before = surfaceNormal(positions, a, b, c)
    const after = surfaceNormal(positions, a, b, c, displacement)
    const lengths = Math.hypot(...before) * Math.hypot(...after)
    if (!(lengths > 0)) continue
    const dot = before.reduce((sum, value, axis) => sum + value * after[axis]!, 0) / lengths
    if (!Number.isFinite(dot)) continue
    maximum = Math.max(maximum, Math.acos(Math.max(-1, Math.min(1, dot))))
  }
  return maximum > Math.PI / 36
})

const reactions = computed(() =>
  (p.shownResult?.reactions ?? []).flatMap(({ id, force }) => {
    const item = p.loads.find((load) => load.id === id)
    if (!item) return []
    const vector = 'vector' in item ? item.vector : [0, 0, 0]
    const size = Math.hypot(...force)
    const length = Math.hypot(...vector)
    const along = length
      ? force.reduce((sum, value, axis) => sum + (value * vector[axis]!) / length, 0)
      : size
    return [{ id, size, along: Math.abs(along - size) > 1e-3 * size ? along : null }]
  }),
)

const history = computed(() => p.result?.history)
const COLORS = ['var(--ink)', 'var(--displacement)', 'var(--filament-dark)', 'var(--muted)']
const itemName = (id: number) => {
  const index = p.loads.findIndex((load) => load.id === id)
  return index < 0 ? 'Removed item' : `${LOAD_KINDS[p.loads[index]!.kind].label} ${index + 1}`
}
const curves = computed(() =>
  history.value
    ? historyCurves(history.value, p.result!.loadFraction).map((curve, index) => ({
        ...curve,
        label: itemName(curve.id),
        color: COLORS[index % COLORS.length]!,
        dash: index < COLORS.length ? undefined : '4 3',
      }))
    : [],
)
const curveItem = ref<number | null>(null)
const shownCurves = computed(() =>
  curves.value.filter((curve) => curveItem.value === null || curve.id === curveItem.value),
)
const timeText = computed(() => {
  const value = history.value
  if (!value) return ''
  const [step, weight] = stepAt(value, p.time)
  const load = `Load ${fmt(100 * lerp(value.scalars, 4, step, weight)[0]!)} %`
  return p.time > resultStep(value, p.result!.loadFraction) ? `${load}, unloading` : load
})
const historyChart = computed(() => {
  const [step, weight] = stepAt(history.value!, p.time)
  const values = shownCurves.value.flatMap((curve) => curve.points)
  const axis = (index: 0 | 1, title: string) => {
    const ticks = chartTicks(
      Math.min(0, ...values.map((point) => point[index])),
      Math.max(0, ...values.map((point) => point[index])),
    )
    return { min: ticks[0]!, max: ticks[ticks.length - 1]!, ticks, title, format: fmt }
  }
  return {
    ariaLabel: `Force against displacement for each load item. ${timeText.value}.`,
    x: axis(0, 'Displacement along the item (mm)'),
    y: axis(1, 'Force along the item (N)'),
    series: shownCurves.value.map(({ label, color, dash, points }) => ({
      label,
      color,
      dash,
      points: points.map(([x, y]) => ({ x, y })),
    })),
    markers: shownCurves.value.map(({ label, color, points }) => {
      const [x, y] = lerp(points.flat(), 2, step, weight)
      return { x: x!, y: y!, color, title: `${label}: ${fmt(x!)} mm, ${fmt(y!)} N` }
    }),
  }
})

async function exportVtu() {
  const { result, part } = p
  if (!result || !part) return
  download(part.name, await resultVtu(result, UNITS[p.unit]), 'application/xml', 'vtu')
}

const buckling = computed(() => p.buckling)
const bucklingCheck = computed(() => p.bucklingCheck)
const modeList = (values: ArrayLike<number> | undefined, text: (value: number) => string) =>
  Array.from(values ?? [], (value, index) => [index, value] as const)
    .filter(([, value]) => Number.isFinite(value) && value > 0)
    .map(([index, value]) => [index, `Mode ${index + 1}, ${text(value)}`] as const)
const bucklingModes = computed(() =>
  modeList(buckling.value?.factors, (factor) => `${fmt(factor)}× the load`),
)
const modal = computed(() => p.modal)
const modalCheck = computed(() => p.modalCheck)
const modalModes = computed(() =>
  modeList(modal.value?.frequencies, (frequency) => `${fmt(frequency)} Hz`),
)
const hasModalMode = computed(() => (modal.value?.modes.length ?? 0) > 0)
const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches
const selectedMode = computed({
  get: () => (showField.value === 'vibration' ? p.modalMode : p.bucklingMode) ?? 0,
  set: (value: number) => {
    if (showField.value === 'vibration') p.modalMode = value
    else p.bucklingMode = value
  },
})
const bucklingFactor = computed(() => {
  const factor = buckling.value?.factors.find((value) => Number.isFinite(value) && value > 0)
  return factor === undefined ? null : factor
})
const hasBucklingMode = computed(
  () => (buckling.value?.modes.length ?? 0) > 0 && bucklingModes.value.length > 0,
)
type ShowField =
  | 'stress'
  | 'deformation'
  | 'safetyFactor'
  | 'plasticStrain'
  | 'buckling'
  | 'vibration'
const bucklingClass = computed(() =>
  bucklingFactor.value === null
    ? 'safe'
    : bucklingFactor.value < 1
      ? 'fail'
      : bucklingFactor.value <= 3
        ? 'near'
        : 'safe',
)
const axes = [
  ['x', 'X'],
  ['y', 'Y'],
  ['z', 'Z'],
] as const
const fields = [
  ['stress', 'Stress'],
  ['deformation', 'Deformation'],
  ['safetyFactor', 'Safety factor'],
] as const
const showFields = computed(() => [
  ...fields,
  ...(p.result && p.result.maxPlasticStrain > 0 && p.result.fields.plasticStrain
    ? [['plasticStrain', 'Plastic deformation'] as const]
    : []),
  ...(hasBucklingMode.value ? [['buckling', 'Buckling'] as const] : []),
  ...(hasModalMode.value ? [['vibration', 'Vibration'] as const] : []),
])
const showField = computed<ShowField>({
  get: () => (p.modalMode !== null ? 'vibration' : p.bucklingMode !== null ? 'buckling' : p.field),
  set: (value) => {
    if (value === 'buckling') p.bucklingMode = bucklingModes.value[0]?.[0] ?? null
    else if (value === 'vibration') p.modalMode = modalModes.value[0]?.[0] ?? null
    else {
      p.field = value
      p.bucklingMode = null
      p.modalMode = null
    }
  },
})
const modeShown = computed(() => showField.value === 'buckling' || showField.value === 'vibration')
const colorModes = [
  ['continuous', 'Continuous'],
  ['bands', 'Bands'],
] as const
const colorMode = computed<'continuous' | 'bands'>({
  get: () => (p.bands ? 'bands' : 'continuous'),
  set: (value) => {
    p.bands = value === 'bands' ? (showField.value === 'safetyFactor' ? 3 : 10) : 0
  },
})
const refineLimited = computed(() => p.meshWarnings.includes('The mesh is at the size limit.'))
const safetyClass = computed(() => (p.result ? verdictClass(p.result.minSafetyFactor) : 'safe'))
const showWeakPoint = () => window.dispatchEvent(new Event('show-weak-point'))

const advice = computed(() => {
  const { result, part } = p
  if (!result || !part || p.outdated) return null
  const [best, ...others] = printOptions(
    result,
    printCandidates(part.mesh, p.printRotation),
    p.material,
    p.infill,
    p.targetSafety,
  )
  if (!best) return null
  const reaches = best.safetyFactor >= p.targetSafety
  const unchanged = best.face === null && best.infill === p.infill
  if (reaches && unchanged) return null
  const goal = !reaches
    ? ''
    : result.minSafetyFactor < p.targetSafety
      ? 'To get the target SF: '
      : best.infill < p.infill
        ? 'To use less material: '
        : 'For a higher SF: '
  return { best, others: others.slice(0, 3), reaches, unchanged, goal }
})
const adviceSummary = computed(() => {
  const value = advice.value
  if (!value) return 'No change necessary'
  if (!value.reaches) return 'Not strong enough'
  return `${value.best.infill} % infill, SF ≈ ${fmt(value.best.safetyFactor)}`
})
const displaySummary = computed(() =>
  [
    showFields.value.find(([value]) => value === showField.value)?.[1],
    p.bands ? plural(p.bands, 'band') : 'Continuous',
    !modeShown.value && `${p.scale}×`,
  ]
    .filter(Boolean)
    .join(', '),
)
const refineSummary = computed(() => {
  const nodes = plural(p.result?.mesh?.nodeCount ?? 0, 'node')
  return p.refinedFrom === null
    ? `${nodes}, not refined`
    : `${nodes}, was ${plural(p.refinedFrom, 'node')}`
})
const symmetryOptions: [SymmetryAxis, string][] = [
  ['none', 'None'],
  ['x', 'X'],
  ['y', 'Y'],
  ['z', 'Z'],
]
const featureText = ({ type, id }: Feature) => `${type[0]!.toUpperCase()}${type.slice(1)} ${id + 1}`
const optimizeSummary = computed(() =>
  !p.optimized
    ? 'Not optimized'
    : p.optimizeResult
      ? `${fmt(100 * p.optimizeResult.reached)} % volume`
      : 'Optimized',
)
const short = (value: number) => String(Number(value.toPrecision(3)))
const meshDefault = computed(() => (p.part?.mesh.defaultMeshSize ?? 0) * UNITS[p.unit])
function changeDetailSize(event: Event) {
  const input = event.target as HTMLInputElement
  if (Number.isFinite(input.valueAsNumber) && input.reportValidity())
    p.detailSize = input.valueAsNumber
  else input.value = String(p.detailSize)
}
function useDefaultDetailSize(event: Event) {
  p.detailSize = (event.target as HTMLInputElement).checked
    ? null
    : Number(short(p.defaultDetailSize ?? p.meshSize ?? meshDefault.value))
}
const MIN_INFILL = 5
const stlError = ref('')
async function downloadStl() {
  stlError.value = ''
  try {
    const bytes = await p.optimizedStl()
    download(`${p.part!.name.replace(/\.stl$/i, '')}-optimized`, bytes, 'model/stl', 'stl')
  } catch (e) {
    stlError.value = `The STL file cannot be made: ${e instanceof Error ? e.message : e}.`
  }
}
const where = (option: PrintOption) =>
  option.face === null
    ? 'the current print direction'
    : `${faceName(p.part!.mesh, option, p.rotation)} on the plate`
const optionText = (option: PrintOption) =>
  `${option.infill} % infill, ${where(option)}, SF ≈ ${fmt(option.safetyFactor)}.`

function changeTarget(event: Event) {
  const input = event.target as HTMLInputElement
  if (input.valueAsNumber > 0) p.targetSafety = input.valueAsNumber
  else input.value = String(p.targetSafety)
}

async function applyOption(option: PrintOption) {
  await p.goTo(1)
  if (p.step !== 1) return
  await nextTick()
  window.dispatchEvent(new CustomEvent('apply-print', { detail: option }))
}
</script>

<template>
  <template v-if="p.result">
    <SubStep
      sub="safety"
      title="Safety"
      :summary="`SF ${fmt(p.result.minSafetyFactor)}×, ${p.verdict.toLowerCase()}`"
      :state="p.outdated || p.settingsChanged ? 'outdated' : 'done'"
      open
    >
      <div class="safety" :class="safetyClass">
        <div class="summary">
          <div>
            <span
              >Minimum safety factor<InfoTip
                text="The load that makes the part fail, divided by your load. Below 1, the part breaks."
            /></span>
            <strong>{{ fmt(p.result.minSafetyFactor) }}×</strong>
          </div>
          <button class="btn ghost small" @click="showWeakPoint">Show</button>
        </div>
        <p><b>{{ p.verdict }}</b>{{ p.failureText }}</p>
        <p class="disclaimer">
          Estimate only, not certified.
          <a :href="`${base}validation_report.html`" target="_blank" rel="noopener">Validation</a>
        </p>
      </div>
      <div class="row">
        <span class="help"
          ><label for="weak-points">Weak points</label
          ><InfoTip
            text="The points with the lowest safety factor. Labels on the part show their values."
        /></span>
        <input
          id="weak-points"
          v-model.number="p.weakPointCount"
          type="range"
          min="0"
          max="5"
          step="1"
        />
        <output v-slider-value for="weak-points">{{ p.weakPointCount }}</output>
      </div>
      <p v-if="buckling" class="buckling-result" :class="bucklingClass" role="status">
        <template v-if="bucklingFactor !== null">
          Buckling at {{ fmt(bucklingFactor) }}× the load.
          <template v-if="bucklingFactor < 1"
            >The part buckles before it gets to this load.</template
          >
          <template v-else-if="bucklingFactor <= 3">
            Real parts buckle at a lower load than this value (small defects). Keep a margin of at
            least 3.
          </template>
        </template>
        <template v-else>No buckling under this load.</template>
      </p>
      <p v-if="bucklingCheck.error" class="error" role="alert">{{ bucklingCheck.error }}</p>
      <template v-if="modal">
        <p class="help" role="status">
          <template v-if="modalModes.length"
            >Lowest natural frequency: {{ fmt(modal.frequencies[0]!) }} Hz.</template
          >
          <template v-else>No vibration mode found.</template>
        </p>
        <p class="help">
          Resting supports hold the part in both directions. The loads and the contacts do not
          change the frequencies.
        </p>
      </template>
      <p v-if="modalCheck.error" class="error" role="alert">{{ modalCheck.error }}</p>
      <p v-if="needsLargeRotation" class="help" role="status">
        The part turns a lot. Solve again with Large rotations for an accurate result.
      </p>
      <button
        v-if="needsLargeRotation"
        class="btn ghost"
        type="button"
        :disabled="p.meshing || p.solve.running"
        @click="p.runLargeRotationSolve()"
      >
        Solve with Large rotations
      </button>
      <p
        v-if="(p.largeRotation || p.arcLength) && !p.largeStrain && p.result.maxStrain > 0.03"
        class="help"
        role="status"
      >
        The strain is large. The material model is not accurate at this strain.
      </p>
      <p v-if="p.result.maxPlasticStrain > 0" class="help" role="status">
        The part yields. The permanent strain is up to {{ fmt(100 * p.result.maxPlasticStrain) }} %.
      </p>
      <p
        v-if="
          p.plasticUnload && p.result.maxPlasticStrain > 0 && !p.result.fields.permanentDisplacement
        "
        class="help"
        role="status"
      >
        The permanent deformation is not available.
      </p>
      <p
        v-if="p.result.loadFraction < 1 || (p.arcLength && p.result.note)"
        class="help"
        role="status"
      >
        {{ p.result.note ?? `The result is at ${fmt(p.result.loadFraction * 100)} % of the load` }}
      </p>
      <ul v-if="p.result.warnings.length" class="warnings" aria-label="Mesh warnings">
        <li v-for="warning in p.result.warnings" :key="warning">{{ warning }}</li>
      </ul>
      <dl class="stats">
        <div>
          <dt>Maximum deformation</dt>
          <dd>{{ fmt(p.shownResult!.maxDeformation) }} mm</dd>
        </div>
        <div>
          <dt>
            Maximum von Mises<InfoTip
              text="One stress value that combines all the stress directions. Compare it with the strength of the material."
            />
          </dt>
          <dd>{{ fmt(p.shownResult!.maxVonMises) }} MPa</dd>
        </div>
        <div v-for="(reaction, i) in reactions" :key="reaction.id">
          <dt>
            Reaction force{{ reactions.length > 1 ? ` ${i + 1}` : ''
            }}<InfoTip
              text="The force that the displacement item applies to the part to move it by the set distance."
            />
          </dt>
          <dd>
            {{ fmt(reaction.size) }} N<small v-if="reaction.along !== null">
              ({{ fmt(reaction.along) }} N along the displacement)</small
            >
          </dd>
        </div>
      </dl>
    </SubStep>
    <SubStep
      v-if="history && curves.length"
      sub="load-history"
      title="Load history"
      :summary="`${plural(stepCount(history), 'load step')}, ${timeText.toLowerCase()}`"
    >
      <div class="row">
        <span class="help"
          ><label for="curve-item">Items</label
          ><InfoTip
            text="The force on each load item as a function of the displacement of its nodes, for each load step. Move the time bar to show the part at a different load."
        /></span>
        <select id="curve-item" v-model="curveItem">
          <option :value="null">All items</option>
          <option v-for="curve in curves" :key="curve.id" :value="curve.id">
            {{ curve.label }}
          </option>
        </select>
      </div>
      <LineChart v-bind="historyChart" pickable @pick="(_, time) => (p.time = time)" />
      <div class="row">
        <span class="help"
          ><label for="time">Time</label
          ><InfoTip
            text="Shows the deformation, the stress, the slice and the weak points at this point of the load history. The safety factor and the verdict stay at the full load."
        /></span>
        <input
          id="time"
          v-model.number="p.time"
          type="range"
          min="0"
          :max="stepCount(history) - 1"
          step="any"
        />
        <output v-slider-value for="time">{{ timeText }}</output>
      </div>
    </SubStep>
    <SubStep sub="display" title="Display" :summary="displaySummary" open>
      <span class="help">Show</span>
      <SegmentedControl v-model="showField" :options="showFields" label="Show" />
      <div v-if="modeShown" class="row">
        <label class="help" for="mode">Mode</label>
        <select id="mode" v-model="selectedMode">
          <option
            v-for="[index, text] in showField === 'vibration' ? modalModes : bucklingModes"
            :key="index"
            :value="index"
          >
            {{ text }}
          </option>
        </select>
        <button
          v-if="showField === 'vibration' && !reducedMotion"
          class="btn ghost"
          type="button"
          @click="p.modalPlaying = !p.modalPlaying"
        >
          {{ p.modalPlaying ? 'Pause' : 'Play' }}
        </button>
      </div>
      <div class="row">
        <span class="help">Color scale</span>
        <SegmentedControl v-model="colorMode" :options="colorModes" label="Color scale" />
      </div>
      <div v-if="p.bands" class="row">
        <label class="help" for="bands">Number of bands</label>
        <input id="bands" v-model.number="p.bands" type="range" min="2" max="20" step="1" />
        <output v-slider-value for="bands">{{ p.bands }}</output>
      </div>
      <div v-if="!modeShown" class="row">
        <span class="help"
          ><label for="scale">Deformation scale</label
          ><InfoTip
            text="Multiplies the shown shape change to make it visible. It does not change the result."
        /></span>
        <input id="scale" v-model.number="p.scale" type="range" min="1" max="20" />
        <output v-slider-value for="scale">{{ p.scale }}×</output>
      </div>
      <label class="toggle">
        <input v-model="p.showInitialShape" type="checkbox" /> Show initial shape
      </label>
      <label v-if="!modeShown" class="toggle">
        <input v-model="p.showForces" type="checkbox" /> Show forces
      </label>
      <label class="toggle">
        <input v-model="p.showResultMeshLines" type="checkbox" /> Show mesh lines
      </label>
      <label class="toggle">
        <input v-model="p.slice.on" type="checkbox" role="switch" /> Slice
      </label>
      <template v-if="p.slice.on">
        <div class="row">
          <span class="help">Plane normal</span>
          <SegmentedControl v-model="p.slice.axis" :options="axes" label="Plane normal" />
        </div>
        <div v-if="p.sliceRange" class="row">
          <label class="help" for="slice-offset">Plane offset</label>
          <input
            id="slice-offset"
            v-model.number="p.slice.offset"
            type="range"
            :min="p.sliceRange[0]"
            :max="p.sliceRange[1]"
            step="any"
          />
          <output v-slider-value for="slice-offset"
            >{{ fmt1(p.slice.offset * UNITS[p.unit]) }} mm</output
          >
        </div>
        <button class="btn ghost small" type="button" @click="p.slice.flip = !p.slice.flip">
          Swap side
        </button>
      </template>
    </SubStep>
    <SubStep sub="refine" title="Refine" :summary="refineSummary">
      <button
        class="btn start"
        :disabled="p.meshing || p.solve.running || p.settingsChanged || refineLimited"
        @click="p.refine"
      >
        Refine simulation
      </button>
      <p class="help">
        {{
          refineLimited
            ? 'The mesh is at the size limit.'
            : p.settingsChanged
              ? 'The settings changed. Restore the solved settings, or run the simulation again.'
              : 'Makes a finer mesh where the stress changes quickly (about 2 × the nodes), then runs the simulation again.'
        }}
      </p>
      <p v-if="p.refinedFrom !== null && p.result" class="help">
        Mesh: {{ plural(p.result.mesh.nodeCount, 'node') }}, was {{ plural(p.refinedFrom, 'node') }}
      </p>
      <template v-if="p.studyStarted">
        <span class="label"
          >Convergence study<InfoTip
            text="The weak point stress for each mesh. If the values change only a little, the mesh is fine enough."
        /></span>
        <ConvergenceChart :entries="p.study" :plasticity="p.plasticity" />
      </template>
    </SubStep>
    <SubStep
      sub="optimize"
      title="Optimize"
      :summary="optimizeSummary"
      @toggle="p.optimizeOpen = ($event.target as HTMLDetailsElement).open"
    >
      <template #title>
        <InfoTip
          warn
          text="Experimental feature. The optimization uses a solid part with no walls and no infill. Solve the optimized part again and examine the result."
        />
      </template>
      <div class="row">
        <span class="help"
          ><label for="optimize-volume">Volume to keep</label
          ><InfoTip
            text="The volume of the optimized part, in percent of the solved part. The optimization removes the material that carries little load."
        /></span>
        <input
          id="optimize-volume"
          v-model.number="p.optimizeVolume"
          type="range"
          min="30"
          max="95"
          step="5"
        />
        <output v-slider-value for="optimize-volume">{{ p.optimizeVolume }} %</output>
      </div>
      <span class="help"
        >Frozen features<InfoTip
          text="The optimization keeps the material at these features. Click the part to add or remove a feature. The features of the supports and the loads always stay."
      /></span>
      <ul class="features" aria-label="Frozen features">
        <li
          v-for="feature in p.lockedFeatures"
          :key="`locked-${feature.type}-${feature.id}`"
          class="locked"
        >
          {{ featureText(feature) }}<small>support or load</small>
        </li>
        <li v-for="feature in p.frozen" :key="`${feature.type}-${feature.id}`">
          {{ featureText(feature)
          }}<button
            class="x"
            type="button"
            :aria-label="`Remove ${featureText(feature)}`"
            @click="p.toggleFrozen(feature)"
          >
            ×
          </button>
        </li>
      </ul>
      <div class="row">
        <span class="help"
          >Symmetry plane<InfoTip
            text="The plane through the centre of the part box, normal to this axis. The optimized shape is symmetric about this plane, but the material that stays at the supports, the loads and the frozen features is not mirrored."
        /></span>
        <SegmentedControl v-model="p.symmetry" :options="symmetryOptions" label="Symmetry plane" />
      </div>
      <div class="row">
        <span class="help"
          ><label for="detail-size">Detail size (mm)</label
          ><InfoTip
            text="The element size of the optimization mesh. It sets the level of detail of the optimized shape. A smaller size gives more detail, but the optimization takes more time."
        /></span>
        <input
          id="detail-size"
          v-size-circle="p.detailSize"
          :value="p.detailSize ?? (p.defaultDetailSize === null ? '' : short(p.defaultDetailSize))"
          type="number"
          :min="(4 * meshDefault) / 1000"
          :max="4 * meshDefault"
          step="any"
          :disabled="p.detailSize === null"
          @change="changeDetailSize"
        />
        <label class="toggle">
          <input
            v-size-circle="p.defaultDetailSize ?? p.meshSize ?? meshDefault"
            :checked="p.detailSize === null"
            type="checkbox"
            @change="useDefaultDetailSize"
          />
          Use default
        </label>
      </div>
      <p class="help">
        {{
          p.detailSize !== null
            ? `Allowed: ${short((4 * meshDefault) / 1000)} to ${short(4 * meshDefault)} mm.`
            : p.defaultDetailSize === null
              ? 'Default: the simulation mesh. Refine simulation or a smaller mesh size in the Solve step gives more detail.'
              : 'Default: the mesh size of the Solve step, with a limit from the walls and the part volume. A smaller mesh size gives more detail only below this limit.'
        }}
      </p>
      <label class="toggle">
        <input v-model="p.allowRegrow" type="checkbox" :disabled="!p.canRegrow" />
        Allow material to come back
      </label>
      <p class="help">
        The optimization can add material again where an earlier optimization removed it, inside the
        original part.{{ p.canRegrow ? '' : ' Only for an optimized part that is not simplified.' }}
      </p>
      <button class="btn start" :disabled="!p.canOptimize" @click="p.optimize">
        Optimize shape
      </button>
      <p class="help">
        {{
          p.settingsChanged
            ? 'The settings changed. Restore the solved settings, or run the simulation again.'
            : 'Removes the material that carries little load. Then makes a new mesh with your walls and infill, and runs the simulation again.'
        }}
      </p>
      <template v-if="p.optimizeResult">
        <p class="help" role="status">
          Volume: {{ fmt(p.optimizeResult.volumeAfter) }}&nbsp;cm³, was
          {{ fmt(p.optimizeResult.volumeBefore) }}&nbsp;cm³. Mass:
          {{ fmt(p.optimizeResult.massAfter) }}&nbsp;g, was
          {{ fmt(p.optimizeResult.massBefore) }}&nbsp;g.
          <template v-if="p.optimizeResult.reached > p.optimizeResult.target + 0.005">
            The optimization stopped at {{ fmt(100 * p.optimizeResult.reached) }} % of the volume,
            above the target of {{ fmt(100 * p.optimizeResult.target) }} %.
          </template>
        </p>
        <p class="help" role="status">
          {{
            p.optimizeResult.sameMassInfill * 100 < MIN_INFILL
              ? `Less infill cannot give the original part this mass. The minimum infill is ${MIN_INFILL} %.`
              : `The original part has the same mass with ${fmt(100 * p.optimizeResult.sameMassInfill)} % infill.`
          }}
        </p>
      </template>
      <div v-if="p.optimized" class="row">
        <button class="btn ghost small" type="button" @click="downloadStl">Download STL</button>
        <button
          class="btn ghost small"
          type="button"
          :disabled="p.meshing || p.solve.running"
          @click="p.restoreOriginal"
        >
          Restore the original part
        </button>
      </div>
      <p v-if="stlError" class="error" role="alert">{{ stlError }}</p>
    </SubStep>
    <SubStep
      v-if="!p.outdated"
      sub="print-advice"
      class="advice"
      title="Print advice"
      :summary="adviceSummary"
    >
      <div class="row">
        <span class="help"
          ><label for="target-sf">Target SF</label
          ><InfoTip
            text="The safety factor that the proposed infill and print direction must reach."
        /></span>
        <input
          id="target-sf"
          :value="p.targetSafety"
          type="number"
          min="0.01"
          step="any"
          @change="changeTarget"
        />
      </div>
      <template v-if="advice">
        <div class="advice-line">
          <p v-if="advice.reaches">{{ advice.goal }}{{ optionText(advice.best) }}</p>
          <p v-else>
            The design is not strong enough for the target SF. The best is SF ≈
            {{ fmt(advice.best.safetyFactor) }} at {{ advice.best.infill }} % infill, with
            {{ where(advice.best) }}. Change the shape, the material or the loads.
          </p>
          <button
            v-if="!advice.unchanged"
            class="btn ghost small"
            type="button"
            @click="applyOption(advice.best)"
          >
            Apply
          </button>
        </div>
        <details v-if="advice.others.length" v-fold="'print-options'" class="fold">
          <summary>Other options</summary>
          <div v-for="option in advice.others" :key="option.face ?? -1" class="advice-line">
            <p>{{ optionText(option) }}</p>
            <button class="btn ghost small" type="button" @click="applyOption(option)">
              Apply
            </button>
          </div>
        </details>
        <p class="disclaimer">
          Rough estimate from the current stresses and simple infill laws. A new print direction
          uses the same stresses. Solve again to get the safety factor.
        </p>
      </template>
    </SubStep>
    <SubStep sub="export" title="Export" summary=".vtu, FEAther study">
      <div class="row">
        <button
          class="btn ghost small"
          type="button"
          :disabled="p.solve.running"
          @click="exportVtu"
        >
          Export .vtu
        </button>
        <button
          class="btn ghost small"
          type="button"
          :disabled="p.solve.running"
          @click="downloadStudy(p)"
        >
          Export FEAther study
        </button>
      </div>
    </SubStep>
  </template>
</template>

<style scoped>
.start {
  justify-self: start;
}
.label {
  font-weight: 600;
  font-size: 15px;
}
.features {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin: 0;
  padding: 0;
  list-style: none;
}
.features li {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 3px 10px;
  border: 1px solid var(--line);
  border-radius: 999px;
  font-size: 13px;
}
.features .locked {
  color: var(--muted);
}
.features small {
  font-size: 11px;
}
.features .x {
  padding: 0;
  border: 0;
  background: none;
  color: var(--muted);
  font-size: 16px;
  line-height: 1;
  cursor: pointer;
}
.advice input {
  width: 6em;
}
.advice-line {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px;
  padding-top: 6px;
  font-size: 14px;
}
.advice-line p {
  margin: 0;
}
.toggle {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 14px;
}
.toggle input {
  accent-color: var(--filament);
  width: 18px;
  height: 18px;
}
.safety {
  display: grid;
  gap: 8px;
  padding: 12px;
  border: 1px solid currentColor;
  border-radius: 10px;
}
.disclaimer {
  margin: 0;
  color: var(--muted);
  font-size: 13px;
}
.disclaimer a {
  color: inherit;
}
.safety.safe,
.buckling-result.safe {
  color: var(--safe);
}
.safety.near,
.buckling-result.near {
  color: var(--warn);
}
.safety.fail,
.buckling-result.fail {
  color: var(--fail);
}
.buckling-result {
  margin: 0;
  font-size: 14px;
}
.warnings {
  margin: 0;
  padding-left: 20px;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.45;
}
.bar {
  height: 8px;
  background: var(--soft);
  border-radius: 99px;
  overflow: hidden;
}
.bar i {
  display: block;
  height: 100%;
  background: var(--filament);
  transition: width 0.3s;
}
.row .help {
  flex: 1;
  display: flex;
  align-items: center;
}
.summary {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
.summary span {
  display: block;
  color: var(--muted);
  font-size: 13px;
}
.summary strong {
  color: var(--ink);
  font-size: 34px;
  font-variant-numeric: tabular-nums;
}
.stats {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 1px;
  margin: 0;
  background: var(--line);
  border: 1px solid var(--line);
  border-radius: 10px;
  overflow: hidden;
}
.stats div {
  background: var(--panel);
  padding: 10px 12px;
}
.stats div:last-child:nth-child(odd) {
  grid-column: 1 / -1;
}
.stats dt {
  color: var(--muted);
  font-size: 12px;
}
.stats dd {
  margin: 0;
  font-weight: 700;
  font-size: 17px;
}
</style>
