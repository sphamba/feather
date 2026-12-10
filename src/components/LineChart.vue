<script lang="ts">
export interface ChartPoint {
  x: number
  y: number
  title?: string
}
export interface ChartSeries {
  label?: string
  color: string
  dash?: string
  points: ChartPoint[]
}
export interface ChartReference {
  value: number
  label: string
  color: string
  align?: 'start' | 'end'
}
export interface ChartMarker extends ChartPoint {
  label?: string
  color?: string
  radius?: number
  hollow?: boolean
  attributes?: Record<string, string | undefined>
}
export interface ChartAxis {
  min: number
  max: number
  ticks: number[]
  title: string
  scale?: 'linear' | 'log'
  format: (value: number) => string
}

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

/**
 * The nearest point to (x, y) on the polylines, as the line index and the point index plus the segment fraction.
 * With `near`, the points within `tolerance` of the nearest distance give the one with the position nearest to `near`.
 */
export function nearestOnPolylines(
  lines: [number, number][][],
  x: number,
  y: number,
  only?: number,
  near?: number,
  tolerance = 4,
) {
  const candidates = lines.flatMap((points, line) =>
    only !== undefined && line !== only
      ? []
      : points.map(([ax, ay], index) => {
          const [bx, by] = points[index + 1] ?? [ax, ay]
          const [dx, dy] = [bx - ax, by - ay]
          const length = dx * dx + dy * dy
          const t = length ? Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / length)) : 0
          const [px, py] = [ax + t * dx, ay + t * dy]
          return { line, position: index + t, x: px, y: py, distance: Math.hypot(px - x, py - y) }
        }),
  )
  const least = Math.min(...candidates.map((point) => point.distance))
  const cost = (point: (typeof candidates)[number]) =>
    near === undefined
      ? point.distance
      : point.distance <= least + tolerance
        ? Math.abs(point.position - near)
        : Infinity
  return candidates.reduce((best, point) => (cost(point) < cost(best) ? point : best), {
    line: -1,
    position: 0,
    x: 0,
    y: 0,
    distance: Infinity,
  })
}
</script>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, useId } from 'vue'

const props = withDefaults(
  defineProps<{
    x: ChartAxis
    y: ChartAxis
    series: ChartSeries[]
    horizontalLines?: ChartReference[]
    markers?: ChartMarker[]
    height?: number
    ariaLabel: string
    pickable?: boolean
  }>(),
  { horizontalLines: () => [], markers: () => [], height: 160 },
)

const emit = defineEmits<{ pick: [series: number, position: number] }>()

const panel = ref<HTMLDivElement | null>(null)
const width = ref(360)
const clipId = `${useId()}-clip`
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
const plotWidth = computed(() => Math.max(1, width.value - left - right))
const plotHeight = computed(() => props.height - top - bottom)
const labelledSeries = computed(() => props.series.filter((series) => series.label))

function fraction(value: number, axis: ChartAxis) {
  const min = axis.scale === 'log' ? Math.log10(axis.min) : axis.min
  const max = axis.scale === 'log' ? Math.log10(axis.max) : axis.max
  const point = axis.scale === 'log' ? Math.log10(value) : value
  return max === min ? 0.5 : (point - min) / (max - min)
}
const sx = (value: number) => left + fraction(value, props.x) * plotWidth.value
const sy = (value: number) => top + (1 - fraction(value, props.y)) * plotHeight.value
const pointsOf = (series: ChartSeries) =>
  series.points.map((point) => `${sx(point.x)},${sy(point.y)}`).join(' ')

const dragged = ref<{ line: number; position: number } | null>(null)
const hover = ref<ReturnType<typeof nearestOnPolylines> | null>(null)
function nearest(event: PointerEvent, only?: number, near?: number) {
  const box = (event.currentTarget as SVGSVGElement).getBoundingClientRect()
  const lines = props.series.map((series) =>
    series.points.map((point): [number, number] => [sx(point.x), sy(point.y)]),
  )
  return nearestOnPolylines(
    lines,
    ((event.clientX - box.left) * width.value) / box.width,
    ((event.clientY - box.top) * props.height) / box.height,
    only,
    near,
  )
}
function down(event: PointerEvent) {
  if (!props.pickable || event.button) return
  const point = nearest(event)
  if (point.line < 0) return
  ;(event.target as Element).setPointerCapture(event.pointerId)
  dragged.value = { line: point.line, position: point.position }
  hover.value = null
  emit('pick', point.line, point.position)
}
function move(event: PointerEvent) {
  if (!props.pickable) return
  if (dragged.value !== null) {
    const { line, position } = dragged.value
    dragged.value.position = nearest(event, line, position).position
    emit('pick', line, dragged.value.position)
  } else if (event.pointerType === 'mouse') {
    const point = nearest(event)
    hover.value = point.line < 0 ? null : point
  }
}
function out(event: PointerEvent) {
  if (!(event.currentTarget as Element).contains(event.relatedTarget as Node | null))
    hover.value = null
}
</script>

<template>
  <div ref="panel" class="line-chart">
    <svg
      :viewBox="`0 0 ${width} ${height}`"
      width="100%"
      :height="height"
      role="img"
      :aria-label="ariaLabel"
      :class="{ pickable, dragging: dragged !== null }"
      @pointerdown="down"
      @pointermove="move"
      @pointerout="out"
      @lostpointercapture="dragged = null"
    >
      <defs>
        <clipPath :id="clipId">
          <rect :x="left" :y="top" :width="plotWidth" :height="plotHeight" />
        </clipPath>
      </defs>
      <line
        v-for="tick in y.ticks"
        :key="`y-${tick}`"
        :x1="left"
        :x2="width - right"
        :y1="sy(tick)"
        :y2="sy(tick)"
        stroke="var(--line)"
      />
      <line
        v-for="tick in x.ticks"
        :key="`x-${tick}`"
        :x1="sx(tick)"
        :x2="sx(tick)"
        :y1="top"
        :y2="height - bottom"
        stroke="var(--line)"
      />
      <text
        v-for="tick in y.ticks"
        :key="`ylabel-${tick}`"
        :x="left - 7"
        :y="sy(tick) + 3"
        text-anchor="end"
      >
        {{ y.format(tick) }}
      </text>
      <text
        v-for="tick in x.ticks"
        :key="`xlabel-${tick}`"
        :x="sx(tick)"
        :y="height - bottom + 14"
        text-anchor="middle"
      >
        {{ x.format(tick) }}
      </text>
      <text :x="left + plotWidth / 2" :y="height - 5" text-anchor="middle">
        {{ x.title }}
      </text>
      <text :transform="`translate(11 ${top + plotHeight / 2}) rotate(-90)`" text-anchor="middle">
        {{ y.title }}
      </text>
      <g :clip-path="`url(#${clipId})`">
        <polyline
          v-for="(series, index) in series"
          :key="index"
          :points="pointsOf(series)"
          fill="none"
          :stroke="series.color"
          :stroke-dasharray="series.dash"
          stroke-width="1.5"
        />
      </g>
      <line
        v-for="line in horizontalLines"
        :key="`reference-${line.label}`"
        :x1="left"
        :x2="width - right"
        :y1="sy(line.value)"
        :y2="sy(line.value)"
        :stroke="line.color"
        stroke-dasharray="3 3"
      />
      <rect
        v-if="pickable"
        class="pick"
        :x="left"
        :y="top"
        :width="plotWidth"
        :height="plotHeight"
        fill="transparent"
      />
      <circle
        v-if="hover && dragged === null"
        class="preview"
        :cx="hover.x"
        :cy="hover.y"
        r="4"
        :fill="series[hover.line]?.color"
        opacity="0.35"
      />
      <circle
        v-for="(marker, index) in markers"
        :key="index"
        v-bind="marker.attributes"
        :cx="sx(marker.x)"
        :cy="sy(marker.y)"
        :r="marker.radius ?? 3"
        :fill="marker.hollow ? 'var(--panel)' : (marker.color ?? 'var(--ink)')"
        :stroke="marker.color ?? 'var(--ink)'"
        stroke-width="1.5"
      >
        <title v-if="marker.title">{{ marker.title }}</title>
      </circle>
      <text
        v-for="line in horizontalLines"
        :key="`reference-label-${line.label}`"
        :x="line.align === 'end' ? width - right - 4 : left + 4"
        :y="sy(line.value) - 4"
        :text-anchor="line.align === 'end' ? 'end' : 'start'"
      >
        {{ line.label }}
      </text>
      <text
        v-for="(marker, index) in markers.filter((item) => item.label)"
        :key="`marker-label-${index}`"
        :x="sx(marker.x) + 7"
        :y="sy(marker.y) - 7"
      >
        {{ marker.label }}
      </text>
    </svg>
    <div v-if="labelledSeries.length" class="series-key">
      <span v-for="series in labelledSeries" :key="series.label">
        <svg width="24" height="8" aria-hidden="true">
          <line
            x1="0"
            x2="24"
            y1="4"
            y2="4"
            :stroke="series.color"
            :stroke-dasharray="series.dash"
            stroke-width="1.5"
          />
        </svg>
        {{ series.label }}
      </span>
    </div>
  </div>
</template>

<style scoped>
.line-chart {
  display: grid;
  gap: 6px;
}
svg {
  display: block;
  overflow: visible;
  pointer-events: none;
}
circle,
.pick {
  pointer-events: auto;
}
.pickable {
  touch-action: none;
}
.pickable :is(.pick, circle) {
  cursor: grab;
}
.dragging :is(.pick, circle) {
  cursor: grabbing;
}
.preview {
  pointer-events: none;
}
text {
  fill: var(--muted);
  font-size: 9px;
}
.series-key {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 12px;
  color: var(--muted);
  font-size: 11px;
}
.series-key span {
  display: flex;
  align-items: center;
  gap: 4px;
}
</style>
