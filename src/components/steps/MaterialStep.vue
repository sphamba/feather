<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import { meanNormal, placeOnPlate, plateSize } from '@/mesh'
import { FILAMENTS, fmt, PATTERNS, UNITS, useProjectStore } from '@/stores/project'
import { Viewer } from '@/viewer/viewer'

type Vector = [number, number, number]

const p = useProjectStore()
const selected = computed(() => FILAMENTS.find((f) => f.id === p.filament))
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
        v-for="f in FILAMENTS"
        :key="f.id"
        :aria-pressed="p.filament === f.id"
        @click="p.filament = f.id"
      >
        <span class="spool" :style="{ background: f.color }" />{{ f.id }}
      </button>
    </div>
    <p class="help">{{ p.filament }}: {{ selected?.note }}</p>
    <div class="strengths">
      <label>
        <span>In-plane strength (MPa)</span>
        <input v-model.number="p.strengthXY" type="number" min="0.1" step="0.1" />
      </label>
      <label>
        <span>Layer strength (MPa)</span>
        <input v-model.number="p.strengthZ" type="number" min="0.1" step="0.1" />
      </label>
    </div>
    <p class="help">Preset source: {{ selected?.source }}</p>
  </div>
  <div class="field">
    <span class="label">Print direction</span>
    <p class="help">Click a face to put it on the plate. Drag to turn the view.</p>
    <div class="plate-scene">
      <canvas ref="canvas" aria-hidden="true" />
      <p v-if="hoverText" class="plate-hover">{{ hoverText }}</p>
    </div>
  </div>
  <div class="field">
    <label class="label" for="infill">Infill</label>
    <div class="row">
      <input id="infill" v-model.number="p.infill" type="range" min="5" max="100" />
      <output for="infill">{{ p.infill }} %</output>
    </div>
    <div class="row">
      <label class="help" for="pattern">Pattern</label>
      <select id="pattern" v-model="p.pattern">
        <option v-for="pt in PATTERNS" :key="pt">{{ pt }}</option>
      </select>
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
.strengths {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
}
.strengths label {
  display: grid;
  gap: 4px;
  color: var(--muted);
  font-size: 13px;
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
