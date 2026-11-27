<script setup lang="ts">
import { computed } from 'vue'
import { fmt, useProjectStore } from '@/stores/project'
import SegmentedControl from '../SegmentedControl.vue'

const p = useProjectStore()
const fields = [
  ['stress', 'Stress'],
  ['bend', 'Bend'],
] as const
const colorModes = [
  ['continuous', 'Continuous'],
  ['bands', 'Bands'],
] as const
const colorMode = computed<'continuous' | 'bands'>({
  get: () => (p.bands ? 'bands' : 'continuous'),
  set: (value) => {
    p.bands = value === 'bands' ? 10 : 0
  },
})

function clampBands() {
  const value = Math.round(Number(p.bands))
  p.bands = Number.isFinite(value) ? Math.min(20, Math.max(2, value)) : 10
}
</script>

<template>
  <template v-if="p.result">
    <dl class="stats">
      <div>
        <dt>Maximum bend</dt>
        <dd>{{ fmt(p.result.maxBend) }} mm</dd>
      </div>
      <div>
        <dt>Maximum von Mises</dt>
        <dd>{{ fmt(p.result.maxVonMises) }} MPa</dd>
      </div>
    </dl>
    <div class="field">
      <span class="label">Show</span>
      <SegmentedControl v-model="p.field" :options="fields" label="Show" />
      <div class="row">
        <span class="help">Color scale</span>
        <SegmentedControl v-model="colorMode" :options="colorModes" label="Color scale" />
      </div>
      <div v-if="p.bands" class="row">
        <label class="help" for="bands">Number of bands</label>
        <input
          id="bands"
          v-model.number="p.bands"
          type="number"
          min="2"
          max="20"
          step="1"
          @change="clampBands"
        />
      </div>
      <div class="row">
        <label class="help" for="scale">Deformation scale</label>
        <input id="scale" v-model.number="p.scale" type="range" min="1" max="20" />
        <output for="scale">{{ p.scale }}×</output>
      </div>
    </div>
  </template>
</template>

<style scoped>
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
