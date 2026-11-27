<script setup lang="ts">
import { fmt, useProjectStore } from '@/stores/project'
import SegmentedControl from '../SegmentedControl.vue'

const p = useProjectStore()
const fields = [
  ['stress', 'Stress'],
  ['bend', 'Bend'],
] as const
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
