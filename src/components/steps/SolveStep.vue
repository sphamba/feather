<script setup lang="ts">
import { computed, ref } from 'vue'
import { coreCount, setCores } from '@/core'
import { detectCores } from '@/cores'
import { gpuText } from '@/gpu'
import { plural, useProjectStore } from '@/stores/project'
import InfoTip from '../InfoTip.vue'

const p = useProjectStore()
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
  <div class="field" :aria-busy="p.meshing">
    <span class="label">Volume mesh</span>
    <p class="help">Make a solid mesh for the simulation.</p>
    <label class="mesh-lines">
      <input v-model="p.followCurvature" type="checkbox" :disabled="p.meshing" />
      Fine mesh on curved surfaces
    </label>
    <p class="help">Adds nodes on small fillets and curves.</p>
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
    <p v-if="p.meshError" class="error" role="alert">{{ p.meshError }}</p>
    <ul v-if="p.meshWarnings.length" class="warnings" aria-label="Mesh warnings">
      <li v-for="warning in p.meshWarnings" :key="warning">{{ warning }}</li>
    </ul>
  </div>
  <details class="group">
    <summary><b>Physics</b><span>{{ physicsSummary }}</span></summary>
    <div class="field">
      <label class="toggle">
        <input
          :checked="p.largeRotation || p.largeStrain || p.arcLength"
          :disabled="p.largeStrain || p.arcLength"
          type="checkbox"
          role="switch"
          @click="toggleSolveMode($event, 'largeRotation', !p.largeRotation)"
        />
        Large rotations
      </label>
      <p v-if="p.largeStrain" class="help">Large strain includes large rotations.</p>
      <p v-else-if="p.arcLength" class="help">The snap-through path includes large rotations.</p>
      <p v-else class="help">
        Useful for compliant mechanisms and thin flexures that bend a lot. The strain must stay
        small. The solve takes about 10 times longer.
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
        Follow snap-through (arc-length)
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
        Large strain
      </label>
      <p class="help">
        Useful for rubber-like materials that stretch more than 3 %. The solve takes about 10 times
        longer.
      </p>
    </div>
    <div class="field">
      <label class="toggle">
        <input
          :checked="p.plasticity"
          type="checkbox"
          role="switch"
          @click="toggleSolveMode($event, 'plasticity', !p.plasticity)"
        />
        Plasticity
      </label>
      <p class="help">
        Useful for materials that yield and keep a permanent strain. The solve takes about 10 times
        longer.
      </p>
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
  </details>
  <details class="group">
    <summary><b>Extra checks</b><span>{{ checksSummary }}</span></summary>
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
  </details>
  <details class="group">
    <summary>
      <b>Compute</b><span :class="{ warn: computeWarning }">{{ computeSummary }}</span>
    </summary>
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
      <details class="fold">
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
      </details>
    </div>
  </details>
  <div class="field">
    <p v-if="p.solve.error" class="error" role="alert">{{ p.solve.error }}</p>
    <p v-if="p.bucklingCheck.error" class="error" role="alert">{{ p.bucklingCheck.error }}</p>
    <p v-if="p.modalCheck.error" class="error" role="alert">{{ p.modalCheck.error }}</p>
  </div>
</template>

<style scoped>
.group {
  border-top: 1px solid var(--soft);
}
.group > summary {
  display: grid;
  grid-template-columns: 14px 1fr;
  column-gap: 8px;
  padding: 14px 0;
  cursor: pointer;
}
.group > summary::-webkit-details-marker {
  display: none;
}
.group > summary::before {
  content: '›';
  grid-row: span 2;
  color: var(--muted);
  font-size: 18px;
  line-height: 20px;
  text-align: center;
  transition: rotate 0.15s;
}
.group[open] > summary::before {
  rotate: 90deg;
}
.group > summary b {
  font-size: 15px;
}
.group > summary span {
  grid-column: 2;
  color: var(--muted);
  font-size: 13px;
}
.group > summary .warn {
  color: var(--fail);
}
.group > .field:first-of-type {
  border-top: 0;
  padding-top: 0;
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
.mesh {
  justify-self: start;
}
.overrides {
  display: grid;
  grid-template-columns: auto 1fr;
  align-items: center;
  gap: 8px 10px;
  padding-top: 10px;
  font-size: 14px;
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
