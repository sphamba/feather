<script setup lang="ts">
import { computed } from 'vue'
import { DIRECTIONS, FILAMENTS, fmt, PATTERNS, useProjectStore } from '@/stores/project'
import SegmentedControl from '../SegmentedControl.vue'

const p = useProjectStore()
const directions = DIRECTIONS.map((d) => [d, d] as const)
const selected = computed(() => FILAMENTS.find((f) => f.id === p.filament))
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
    <p class="help">Direction from the print bed to the nozzle, in the usage axes.</p>
    <SegmentedControl v-model="p.direction" :options="directions" label="Print direction" />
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
