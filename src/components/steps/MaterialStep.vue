<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import { vSliderValue } from '@/ui/slider-value'
import LineChart from '@/components/charts/LineChart.vue'
import TurnControls from '@/components/controls/TurnControls.vue'
import { materialCurves } from '@/ui/material-chart'
import { meanNormal, placeOnPlate, plateSize } from '@/model/mesh'
import { interpolateRotation, partToUsage, type Rotation } from '@/model/orientation'
import { vFold } from '@/study/storage'
import {
  FILAMENTS,
  fmt,
  plural,
  LAYER_HEIGHT,
  UNITS,
  useProjectStore,
  type MaterialKey,
  type PrintOption,
} from '@/stores/project'
import type { GizmoAxis } from '@/viewer/overlay/overlay'
import { Viewer } from '@/viewer/viewer'
import AxesGizmo from '@/components/view/AxesGizmo.vue'
import InfoTip from '@/components/controls/InfoTip.vue'
import SubStep from '@/components/app/SubStep.vue'

const p = useProjectStore()
const FILAMENT_BUTTONS = [
  ...FILAMENTS,
  {
    id: 'Custom',
    color: '#5b6672',
    note: 'Material values edited for this project.',
    source: 'Custom values',
  },
]
const MATERIAL_FIELDS = [
  { key: 'E' as MaterialKey, label: 'Elastic modulus (MPa)', min: 1, max: 100000 },
  { key: 'nu' as MaterialKey, label: 'Poisson ratio', min: 0, max: 0.5 },
  { key: 'Ez' as MaterialKey, label: 'Modulus across layers (MPa)', min: 1, max: 100000 },
  { key: 'nuZ' as MaterialKey, label: 'Poisson ratio across layers', min: 0, max: 0.5 },
  { key: 'Gxz' as MaterialKey, label: 'Shear modulus across layers (MPa)', min: 1, max: 100000 },
  { key: 'density' as MaterialKey, label: 'Density (kg/m³)', min: 1, max: 25000 },
  { key: 'yield' as MaterialKey, label: 'Yield stress (MPa)', min: 0.1, max: 10000 },
  { key: 'hardening' as MaterialKey, label: 'Hardening modulus (MPa)', min: 0, max: 100000 },
  { key: 'strengthXY' as MaterialKey, label: 'In-plane strength (MPa)', min: 0.1, max: 10000 },
  { key: 'strengthZ' as MaterialKey, label: 'Layer strength (MPa)', min: 0.1, max: 10000 },
  { key: 'shearZ' as MaterialKey, label: 'Layer shear strength (MPa)', min: 0.1, max: 10000 },
  { key: 'infillExponent' as MaterialKey, label: 'Infill strength exponent', min: 0.1, max: 5 },
  {
    key: 'infillModulusExponent' as MaterialKey,
    label: 'Infill stiffness exponent',
    min: 0.1,
    max: 5,
  },
] as const
const LAYERED_KEYS: MaterialKey[] = ['Ez', 'nuZ', 'Gxz']
const fields = computed(() =>
  MATERIAL_FIELDS.filter((field) => p.layered || !LAYERED_KEYS.includes(field.key)),
)
const selected = computed(() => FILAMENT_BUTTONS.find((f) => f.id === p.filament))
const factorText = (factor: number) => fmt(factor >= 10 ? Math.round(factor) : factor)
const weaker = computed(() => factorText(1 / p.coreStrength))
const compliant = computed(() => factorText((p.infill / 100) ** -p.material.infillModulusExponent))
const chart = computed(() => {
  const curves = materialCurves(p.material)
  return {
    ariaLabel: `${p.filament} material chart. Elastic modulus ${fmt(p.material.E)} MPa. Yield stress ${fmt(p.material.yield)} MPa. In-plane strength ${fmt(p.material.strengthXY)} MPa. Layer strength ${fmt(p.material.strengthZ)} MPa.`,
    x: {
      min: 0,
      max: curves.xTicks[curves.xTicks.length - 1]!,
      ticks: curves.xTicks,
      title: 'Strain (%)',
      format: fmt,
    },
    y: {
      min: 0,
      max: curves.yTicks[curves.yTicks.length - 1]!,
      ticks: curves.yTicks,
      title: 'Stress (MPa)',
      format: fmt,
    },
    series: [
      { label: 'Solver model', color: 'var(--ink)', points: curves.model },
      {
        label: 'Linear only, Plasticity off',
        color: 'var(--muted)',
        dash: '6 4',
        points: curves.linear,
      },
    ],
    horizontalLines: [
      {
        value: p.material.strengthXY,
        label: 'Strength XY',
        color: 'var(--fail)',
        align: 'start' as const,
      },
      {
        value: p.material.strengthZ,
        label: 'Strength Z',
        color: 'var(--warn)',
        align: 'end' as const,
      },
    ],
    markers: [
      {
        ...curves.yieldPoint,
        radius: 4,
        label: 'Yield',
        title: `Yield: ${fmt(curves.yieldPoint.x)} % strain, ${fmt(curves.yieldPoint.y)} MPa stress`,
      },
    ],
  }
})

function changeMaterial(key: MaterialKey, event: Event) {
  const input = event.target as HTMLInputElement
  const value = input.valueAsNumber
  input.setCustomValidity(
    (key === 'nu' || key === 'nuZ') && Number.isFinite(value) && value >= 0.5
      ? 'Poisson ratio must be less than 0.5.'
      : '',
  )
  if (!Number.isFinite(value) || !input.reportValidity()) {
    input.value = String(p.material[key])
    input.setCustomValidity('')
    return
  }
  p.editMaterial(key, value)
}

function changeLineWidth(event: Event) {
  const input = event.target as HTMLInputElement
  if (input.valueAsNumber > 0) p.lineWidth = input.valueAsNumber
  else if (event.type === 'change') input.value = String(p.lineWidth)
}

const buildText = computed(() => {
  const up = partToUsage(p.printDirection, p.rotation)
  const axis = up.findIndex((value) => Math.abs(value) >= 0.9)
  return axis < 0 ? 'Layers at an angle' : `Layers along ${up[axis]! > 0 ? '+' : '−'}${'XYZ'[axis]}`
})

const canvas = useTemplateRef('canvas')
const scene = useTemplateRef('scene')
const hover = ref<number | null>(null)
const gizmo = ref<GizmoAxis[]>([])
const hoverText = computed(() => {
  if (hover.value === null || !p.part) return ''
  return meanNormal(p.part.mesh, hover.value).flat
    ? 'Click to put this face on the plate.'
    : 'This face is not flat enough to go on the plate.'
})
const plateCm = computed(() =>
  p.part ? plateSize(Math.hypot(...p.part.size) * UNITS[p.unit]) : 20,
)
let viewer: Viewer | undefined
let frame = 0
let current = [...p.printRotation] as Rotation
let turnTime = 300
const reduced = window.matchMedia('(prefers-reduced-motion: reduce)')

function tween(time: number, update: (t: number) => void) {
  return new Promise<void>((done) => {
    const began = performance.now()
    const animate = (now: number) => {
      const t = Math.min(1, (now - began) / time)
      update(t)
      if (t < 1) frame = requestAnimationFrame(animate)
      else done()
    }
    frame = requestAnimationFrame(animate)
  })
}

async function applyPrint(event: Event) {
  const { infill, face } = (event as CustomEvent<PrintOption>).detail
  scene.value?.scrollIntoView({ block: 'center', behavior: reduced.matches ? 'auto' : 'smooth' })
  if (!reduced.matches) {
    const from = p.infill
    await tween(400, (t) => (p.infill = Math.round(from + (infill - from) * t)))
  }
  p.infill = infill
  if (face === null) return
  turnTime = 600
  p.setPrintFace(face)
}

function show(rotation: Rotation, preserveCamera = true) {
  if (p.part) viewer?.setMesh(placeOnPlate(p.part.mesh, rotation), preserveCamera)
}

function updateLayers() {
  viewer?.setLayers(1, p.printDirection, LAYER_HEIGHT / UNITS[p.unit])
}

function updatePlate() {
  const sizeMm = plateCm.value * 10
  viewer?.setPlate(sizeMm / UNITS[p.unit], sizeMm)
}

onMounted(() => {
  viewer = new Viewer(
    canvas.value!,
    (target) => {
      if (target?.type === 'face') p.setPrintFace(target.id)
    },
    {
      plate: true,
      onHover: (target) => (hover.value = target?.type === 'face' ? target.id : null),
      onOverlay: (overlay) => (gizmo.value = overlay?.gizmo ?? []),
    },
  )
  updatePlate()
  viewer.setPicking(true)
  show(current, false)
  updateLayers()
  window.addEventListener('apply-print', applyPrint)
})
onBeforeUnmount(() => {
  window.removeEventListener('apply-print', applyPrint)
  cancelAnimationFrame(frame)
  viewer?.dispose()
})
watch(
  () => p.part?.mesh,
  () => {
    cancelAnimationFrame(frame)
    current = [...p.printRotation]
    show(current, false)
  },
)
watch(() => [plateCm.value, p.unit] as const, updatePlate)
watch(() => [p.lineWidth, p.unit] as const, updateLayers)
watch(
  () => p.printRotation,
  (value) => {
    cancelAnimationFrame(frame)
    const start = [...current] as Rotation
    const end = [...value] as Rotation
    const time = turnTime
    turnTime = 300
    if (reduced.matches) {
      current = end
      show(current)
      return
    }
    void tween(time, (t) => {
      current = interpolateRotation(start, end, t)
      show(current)
    })
  },
)
</script>

<template>
  <SubStep
    sub="filament"
    title="Filament"
    :summary="p.layered ? `${p.filament}, layered` : p.filament"
    open
  >
    <div class="chips" role="group" aria-label="Filament">
      <button
        v-for="f in FILAMENT_BUTTONS"
        :key="f.id"
        :aria-pressed="p.filament === f.id"
        @click="p.filament = f.id"
      >
        <span class="spool" :style="{ background: f.color }" />{{ f.id }}
      </button>
    </div>
    <p class="help">{{ selected?.note }}</p>
    <details v-fold="'material-values'" class="material-fields fold">
      <summary>Material values</summary>
      <p class="help">Preset source: {{ selected?.source }}</p>
      <LineChart class="material-chart" v-bind="chart" />
      <p class="help">
        Solid filament model. Infill is not included. The plastic branch is used only when the
        Plasticity switch in the Solve step is on.
      </p>
      <label class="layered">
        <input v-model="p.layered" type="checkbox" />
        Layered material (stiffer in the layer plane)
      </label>
      <p v-if="p.layered && (p.plasticity || p.largeStrain)" class="help">
        Plasticity and Large strain use the same stiffness in all directions, with the values in the
        layer plane.
      </p>
      <div class="material-grid">
        <label v-for="field in fields" :key="field.key">
          <span>{{ field.label }}</span>
          <input
            :value="p.material[field.key]"
            type="number"
            required
            :min="field.min"
            :max="field.max"
            step="any"
            @change="changeMaterial(field.key, $event)"
          />
        </label>
      </div>
      <p class="help">
        The yield and hardening values apply when Plasticity is on. The other values always apply.
        Infill modulus = E × infill<sup>m</sup>, with m the infill stiffness exponent. Infill
        strength = strength × min(1, 1.32 × infill<sup>n</sup>), with n the infill strength
        exponent.
      </p>
    </details>
  </SubStep>
  <SubStep sub="infill" title="Infill" :summary="`${p.infill} %`" open>
    <template #title>
      <InfoTip
        v-if="p.infill < 100"
        warn
        text="Experimental feature. The simulation models infill less than 100 % as a homogeneous solid with lower stiffness and strength. Use large safety factors."
      />
    </template>
    <div class="row">
      <span class="help"
        ><label for="infill">Infill</label
        ><InfoTip
          text="The fill inside the walls, in percent. Less infill makes the part lighter and weaker."
      /></span>
      <input id="infill" v-model.number="p.infill" type="range" min="5" max="100" step="5" />
      <output v-slider-value for="infill">{{ p.infill }} %</output>
    </div>
    <p v-if="compliant !== '1'" class="help">
      Infill is more compliant than solid walls <b>{{ compliant }}x</b>
    </p>
    <p v-if="weaker !== '1'" class="help">Infill is weaker than solid walls <b>{{ weaker }}x</b></p>
  </SubStep>
  <SubStep
    sub="walls"
    title="Walls"
    :summary="`${plural(p.walls, 'wall')} of ${fmt(p.lineWidth)} mm`"
  >
    <div class="row">
      <div class="stepper">
        <button aria-label="Fewer walls" :disabled="p.walls <= 1" @click="p.walls--">−</button>
        <span>{{ p.walls }}</span>
        <button aria-label="More walls" :disabled="p.walls >= 10" @click="p.walls++">+</button>
      </div>
      <label class="help" for="line">walls of</label>
      <input
        id="line"
        :value="p.lineWidth"
        type="number"
        min="0.1"
        max="2"
        step="0.05"
        @input="changeLineWidth"
        @change="changeLineWidth"
      />
      <span class="help">mm</span>
      <b class="total">{{ fmt(p.wallThickness) }} mm</b>
    </div>
    <p class="help">
      Use the values from your slicer. Walls also include the top and bottom layers.
    </p>
    <p v-if="p.infillBusy" class="help row" role="status">
      <span class="spinner" aria-hidden="true" />Calculating the infill…
    </p>
  </SubStep>
  <SubStep sub="print-direction" title="Print direction" :summary="buildText" open>
    <p class="help">Click a face to put it on the plate. Drag to turn the view.</p>
    <div ref="scene" class="plate-scene">
      <canvas ref="canvas" aria-hidden="true" />
      <p v-if="hoverText" class="plate-hover">{{ hoverText }}</p>
      <AxesGizmo v-if="gizmo.length" :axes="gizmo" />
    </div>
    <TurnControls @turn="p.turnPrint" />
  </SubStep>
</template>

<style scoped>
.row .spinner {
  width: 14px;
  height: 14px;
}
.plate-scene {
  position: relative;
  width: 100%;
  height: 220px;
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: 8px;
  background: var(--paper);
}
.plate-scene canvas {
  width: 100%;
  height: 100%;
  display: block;
  touch-action: none;
}
.plate-hover {
  position: absolute;
  top: 8px;
  left: 8px;
  max-width: calc(100% - 16px);
  padding: 5px 8px;
  border-radius: 6px;
  background: rgba(255, 255, 255, 0.92);
  font-size: 12px;
  pointer-events: none;
}
.chips {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 6px;
}
.chips button {
  border: 1px solid var(--line);
  background: var(--panel);
  border-radius: 999px;
  padding: 6px 8px;
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 14px;
}
.material-chart {
  width: 100%;
  margin-top: 6px;
}
.material-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
  gap: 10px;
  padding-top: 12px;
}
.material-grid label {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  color: var(--muted);
  font-size: 13px;
}
.layered {
  display: flex;
  align-items: center;
  gap: 8px;
  padding-top: 12px;
  font-size: 14px;
}
.layered input {
  accent-color: var(--filament);
}
.material-fields .help {
  margin-top: 10px;
}
.chips button[aria-pressed='true'] {
  border-color: var(--ink);
  box-shadow: inset 0 0 0 1px var(--ink);
  font-weight: 600;
}
.spool {
  width: 12px;
  height: 12px;
  border-radius: 50%;
  flex: none;
  box-shadow: inset 0 0 0 2px rgba(255, 255, 255, 0.45);
}
.stepper {
  display: inline-flex;
  align-items: center;
  border: 1px solid var(--line);
  border-radius: 8px;
}
.stepper button {
  border: 0;
  background: none;
  width: 32px;
  height: 32px;
  font-size: 18px;
}
.stepper span {
  min-width: 2ch;
  text-align: center;
  font-weight: 700;
}
.total {
  margin-left: auto;
}
</style>
