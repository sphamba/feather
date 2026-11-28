<script setup lang="ts">
import { computed } from 'vue'
import { fmt, useProjectStore } from '@/stores/project'
import ConvergenceChart from '../ConvergenceChart.vue'
import SegmentedControl from '../SegmentedControl.vue'

const p = useProjectStore()
const fields = [
  ['stress', 'Stress'],
  ['deformation', 'Deformation'],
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
const refineLimited = computed(() => p.meshWarnings.includes('The mesh is at the size limit.'))
const failureText = computed(() => {
  if (!p.result) return ''
  const mode =
    p.result.weakestCause === 'infill'
      ? 'the infill fails'
      : p.result.weakestCause === 'layers'
        ? 'the layers separate'
        : 'the material yields'
  return p.result.minSafetyFactor < 1
    ? `: ${mode}.`
    : `. At ${fmt(p.result.minSafetyFactor)}× the load, ${mode} first.`
})
const safetyClass = computed(() =>
  !p.result || p.result.minSafetyFactor >= 2
    ? 'safe'
    : p.result.minSafetyFactor >= 1
      ? 'near'
      : 'fail',
)
const showWeakPoint = () => window.dispatchEvent(new Event('show-weak-point'))
</script>

<template>
  <template v-if="p.result">
    <div class="field">
      <div class="safety" :class="safetyClass">
        <div class="summary">
          <div>
            <span>Minimum safety factor</span>
            <strong>{{ fmt(p.result.minSafetyFactor) }}×</strong>
          </div>
          <button class="btn ghost small" @click="showWeakPoint">Show</button>
        </div>
        <p><b>{{ p.verdict }}</b>{{ failureText }}</p>
      </div>
      <p v-if="p.outdated" class="help" role="status">Outdated: a new simulation is in progress.</p>
      <dl class="stats">
        <div>
          <dt>Maximum deformation</dt>
          <dd>{{ fmt(p.result.maxDeformation) }} mm</dd>
        </div>
        <div>
          <dt>Maximum von Mises</dt>
          <dd>{{ fmt(p.result.maxVonMises) }} MPa</dd>
        </div>
      </dl>
    </div>
    <div class="field">
      <span class="label">Show</span>
      <SegmentedControl v-model="p.field" :options="fields" label="Show" />
      <div class="row">
        <span class="help">Color scale</span>
        <SegmentedControl v-model="colorMode" :options="colorModes" label="Color scale" />
      </div>
      <div v-if="p.bands" class="row">
        <label class="help" for="bands">Number of bands: {{ p.bands }}</label>
        <input id="bands" v-model.number="p.bands" type="range" min="2" max="20" step="1" />
      </div>
      <div class="row">
        <label class="help" for="scale">Deformation scale</label>
        <input id="scale" v-model.number="p.scale" type="range" min="1" max="20" />
        <output for="scale">{{ p.scale }}×</output>
      </div>
    </div>
    <div class="field">
      <button
        class="btn"
        :disabled="p.meshing || p.solve.running || refineLimited"
        @click="p.refine"
      >
        Refine simulation
      </button>
      <p class="help">
        {{
          refineLimited
            ? 'The mesh is at the size limit.'
            : 'Makes a finer mesh where the stress changes quickly (about 2 × the nodes), then runs the simulation again.'
        }}
      </p>
      <p v-if="p.refinedFrom !== null && p.result" class="help">
        Mesh: {{ fmt(p.result.mesh.nodeCount) }} nodes, was {{ fmt(p.refinedFrom) }} nodes
      </p>
      <ConvergenceChart v-if="p.studyStarted" :entries="p.study" />
    </div>
  </template>
</template>

<style scoped>
.safety {
  display: grid;
  gap: 8px;
  padding: 12px;
  border: 1px solid currentColor;
  border-radius: 10px;
}
.safety.safe {
  color: var(--safe);
}
.safety.near {
  color: var(--warn);
}
.safety.fail {
  color: var(--fail);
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
