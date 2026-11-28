<script lang="ts">
import type { StudyEntry as ConvergenceEntry } from '@/stores/project'

function niceStep(value: number) {
  const power = 10 ** Math.floor(Math.log10(value))
  const fraction = value / power
  return (fraction <= 1 ? 1 : fraction <= 2 ? 2 : fraction <= 5 ? 5 : 10) * power
}

export function chartTicks(min: number, max: number): number[] {
  if (!Number.isFinite(min) || !Number.isFinite(max)) return [0, 1]
  if (max < min) [min, max] = [max, min]
  if (max === min) max = min + 1
  const step = niceStep((max - min) / 4)
  const start = Math.floor(min / step) * step
  const end = Math.ceil(max / step) * step
  return Array.from({ length: Math.round((end - start) / step) + 1 }, (_, index) =>
    Number((start + index * step).toPrecision(12)),
  )
}

export function logTicks(min: number, max: number): number[] {
  if (min <= 0 || max < min || !Number.isFinite(min) || !Number.isFinite(max)) return []
  const powers = Array.from(
    { length: Math.max(0, Math.floor(Math.log10(max)) - Math.ceil(Math.log10(min)) + 1) },
    (_, index) => 10 ** (Math.ceil(Math.log10(min)) + index),
  )
  return powers.length >= 2 ? powers : [...new Set([min, ...powers, max])]
}

function change(entry: ConvergenceEntry, previous: ConvergenceEntry) {
  return previous.stress === 0
    ? entry.stress === 0
      ? 0
      : Infinity
    : ((entry.stress - previous.stress) / Math.abs(previous.stress)) * 100
}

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
    ? 'The stress increases with each refinement. The weak point is probably a sharp corner. The real value is lower.'
    : 'Refine again to check the convergence.'
}
</script>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { fmt, type StudyEntry } from '@/stores/project'

const props = defineProps<{ entries: StudyEntry[] }>()
const panel = ref<HTMLDivElement | null>(null)
const width = ref(360)
let observer: ResizeObserver | undefined

onMounted(() => {
  const resize = () => {
    width.value = Math.round(panel.value?.clientWidth || 360)
  }
  resize()
  if (typeof ResizeObserver !== 'undefined' && panel.value) {
    observer = new ResizeObserver(resize)
    observer.observe(panel.value)
  }
})
onUnmounted(() => observer?.disconnect())

const left = 58
const right = 10
const top = 8
const bottom = 38
const xTicks = computed(() =>
  logTicks(props.entries[0]!.tets, props.entries[props.entries.length - 1]!.tets),
)
const yTicks = computed(() =>
  chartTicks(
    Math.min(...props.entries.map((entry) => entry.stress)),
    Math.max(...props.entries.map((entry) => entry.stress)),
  ),
)
const x = (tets: number) => {
  const min = Math.log10(props.entries[0]!.tets)
  const max = Math.log10(props.entries[props.entries.length - 1]!.tets)
  const fraction = max === min ? 0.5 : (Math.log10(tets) - min) / (max - min)
  return left + fraction * Math.max(1, width.value - left - right)
}
const y = (stress: number) => {
  const min = yTicks.value[0]!
  const max = yTicks.value[yTicks.value.length - 1]!
  return top + ((max - stress) / (max - min)) * (160 - top - bottom)
}
const points = computed(() =>
  props.entries.map((entry) => `${x(entry.tets)},${y(entry.stress)}`).join(' '),
)
const lastChange = computed(() =>
  change(props.entries[props.entries.length - 1]!, props.entries[props.entries.length - 2]!),
)
const changeText = computed(
  () => `${lastChange.value >= 0 ? '+' : ''}${lastChange.value.toFixed(1)}`,
)
const summary = computed(() => `Change from the previous mesh: ${changeText.value} %.`)
const verdict = computed(() => convergenceVerdict(props.entries))
const short = (value: number) =>
  value >= 1e6 ? `${fmt(value / 1e6)}M` : value >= 1e3 ? `${fmt(value / 1e3)}k` : fmt(value)
</script>

<template>
  <div ref="panel" class="convergence">
    <svg
      :viewBox="`0 0 ${width} 160`"
      width="100%"
      height="160"
      role="img"
      :aria-label="`${summary} ${verdict}`"
    >
      <line
        v-for="tick in yTicks"
        :key="`y-${tick}`"
        :x1="left"
        :x2="width - right"
        :y1="y(tick)"
        :y2="y(tick)"
        stroke="var(--line)"
      />
      <line
        v-for="tick in xTicks"
        :key="`x-${tick}`"
        :x1="x(tick)"
        :x2="x(tick)"
        :y1="top"
        :y2="160 - bottom"
        stroke="var(--line)"
      />
      <text
        v-for="tick in yTicks"
        :key="`ylabel-${tick}`"
        :x="left - 7"
        :y="y(tick) + 3"
        text-anchor="end"
      >
        {{ fmt(tick) }}
      </text>
      <text
        v-for="tick in xTicks"
        :key="`xlabel-${tick}`"
        :x="x(tick)"
        :y="160 - bottom + 14"
        text-anchor="middle"
      >
        {{ short(tick) }}
      </text>
      <text :x="left + (width - left - right) / 2" y="155" text-anchor="middle">
        Tetrahedra (log scale)
      </text>
      <text transform="translate(11 65) rotate(-90)" text-anchor="middle">
        Stress at the weak point (MPa)
      </text>
      <polyline :points="points" fill="none" stroke="var(--ink)" stroke-width="1.5" />
      <circle
        v-for="(entry, index) in entries"
        :key="index"
        :cx="x(entry.tets)"
        :cy="y(entry.stress)"
        :r="index === entries.length - 1 ? 4 : 3"
        :fill="entry.moved ? 'var(--panel)' : 'var(--ink)'"
        stroke="var(--ink)"
        stroke-width="1.5"
        :data-moved="entry.moved ? 'true' : undefined"
      >
        <title>
          {{ fmt(entry.tets) }} tetrahedra, {{ fmt(entry.stress) }} MPa, safety factor
          {{ fmt(entry.safetyFactor) }}
        </title>
      </circle>
    </svg>
    <p class="help">{{ summary }}</p>
    <p class="verdict">{{ verdict }}</p>
    <table class="sr-only">
      <caption>
        Convergence study
      </caption>
      <thead>
        <tr>
          <th>Tetrahedra</th>
          <th>Nodes</th>
          <th>Stress (MPa)</th>
          <th>Safety factor</th>
          <th>Weak point moved</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="(entry, index) in entries" :key="index">
          <td>{{ entry.tets }}</td>
          <td>{{ entry.nodes }}</td>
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
svg {
  display: block;
  overflow: visible;
}
text {
  fill: var(--muted);
  font-size: 9px;
}
.verdict {
  font-size: 13px;
  line-height: 1.45;
}
</style>
