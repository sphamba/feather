<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import LineChart from '@/components/LineChart.vue'
import TurnControls from '@/components/TurnControls.vue'
import { materialCurves } from '@/material-chart'
import { meanNormal, placeOnPlate, plateSize } from '@/mesh'
import { FILAMENTS, fmt, UNITS, useProjectStore, type MaterialKey } from '@/stores/project'
import { Viewer } from '@/viewer/viewer'

type Vector = [number, number, number]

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
  { key: 'density' as MaterialKey, label: 'Density (kg/m³)', min: 1, max: 25000 },
  { key: 'yield' as MaterialKey, label: 'Yield stress (MPa)', min: 0.1, max: 10000 },
  { key: 'hardening' as MaterialKey, label: 'Hardening modulus (MPa)', min: 0, max: 100000 },
  { key: 'strengthXY' as MaterialKey, label: 'In-plane strength (MPa)', min: 0.1, max: 10000 },
  { key: 'strengthZ' as MaterialKey, label: 'Layer strength (MPa)', min: 0.1, max: 10000 },
] as const
const selected = computed(() => FILAMENT_BUTTONS.find((f) => f.id === p.filament))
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
    key === 'nu' && Number.isFinite(value) && value >= 0.5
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

const canvas = useTemplateRef('canvas')
const hover = ref<number | null>(null)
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
let current = [...p.printDirection] as Vector
const reduced = window.matchMedia('(prefers-reduced-motion: reduce)')

function show(direction: Vector, preserveCamera = true) {
  if (p.part) viewer?.setMesh(placeOnPlate(p.part.mesh, direction), preserveCamera)
}

function turnDirection(a: Vector, b: Vector, t: number): Vector {
  if (t === 1) return b
  const dot = a.reduce((sum, value, axis) => sum + value * b[axis]!, 0)
  if (dot < -0.9999) {
    const cross: Vector = Math.abs(a[0]) < 0.9 ? [0, -a[2], a[1]] : [a[2], 0, -a[0]]
    const length = Math.hypot(...cross)
    return a.map(
      (value, axis) =>
        value * Math.cos(Math.PI * t) + (cross[axis]! / length) * Math.sin(Math.PI * t),
    ) as Vector
  }
  const vector = a.map((value, axis) => value * (1 - t) + b[axis]! * t) as Vector
  const length = Math.hypot(...vector) || 1
  return vector.map((value) => value / length) as Vector
}

function updateLayers() {
  viewer?.setLayers(1, p.printDirection, p.lineWidth / UNITS[p.unit])
}

onMounted(() => {
  viewer = new Viewer(
    canvas.value!,
    (target) => {
      if (target?.type === 'face') p.setPrintFace(target.id)
    },
    () => {},
    {
      plate: true,
      onHover: (target) => (hover.value = target?.type === 'face' ? target.id : null),
    },
  )
  viewer.setPlate(plateCm.value * 10)
  viewer.setPicking(true)
  show(current, false)
  updateLayers()
})
onBeforeUnmount(() => {
  cancelAnimationFrame(frame)
  viewer?.dispose()
})
watch(
  () => p.part?.mesh,
  () => {
    cancelAnimationFrame(frame)
    current = [...p.printDirection]
    show(current, false)
  },
)
watch(plateCm, (size) => viewer?.setPlate(size * 10))
watch(() => [p.lineWidth, p.unit] as const, updateLayers)
watch(
  () => p.printDirection,
  (value) => {
    cancelAnimationFrame(frame)
    const start = [...current] as Vector
    const end = [...value] as Vector
    if (reduced.matches) {
      current = end
      show(current)
      return
    }
    const began = performance.now()
    const animate = (now: number) => {
      const t = Math.min(1, (now - began) / 300)
      current = turnDirection(start, end, t)
      show(current)
      if (t < 1) frame = requestAnimationFrame(animate)
    }
    frame = requestAnimationFrame(animate)
  },
)
</script>

<template>
  <div class="field">
    <span class="label">Filament</span>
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
    <p class="help">{{ p.filament }}: {{ selected?.note }}</p>

    <details class="material-fields">
      <summary>Material values</summary>
      <p class="help">Preset source: {{ selected?.source }}</p>
      <LineChart class="material-chart" v-bind="chart" />
      <p class="help">
        Solid filament model. Infill is not included. The plastic branch is used only when the
        Plasticity switch in the Solve step is on.
      </p>
      <div class="material-grid">
        <label v-for="field in MATERIAL_FIELDS" :key="field.key">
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
      </p>
    </details>
  </div>
  <div class="field">
    <span class="label">Print direction</span>
    <p class="help">Click a face to put it on the plate. Drag to turn the view.</p>
    <div class="plate-scene">
      <canvas ref="canvas" aria-hidden="true" />
      <p v-if="hoverText" class="plate-hover">{{ hoverText }}</p>
    </div>
    <TurnControls @turn="p.turnPrint" />
  </div>
  <div class="field">
    <label class="label" for="infill">Infill</label>
    <div class="row">
      <input id="infill" v-model.number="p.infill" type="range" min="5" max="100" />
      <output for="infill">{{ p.infill }} %</output>
    </div>
  </div>
  <div class="field">
    <span class="label">Walls</span>
    <div class="row">
      <div class="stepper">
        <button aria-label="Fewer walls" :disabled="p.walls <= 1" @click="p.walls--">−</button>
        <span>{{ p.walls }}</span>
        <button aria-label="More walls" :disabled="p.walls >= 10" @click="p.walls++">+</button>
      </div>
      <label class="help" for="line">walls of</label>
      <input id="line" v-model.number="p.lineWidth" type="number" min="0.1" max="2" step="0.05" />
      <span class="help">mm</span>
      <b class="total">{{ fmt(p.wallThickness) }} mm</b>
    </div>
    <p class="help">
      Use the values from your slicer. Walls also include the top and bottom layers.
    </p>
  </div>
</template>

<style scoped>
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
.material-fields {
  border-top: 1px solid var(--soft);
  padding-top: 10px;
}
.material-fields summary {
  cursor: pointer;
  font-size: 14px;
  font-weight: 600;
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
