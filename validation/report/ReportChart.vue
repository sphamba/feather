<script setup lang="ts">
import { computed, ref } from 'vue'
import LineChart, {
  chartTicks,
  logTicks,
  type ChartMarker,
  type ChartPoint,
} from '@/components/charts/LineChart.vue'
import { fmt, group } from '@/stores/project'

export interface ReportSeries {
  label: string
  color: string
  dash?: string
  points: ChartPoint[]
  markers?: boolean
}

const props = defineProps<{
  series: ReportSeries[]
  x: string
  y: string
  log?: boolean
  labels?: ChartMarker[]
  summary: string
}>()

const hidden = ref(new Set<string>())
const shown = computed(() => props.series.filter((series) => !hidden.value.has(series.label)))
const short = (value: number) =>
  value < 1e-2 || value >= 1e4
    ? value.toExponential(0)
    : group(String(Number(value.toPrecision(2))))

function axis(values: number[], title: string) {
  if (!values.length) values = [1]
  const min = Math.min(...values)
  const max = Math.max(...values)
  if (!props.log) {
    const ticks = chartTicks(Math.min(0, min), max)
    return { min: ticks[0]!, max: ticks[ticks.length - 1]!, ticks, title, format: fmt }
  }
  const range = { min: min / 1.5, max: max * 1.5 }
  return {
    ...range,
    ticks: logTicks(range.min, range.max),
    title,
    scale: 'log' as const,
    format: short,
  }
}

const points = computed(() => shown.value.flatMap((series) => series.points))
const chart = computed(() => ({
  ariaLabel: props.summary,
  height: 240,
  x: axis(
    points.value.map((point) => point.x),
    props.x,
  ),
  y: axis(
    points.value.map((point) => point.y),
    props.y,
  ),
  series: shown.value.map((series) => ({
    color: series.color,
    dash: series.dash,
    points: series.points,
  })),
  markers: [
    ...shown.value
      .filter((series) => series.markers !== false)
      .flatMap((series) => series.points.map((point) => ({ ...point, color: series.color }))),
    ...(props.labels ?? []),
  ],
}))

function toggle(label: string) {
  const next = new Set(hidden.value)
  if (!next.delete(label)) next.add(label)
  hidden.value = next
}
</script>

<template>
  <div class="report-chart">
    <LineChart v-bind="chart" />
    <div class="legend" role="group" aria-label="Series">
      <button
        v-for="item in series"
        :key="item.label"
        type="button"
        class="btn ghost small"
        :aria-pressed="!hidden.has(item.label)"
        @click="toggle(item.label)"
      >
        <svg width="24" height="8" aria-hidden="true">
          <line
            x1="0"
            x2="24"
            y1="4"
            y2="4"
            :stroke="item.color"
            :stroke-dasharray="item.dash"
            stroke-width="2"
          />
        </svg>
        {{ item.label }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.report-chart {
  display: grid;
  gap: 8px;
}
.legend {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 6px;
}
.legend button {
  display: flex;
  align-items: center;
  gap: 4px;
}
.legend button[aria-pressed='false'] {
  color: var(--muted);
  text-decoration: line-through;
  opacity: 0.6;
}
</style>
