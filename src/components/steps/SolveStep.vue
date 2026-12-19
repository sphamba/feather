<script setup lang="ts">
import { computed, ref } from 'vue'
import { coreCount, setCores } from '@/engine/core'
import { detectCores } from '@/engine/cores'
import { gpuText } from '@/engine/gpu'
import { vFold } from '@/study/storage'
import { vSliderValue } from '@/ui/slider-value'
import { vSizeCircle } from '@/viewer/overlay/size-circle'
import { fmt, fmt1, plural, UNITS, useProjectStore } from '@/stores/project'
import InfoTip from '@/components/controls/InfoTip.vue'
import SubStep from '@/components/app/SubStep.vue'
import SegmentedControl from '@/components/controls/SegmentedControl.vue'

const p = useProjectStore()
const axes = [
  ['x', 'X'],
  ['y', 'Y'],
  ['z', 'Z'],
] as const
const colorBy = [
  ['type', 'Element type'],
  ['print', 'Print type'],
  ['aspect', 'Aspect ratio'],
] as const
const isolated = globalThis.crossOriginIsolated === true
const maxCores = navigator.hardwareConcurrency || 1
const cores = ref(coreCount())
const detecting = ref(false)
const detectError = ref('')
const coresBusy = computed(
  () =>
    detecting.value ||
    p.meshing ||
    p.solve.running ||
    p.bucklingCheck.running ||
    p.modalCheck.running,
)

function applyCores(value: number) {
  const next = Math.min(Math.max(1, Math.round(value) || 1), maxCores)
  if (next !== cores.value) setCores(next)
  cores.value = next
}

function changeCores(event: Event) {
  const input = event.currentTarget as HTMLInputElement
  applyCores(Number(input.value))
  input.value = String(cores.value)
}

async function detect() {
  detecting.value = true
  detectError.value = ''
  try {
    applyCores(await detectCores(maxCores))
  } catch (error) {
    detectError.value = error instanceof Error ? error.message : String(error)
  } finally {
    detecting.value = false
  }
}
const gpuStarting = ref(false)
const gpuOn = computed(() => p.gpu.enabled && !p.gpu.error)
const gpuHelp = computed(() =>
  p.gpu.error
    ? p.gpu.error
    : !gpuOn.value
      ? 'Runs parts of the solve on the graphics card.'
      : p.gpuCase
        ? gpuText(p.gpu, { ...p.gpuCase, threads: isolated ? cores.value : 1 })
        : 'Generate the mesh to see what runs on the GPU.',
)
const PRECISION =
  'f32 is single precision: fast, but less accurate. Mixed does most of the work in f32 and keeps the important values in double precision.'
const tangents = { auto: 'Auto', cpu: 'CPU', f32: 'GPU f32', mixed: 'GPU mixed' }
const solvers = { auto: 'Auto', cpu: 'CPU', mixed: 'GPU mixed', f32: 'GPU f32' }

async function toggleGpu(event: Event) {
  const input = event.currentTarget as HTMLInputElement
  gpuStarting.value = true
  try {
    await p.setGpu(input.checked)
  } finally {
    gpuStarting.value = false
    input.checked = gpuOn.value
  }
}

type SolveMode = 'largeRotation' | 'largeStrain' | 'arcLength' | 'plasticity' | 'buckling' | 'modal'
const modeOptions = [
  ['buckling', 'Buckling', 'Runs a linear buckling check after the static solve.', 'bucklingModes'],
  [
    'modal',
    'Modal',
    'Finds the natural frequencies after the static solve. The loads do not change them.',
    'modalModes',
  ],
] as const
const enabled = (mode: 'buckling' | 'modal') =>
  mode === 'buckling' ? p.bucklingEnabled : p.modalEnabled

function changeModes(event: Event, key: 'bucklingModes' | 'modalModes') {
  const input = event.currentTarget as HTMLInputElement
  p[key] = Math.min(Math.max(1, Math.round(Number(input.value)) || 1), 10)
  input.value = String(p[key])
}

async function toggleSolveMode(event: MouseEvent, mode: SolveMode, value: boolean) {
  const input = event.currentTarget as HTMLInputElement
  await p.setSolveMode(mode, value)
  input.checked =
    mode === 'largeRotation'
      ? p.largeRotation || p.largeStrain || p.arcLength
      : mode === 'buckling' || mode === 'modal'
        ? enabled(mode)
        : p[mode]
}

const physicsSummary = computed(
  () =>
    [
      p.arcLength && 'Snap-through',
      p.largeStrain && 'Large strain',
      p.largeRotation && !p.arcLength && !p.largeStrain && 'Large rotations',
      p.plasticity && (p.plasticUnload ? 'Plasticity with permanent deformation' : 'Plasticity'),
    ]
      .filter(Boolean)
      .join(', ') || 'Linear',
)
const checksSummary = computed(
  () =>
    modeOptions
      .filter(([mode]) => enabled(mode))
      .map(([, label, , key]) => `${label} (${plural(p[key], 'mode')})`)
      .join(', ') || 'None',
)
type Override = 'meshSize' | 'linearTolerance' | 'newtonTolerance'
const short = (value: number) => String(Number(value.toPrecision(3)))
const meshDefault = computed(() => (p.part?.mesh.defaultMeshSize ?? 0) * UNITS[p.unit])
const tolerances = computed(() => {
  const contact =
    p.supports.some((item) => item.kind === 'lift' || item.kind === 'contact') ||
    p.loads.some((item) => item.kind === 'displacement')
  const linear = contact ? 1e-8 : 1e-4
  const newton = p.plasticity ? 1e-5 : 1e-6
  return [
    {
      key: 'linearTolerance',
      label: 'Linear solve tolerance',
      value: linear,
      help: `The relative residual at the end of the linear solve. Default now: ${linear.toExponential()}. The default is 1e-4, and 1e-8 with Resting (can lift), Contact or a set displacement.`,
    },
    {
      key: 'newtonTolerance',
      label: 'Newton tolerance',
      value: newton,
      help: `The relative residual of the load at the end of each load step. Default now: ${newton.toExponential()}. The default is 1e-6, and 1e-5 with Plasticity. Applies only with Large rotations, Large strain or Plasticity.`,
    },
  ] as const
})

function changeOverride(key: Override, event: Event) {
  const input = event.target as HTMLInputElement
  if (!Number.isFinite(input.valueAsNumber) || !input.reportValidity()) {
    input.value = String(p[key])
    return
  }
  p[key] = input.valueAsNumber
}

function useDefault(key: Override, event: Event, value: number) {
  p[key] = (event.target as HTMLInputElement).checked ? null : value
}

const meshSummary = computed(() =>
  p.meshing
    ? p.summaries[3]!
    : p.volumeMesh
      ? `${plural(p.volumeMesh.nodeCount, 'node')}, ${plural(p.volumeMesh.passes, 'pass')}`
      : 'Not generated',
)
const computeWarning = computed(() => !!p.solve.gpu?.fallback)
const computeSummary = computed(() =>
  [
    isolated && plural(cores.value, 'core'),
    p.gpu.error ? 'GPU not available' : gpuOn.value ? 'GPU on' : 'GPU off',
    p.solve.gpu?.fallback && 'GPU warning',
  ]
    .filter(Boolean)
    .join(', '),
)
</script>

<template>
  <SubStep
    sub="mesh"
    title="Mesh"
    :summary="meshSummary"
    :state="p.meshError ? 'failed' : p.volumeMesh ? 'done' : 'not-done'"
    :aria-busy="p.meshing"
    open
  >
    <p class="help">Make a solid mesh for the simulation.</p>
    <label class="mesh-lines">
      <input v-model="p.followCurvature" type="checkbox" :disabled="p.meshing" />
      Fine mesh on curved surfaces
    </label>
    <p class="help">Adds nodes on small fillets and curves.</p>
    <details v-fold="'mesh-advanced'" class="fold">
      <summary>Advanced</summary>
      <div class="overrides">
        <label for="mesh-size">Mesh size (mm)</label>
        <span class="row">
          <input
            id="mesh-size"
            v-size-circle="p.meshSize"
            :value="p.meshSize ?? short(meshDefault)"
            type="number"
            :min="(4 * meshDefault) / 1000"
            :max="4 * meshDefault"
            step="any"
            :disabled="p.meshing || p.meshSize === null"
            @change="changeOverride('meshSize', $event)"
          />
          <label class="mesh-lines">
            <input
              v-size-circle="meshDefault"
              :checked="p.meshSize === null"
              type="checkbox"
              :disabled="p.meshing"
              @change="useDefault('meshSize', $event, Number(short(meshDefault)))"
            />
            Use default
          </label>
        </span>
      </div>
      <p class="help">
        Default: {{ short(meshDefault) }} mm (bounding box diagonal / 4). Allowed:
        {{ short((4 * meshDefault) / 1000) }} to {{ short(4 * meshDefault) }} mm.
      </p>
    </details>
    <button
      class="btn ghost mesh"
      :disabled="!p.part || p.meshing || p.solve.running"
      @click="p.generateMesh"
    >
      {{ p.meshing ? 'Generating mesh…' : p.volumeMesh ? 'Regenerate mesh' : 'Generate mesh' }}
    </button>
    <p v-if="p.meshing" class="help" role="status">
      {{ p.meshStage || 'This can take some time.'
      }}<span v-if="p.meshPass"> (pass {{ p.meshPass }})</span>
    </p>
    <div
      v-if="p.meshing"
      class="bar"
      role="progressbar"
      :aria-valuenow="Math.round(p.meshProgress * 100)"
      aria-valuemin="0"
      aria-valuemax="100"
    >
      <i :style="{ width: `${p.meshProgress * 100}%` }" />
    </div>
    <p v-if="p.volumeMesh" class="help" aria-live="polite">
      {{ plural(p.volumeMesh.nodeCount, 'node') }},
      {{ plural(p.volumeMesh.tetCount, 'tetrahedron') }},
      {{ plural(p.volumeMesh.prismCount, 'prism') }},
      {{ plural(p.volumeMesh.pyramidCount, 'pyramid') }}, {{ plural(p.volumeMesh.passes, 'pass') }}.
    </p>
    <label v-if="p.volumeMesh" class="mesh-lines">
      <input v-model="p.showMeshLines" type="checkbox" />
      Show mesh lines
    </label>
    <template v-if="p.volumeMesh">
      <label class="toggle">
        <input v-model="p.slice.on" type="checkbox" role="switch" /> Slice
      </label>
      <template v-if="p.slice.on">
        <div class="row">
          <span class="help">Plane normal</span>
          <SegmentedControl v-model="p.slice.axis" :options="axes" label="Plane normal" />
        </div>
        <div v-if="p.sliceRange" class="row">
          <label class="help" for="solve-slice-offset">Plane offset</label>
          <input
            id="solve-slice-offset"
            v-model.number="p.slice.offset"
            type="range"
            :min="p.sliceRange[0]"
            :max="p.sliceRange[1]"
            step="any"
          />
          <output v-slider-value for="solve-slice-offset"
            >{{ fmt1(p.slice.offset * UNITS[p.unit]) }} mm</output
          >
        </div>
        <button class="btn ghost small" type="button" @click="p.slice.flip = !p.slice.flip">
          Swap side
        </button>
        <div class="row">
          <span class="help">Color by</span>
          <SegmentedControl v-model="p.slice.colorBy" :options="colorBy" label="Color by" />
        </div>
        <label class="mesh-lines">
          <input v-model="p.slice.whole" type="checkbox" />
          Show whole elements
        </label>
      </template>
    </template>
    <p v-if="p.meshError" class="error" role="alert">{{ p.meshError }}</p>
    <button
      v-if="p.meshError && p.optimized"
      class="btn ghost small start"
      type="button"
      :disabled="p.meshing || p.solve.running"
      @click="p.restoreOriginal"
    >
      Restore the original part
    </button>
    <ul v-if="p.meshWarnings.length" class="warnings" aria-label="Mesh warnings">
      <li v-for="warning in p.meshWarnings" :key="warning">{{ warning }}</li>
    </ul>
  </SubStep>
  <SubStep sub="physics" title="Physics" :summary="physicsSummary">
    <div class="field">
      <label class="toggle">
        <input
          :checked="p.largeRotation || p.largeStrain || p.arcLength"
          :disabled="p.largeStrain || p.arcLength"
          type="checkbox"
          role="switch"
          @click="toggleSolveMode($event, 'largeRotation', !p.largeRotation)"
        />
        Large rotations<InfoTip clock />
      </label>
      <p v-if="p.largeStrain" class="help">Large strain includes large rotations.</p>
      <p v-else-if="p.arcLength" class="help">The snap-through path includes large rotations.</p>
      <p v-else class="help">
        Useful for compliant mechanisms and thin flexures that bend a lot. The strain must stay
        small.
      </p>
    </div>
    <div class="field">
      <label class="toggle">
        <input
          :checked="p.arcLength"
          type="checkbox"
          role="switch"
          @click="toggleSolveMode($event, 'arcLength', !p.arcLength)"
        />
        Follow snap-through (arc-length)<InfoTip clock />
      </label>
      <p class="help">
        Useful for arches, domes and snap-fit features that snap through. The load can go down and
        up again along the path. The solve stops at the full load or after 200 steps.
      </p>
    </div>
    <div class="field">
      <label class="toggle">
        <input
          :checked="p.largeStrain"
          type="checkbox"
          role="switch"
          @click="toggleSolveMode($event, 'largeStrain', !p.largeStrain)"
        />
        Large strain<span
          ><InfoTip clock /><InfoTip
            warn
            text="Experimental feature. The large strain model is the same in all directions and ignores the print layers. Thus the part can be too stiff along the print direction. Use large safety factors."
        /></span>
      </label>
      <p class="help">Useful for rubber-like materials that stretch more than 3 %.</p>
    </div>
    <div class="field">
      <label class="toggle">
        <input
          :checked="p.plasticity"
          type="checkbox"
          role="switch"
          @click="toggleSolveMode($event, 'plasticity', !p.plasticity)"
        />
        Plasticity<span
          ><InfoTip clock /><InfoTip
            warn
            text="Experimental feature. The plastic model is the same in all directions and ignores the print layers. Thus the part can be too stiff along the print direction. Use large safety factors."
        /></span>
      </label>
      <p class="help">Useful for materials that yield and keep a permanent strain.</p>
      <template v-if="p.plasticity">
        <label class="toggle">
          <input v-model="p.plasticUnload" type="checkbox" role="switch" />
          Permanent deformation
        </label>
        <p class="help">
          Unloads the part after the full load to find the permanent shape. When this is off, the
          solve stops at the full load.
        </p>
      </template>
    </div>
  </SubStep>
  <SubStep sub="extra-checks" title="Extra checks" :summary="checksSummary">
    <div v-for="[mode, label, help, key] in modeOptions" :key="mode" class="field">
      <label class="toggle">
        <input
          :checked="enabled(mode)"
          type="checkbox"
          role="switch"
          @click="toggleSolveMode($event, mode, !enabled(mode))"
        />
        {{ label }}
      </label>
      <p class="help">{{ help }}</p>
      <div v-if="enabled(mode)" class="row">
        <label :for="key">Modes</label>
        <input
          :id="key"
          :value="p[key]"
          type="number"
          min="1"
          max="10"
          step="1"
          @change="changeModes($event, key)"
        />
      </div>
    </div>
  </SubStep>
  <SubStep sub="compute" title="Compute" :summary="computeSummary" :warn="computeWarning">
    <div v-if="isolated" class="field" :aria-busy="detecting">
      <label class="label" for="cores">Cores</label>
      <div class="row">
        <input
          id="cores"
          :value="cores"
          type="number"
          min="1"
          :max="maxCores"
          step="1"
          :disabled="coresBusy"
          @change="changeCores"
        />
        <button class="btn ghost" :disabled="coresBusy" @click="detect">
          {{ detecting ? 'Detecting…' : 'Detect' }}
        </button>
      </div>
      <p class="help">
        The number of threads for the mesh and the solve on this device. Detect measures the memory
        speed and selects the smallest number that gives the full speed. This takes a few seconds.
      </p>
      <p v-if="detectError" class="error" role="alert">{{ detectError }}</p>
    </div>
    <div class="field" :aria-busy="gpuStarting">
      <label class="toggle">
        <input
          :checked="gpuOn"
          type="checkbox"
          :disabled="!!p.gpu.error || gpuStarting || p.solve.running"
          aria-describedby="gpu-help"
          @change="toggleGpu"
        />
        Use the GPU
      </label>
      <p id="gpu-help" class="help" aria-live="polite">
        {{ gpuStarting ? 'Starting the GPU…' : gpuHelp }}
      </p>
      <template v-if="p.solve.gpu">
        <p class="help">
          <span role="status"
            >Last solve: element tangent {{ tangents[p.solve.gpu.tangent] }}, linear solve
            {{ solvers[p.solve.gpu.solver] }}.</span
          ><InfoTip :text="PRECISION" />
        </p>
        <ul v-if="p.solve.gpu.fallback" class="warnings" aria-label="GPU warnings">
          <li>{{ p.solve.gpu.fallback }}</li>
        </ul>
      </template>
      <details v-fold="'gpu-advanced'" class="fold">
        <summary>Advanced</summary>
        <div class="overrides">
          <span
            ><label for="gpu-tangent">Element tangent</label
            ><InfoTip
              text="The stiffness of each element at the current shape. The GPU can calculate it."
          /></span>
          <select id="gpu-tangent" v-model="p.gpu.tangent" :disabled="!gpuOn || p.solve.running">
            <option v-for="(text, value) in tangents" :key="value" :value="value">
              {{ text }}
            </option>
          </select>
          <span
            ><label for="gpu-solver">Linear solve</label
            ><InfoTip
              text="Calculates the displacement of all the nodes from the stiffness and the loads."
          /></span>
          <select id="gpu-solver" v-model="p.gpu.solver" :disabled="!gpuOn || p.solve.running">
            <option v-for="(text, value) in solvers" :key="value" :value="value">{{ text }}</option>
          </select>
        </div>
        <p class="help">
          Auto uses the size and the physics of the case. f32 is single precision. Mixed keeps the
          material tangent or the outer solver iterations in double precision.
        </p>
        <div class="overrides">
          <template v-for="tolerance in tolerances" :key="tolerance.key">
            <label :for="tolerance.key">{{ tolerance.label }}</label>
            <span class="row">
              <input
                :id="tolerance.key"
                :value="p[tolerance.key] ?? tolerance.value.toExponential()"
                type="number"
                min="1e-12"
                max="1e-2"
                step="any"
                :disabled="p.solve.running || p[tolerance.key] === null"
                @change="changeOverride(tolerance.key, $event)"
              />
              <label class="mesh-lines">
                <input
                  :checked="p[tolerance.key] === null"
                  type="checkbox"
                  :disabled="p.solve.running"
                  @change="useDefault(tolerance.key, $event, tolerance.value)"
                />
                Use default
              </label>
            </span>
            <p class="help wide">{{ tolerance.help }} Allowed: 1e-12 to 1e-2.</p>
          </template>
        </div>
      </details>
    </div>
  </SubStep>
  <div>
    <p v-if="p.solve.error" class="error" role="alert">{{ p.solve.error }}</p>
    <p v-if="p.bucklingCheck.error" class="error" role="alert">{{ p.bucklingCheck.error }}</p>
    <p v-if="p.modalCheck.error" class="error" role="alert">{{ p.modalCheck.error }}</p>
  </div>
</template>

<style scoped>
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
.mesh {
  justify-self: start;
}
.row .help {
  flex: 1;
}
.overrides {
  display: grid;
  grid-template-columns: auto 1fr;
  align-items: center;
  gap: 8px 10px;
  padding-top: 10px;
  font-size: 14px;
}
.overrides .wide {
  grid-column: 1 / -1;
  margin: 0;
}
.mesh-lines {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
}
.mesh-lines input {
  accent-color: var(--filament);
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
</style>
