<script lang="ts">
import type { StudyEntry as ConvergenceEntry } from '@/stores/project'

export { chartTicks, logTicks } from './LineChart.vue'

function change(entry: ConvergenceEntry, previous: ConvergenceEntry) {
  return previous.stress === 0
    ? entry.stress === 0
      ? 0
      : Infinity
    : ((entry.stress - previous.stress) / Math.abs(previous.stress)) * 100
}

const INCREASES =
  'The stress increases with each refinement. The weak point is probably a sharp corner. The real value is lower.'

export function convergenceVerdict(entries: ConvergenceEntry[]) {
  if (entries.some((entry) => entry.moved))
    return 'The weak point moved. Refine again to check the new point.'
  const lastChange = Math.abs(change(entries[entries.length - 1]!, entries[entries.length - 2]!))
  if (lastChange < 5) return 'The stress converges (less than 5 % change).'
  const increases = entries.every(
    (entry, index) => index === 0 || entry.stress > entries[index - 1]!.stress,
  )
  const changes = entries.slice(1).map((entry, index) => change(entry, entries[index]!))
  const changeDoesNotDecrease = changes.every(
    (value, index) => index === 0 || value >= changes[index - 1]!,
  )
  return entries.length >= 3 && increases && changeDoesNotDecrease
    ? INCREASES
    : 'Refine again to check the convergence.'
}

export function convergenceAdvice(entries: ConvergenceEntry[], plasticity = false) {
  if (convergenceVerdict(entries) !== INCREASES) return ''
  const fillet = 'Add a fillet at this corner in the design.'
  return plasticity
    ? fillet
    : `${fillet} Also turn on Plasticity in the Solve step, so that the material can yield at the corner.`
}
</script>

<script setup lang="ts">
import { computed } from 'vue'
import LineChart, { chartTicks, logTicks } from './LineChart.vue'
import { fmt, plural, type StudyEntry } from '@/stores/project'

const props = defineProps<{ entries: StudyEntry[]; plasticity?: boolean }>()
const lastEntry = () => props.entries[props.entries.length - 1]!
const xTicks = computed(() => logTicks(props.entries[0]!.nodes, lastEntry().nodes))
const yTicks = computed(() =>
  chartTicks(0, Math.max(...props.entries.map((entry) => entry.stress))),
)
const lastChange = computed(() => change(lastEntry(), props.entries[props.entries.length - 2]!))
const changeText = computed(
  () => `${lastChange.value >= 0 ? '+' : ''}${lastChange.value.toFixed(1)}`,
)
const summary = computed(() => `Change from the previous mesh: ${changeText.value} %.`)
const verdict = computed(() => convergenceVerdict(props.entries))
const advice = computed(() => convergenceAdvice(props.entries, props.plasticity))
const short = (value: number) =>
  value >= 1e6 ? `${fmt(value / 1e6)}M` : value >= 1e3 ? `${fmt(value / 1e3)}k` : fmt(value)
const chart = computed(() => ({
  ariaLabel: `${summary.value} ${verdict.value}`,
  x: {
    min: props.entries[0]!.nodes,
    max: lastEntry().nodes,
    ticks: xTicks.value,
    title: 'Nodes (log scale)',
    scale: 'log' as const,
    format: short,
  },
  y: {
    min: 0,
    max: yTicks.value[yTicks.value.length - 1]!,
    ticks: yTicks.value,
    title: 'Stress at the weak point (MPa)',
    format: fmt,
  },
  series: [
    {
      color: 'var(--ink)',
      points: props.entries.map((entry) => ({ x: entry.nodes, y: entry.stress })),
    },
  ],
  markers: props.entries.map((entry, index) => ({
    x: entry.nodes,
    y: entry.stress,
    radius: index === props.entries.length - 1 ? 4 : 3,
    hollow: entry.moved,
    attributes: { 'data-moved': entry.moved ? 'true' : undefined },
    title: `${plural(entry.nodes, 'node')}, ${fmt(entry.stress)} MPa, safety factor ${fmt(entry.safetyFactor)}`,
  })),
}))
</script>

<template>
  <div class="convergence">
    <LineChart v-bind="chart" />
    <p class="help">{{ summary }}</p>
    <p class="verdict">{{ verdict }}</p>
    <p v-if="advice" class="help">{{ advice }}</p>
    <table class="sr-only" aria-label="Convergence study">
      <thead>
        <tr>
          <th>Elements</th>
          <th>Nodes</th>
          <th>Stress (MPa)</th>
          <th>Safety factor</th>
          <th>Weak point moved</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="(entry, index) in entries" :key="index">
          <td>{{ fmt(entry.elements) }}</td>
          <td>{{ fmt(entry.nodes) }}</td>
          <td>{{ fmt(entry.stress) }}</td>
          <td>{{ fmt(entry.safetyFactor) }}</td>
          <td>{{ entry.moved ? 'Yes' : 'No' }}</td>
        </tr>
      </tbody>
    </table>
  </div>
</template>

<style scoped>
.convergence {
  display: grid;
  gap: 6px;
  padding-top: 8px;
}
.verdict {
  font-size: 13px;
  line-height: 1.45;
}
</style>
