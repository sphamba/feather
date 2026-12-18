<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import { openExample } from '@/study/files'
import { openStudyId, setOpenStudyId } from '@/study/storage'
import { partToUsage } from '@/model/orientation'
import { fmt, useProjectStore } from '@/stores/project'
import { findWeakPoints } from '@/stores/logic/safety'
import type { Result } from '@/viewer/render/result'
import type { Viewer } from '@/viewer/viewer'
import ViewPort from '@/components/view/ViewPort.vue'

interface HeroState {
  index: number
  paused: boolean
  ready: boolean
  /** The part of the current step that is done, from 0 to 1. */
  progress: number
}

/** The time of each step, in the order of the captions of the start page. */
const STEP_TIMES = [6, 5, 5, 7, 5, 11]
/** The animation runs SPEED times faster than the times in this file. */
const SPEED = 1.5
const YAW = -65
const PITCH = 25
/** The camera swings by SWING degrees about YAW, with a period of SWING_TIME. */
const SWING = 25
const SWING_TIME = 18
const ZOOM = 1.15
/** Degrees of orbit for each pixel of mouse drag, as in the app. */
const DRAG = 0.46
const HOLD = 1000

const { hero } = defineProps<{ hero: HeroState }>()
const p = useProjectStore()
const view = useTemplateRef('view')
const root = useTemplateRef('root')
const chipEls = useTemplateRef<HTMLElement[]>('chipEls')
const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches
const fading = ref(false)
const dragging = ref(false)
const links = ref<{ i: number; x1: number; y1: number; x2: number; y2: number }[]>([])
const chips = computed(() => [
  p.filament,
  `${p.walls} walls`,
  `${p.infill} % infill`,
  `${fmt(p.lineWidth)} mm lines`,
])
const cam = { yaw: YAW, pitch: PITCH }
let aim: [number, number] | undefined
let drag: { x: number; y: number } | undefined
let hold = 0
let time = 0
let clock = 0
let shown = -1
let last = performance.now()
let frame = 0
let visible = true
let done = new Set<string>()
let anchors: { edges: Float32Array; points: ArrayLike<number>[] } | undefined

const once = (key: string, run: () => void) => done.has(key) || (done.add(key), run())
const ease = (k: number) => k * k * (3 - 2 * k)
const clamp01 = (k: number) => Math.min(1, Math.max(0, k))
const turnOf = (degrees: number) => (((degrees % 360) + 540) % 360) - 180

function enter(index: number) {
  time = 0
  shown = -1
  done = new Set()
  aim = undefined
  links.value = []
  const v = view.value?.viewer()
  v?.setLoad(1)
  v?.setHighlight([])
  p.weakPointCount = 0
  p.showInitialShape = index === 0 || index === 5
  p.showResultMeshLines = index === 0 || index === 5
  p.step = [4, 0, 1, 2, 3, 4][index]!
  if (index === 4) {
    p.showMeshLines = true
    Object.assign(p.slice, { on: true, axis: 'z', flip: false, whole: true, colorBy: 'print' })
    p.slice.offset = p.sliceRange?.[0] ?? 0
  } else if (index === 5) Object.assign(p.slice, { on: false, axis: 'y', flip: true, whole: false })
  else p.slice.on = false
}

function showItem(v: Viewer, kind: 'support' | 'load', t: number, start: number) {
  const item = (kind === 'support' ? p.supports : p.loads)[0]
  if (!item) return
  const { type, ids } = item.target
  if (t > start)
    once(`${kind}-turn`, () => {
      // turnTo gives the angles that show the face. look() then frames the whole part again.
      v.turnTo(item.target)
      aim = v.angles()
      v.look(cam.yaw, cam.pitch, ZOOM)
    })
  if (t > start + 0.6)
    once(`${kind}-face`, () => v.setHighlight(ids.map((id) => ({ type, id, color: kind }))))
  if (t > start + 1.1)
    once(`${kind}-symbol`, () => {
      v.setHighlight([])
      v.setSupportsAndLoads(p.supports, kind === 'load' ? p.loads : [], p.rotation, p.unit)
    })
}

function play(v: Viewer, index: number, t: number) {
  const range = p.sliceRange
  const span = range ? range[1] - range[0] : 0
  if (index === 0) v.setLoad(reduce ? 1 : 0.5 + 0.5 * Math.cos((2 * Math.PI * t) / 3))
  if (index === 3) {
    showItem(v, 'support', t, 0.4)
    showItem(v, 'load', t, 3.4)
  }
  if (index === 4) {
    if (range) p.slice.offset = range[0] + span * ease(clamp01(t / 4))
  }
  if (index === 5 && range) {
    v.setLoad(ease(clamp01(t / 1.5)))
    const outside = range[0] - 0.2 * span
    const weak = p.result && findWeakPoints(p.result as Result, 1, 0)[0]
    const stop = weak ? partToUsage(weak.at, p.rotation)[1] - 1e-3 * span : range[0] + span / 2
    p.slice.on = t > 1.8 && t < 10.4
    p.slice.offset =
      t < 9
        ? outside + (stop - outside) * ease(clamp01((t - 1.8) / 1.4))
        : stop + (outside - stop) * ease(clamp01((t - 9.2) / 1.2))
    p.weakPointCount = t > 3.4 && t < 9 ? 1 : 0
  }
}

/**
 * The points that the line of each chip can end at, as flat part coordinates: the part vertices
 * for the material, the inner edges of the walls, a point in the infill and the faces.
 */
function anchorPoints() {
  const mesh = p.part?.mesh
  const volume = p.volumeMesh
  const edges = p.infillEdges
  if (!mesh || !volume || !edges.length) return
  if (anchors?.edges === edges) return anchors.points
  const middles = new Float32Array(edges.length / 2)
  for (let i = 0; i < middles.length; i++)
    middles[i] = (edges[2 * i - (i % 3)]! + edges[2 * i - (i % 3) + 3]!) / 2
  const { nodes, tets } = volume
  const centers: number[][] = []
  volume.rawCells.forEach((raw, tet) => {
    if (raw === 0 && 4 * tet < tets.length)
      centers.push(
        [0, 1, 2].map(
          (axis) =>
            [0, 1, 2, 3].reduce((sum, k) => sum + nodes[3 * tets[4 * tet + k]! + axis]!, 0) / 4,
        ),
      )
  })
  const mean = [0, 1, 2].map(
    (axis) => centers.reduce((sum, c) => sum + c[axis]!, 0) / centers.length,
  )
  const infill = centers.reduce((best, c) =>
    Math.hypot(...c.map((value, axis) => value - mean[axis]!)) <
    Math.hypot(...best.map((value, axis) => value - mean[axis]!))
      ? c
      : best,
  )
  const { positions, indices } = mesh
  const faces = new Float32Array(indices.length)
  for (let i = 0; i < indices.length; i++)
    faces[i] =
      [0, 1, 2].reduce((sum, k) => sum + positions[3 * indices[i - (i % 3) + k]! + (i % 3)]!, 0) / 3
  anchors = { edges, points: [positions, middles, infill, faces] }
  return anchors.points
}

/** Links each chip to the nearest of its anchor points on the screen. The faces must face the camera. */
function link(v: Viewer) {
  const box = root.value?.getBoundingClientRect()
  const points = anchorPoints()
  const mesh = p.part?.mesh
  if (!box || !chipEls.value || !points || !mesh) return
  const vertices = v.project(mesh.positions)
  const front = (triangle: number) => {
    const [a, b, c] = [0, 1, 2].map((k) => vertices[mesh.indices[3 * triangle + k]!]!)
    return (b!.x - a!.x) * (c!.y - a!.y) - (c!.x - a!.x) * (b!.y - a!.y) < 0
  }
  links.value = chipEls.value.map((element) => {
    const i = Number(element.dataset.i)
    const ends = v.project(points[i]!).filter((_, index) => i !== 3 || front(index))
    const r = element.getBoundingClientRect()
    const [left, top] = [r.left - box.left, r.top - box.top]
    const [x, y] = [left + r.width / 2, top + r.height / 2]
    const end = ends.reduce((best, point) =>
      Math.hypot(point.x - x, point.y - y) < Math.hypot(best.x - x, best.y - y) ? point : best,
    )
    return {
      i,
      x1: Math.max(left, Math.min(left + r.width, end.x)),
      y1: Math.max(top, Math.min(top + r.height, end.y)),
      x2: end.x,
      y2: end.y,
    }
  })
}

function tick(now: number) {
  frame = requestAnimationFrame(tick)
  const dt = (Math.min(now - last, 50) / 1000) * SPEED
  last = now
  const v = view.value?.viewer()
  if (!v || !hero.ready || !visible) return
  const end = STEP_TIMES[hero.index]!
  if (!reduce && !hero.paused && !drag && now > hold) {
    time += dt
    clock += dt
    if (time >= end) {
      hero.index = (hero.index + 1) % STEP_TIMES.length
      return
    }
    const [yaw, pitch] = aim ?? [YAW + SWING * Math.sin((2 * Math.PI * clock) / SWING_TIME), PITCH]
    const k = 1 - Math.exp(-(aim ? 2.5 : 1.2) * dt)
    cam.yaw += turnOf(yaw - cam.yaw) * k
    cam.pitch += (pitch - cam.pitch) * k
  } else if (reduce && aim) [cam.yaw, cam.pitch] = aim
  hero.progress = reduce ? 1 : time / end
  fading.value = hero.index === 0 && time > end - 0.5
  const t = reduce ? end - 0.01 : time
  if (t !== shown) {
    shown = t
    play(v, hero.index, t)
  }
  v.look(cam.yaw, cam.pitch, ZOOM)
  if (hero.index === 2) link(v)
}

function down(e: PointerEvent) {
  if (e.pointerType !== 'mouse' || e.button !== 0) return
  e.preventDefault()
  ;(e.currentTarget as Element).setPointerCapture(e.pointerId)
  drag = { x: e.clientX, y: e.clientY }
  dragging.value = true
}

function move(e: PointerEvent) {
  if (!drag) return
  cam.yaw -= (e.clientX - drag.x) * DRAG
  cam.pitch = Math.max(-89, Math.min(89, cam.pitch + (e.clientY - drag.y) * DRAG))
  drag = { x: e.clientX, y: e.clientY }
  aim = undefined
}

function up() {
  if (!drag) return
  drag = undefined
  dragging.value = false
  hold = performance.now() + HOLD
}

watch(() => hero.index, enter)

const observer = new IntersectionObserver(([e]) => (visible = !!e?.isIntersecting))

onBeforeUnmount(() => {
  cancelAnimationFrame(frame)
  observer.disconnect()
  p.$dispose()
})

onMounted(async () => {
  observer.observe(root.value!)
  frame = requestAnimationFrame(tick)
  const open = openStudyId()
  await openExample(p)
  if (openStudyId() === p.studyId) setOpenStudyId(open)
  // A file dropped on the example opens on the start page, not in this view.
  p.importFile = async () => {}
  if (!p.result) {
    p.step = 3
    await p.runSolve()
  }
  enter(hero.index)
  hero.ready = true
})
</script>

<template>
  <div
    ref="root"
    class="stage"
    :class="{ out: fading, grow: hero.index === 1, dragging }"
    aria-hidden="true"
    @pointerdown="down"
    @pointermove="move"
    @pointerup="up"
    @pointercancel="up"
  >
    <ViewPort ref="view" class="view" manual-symbols />
    <template v-if="hero.ready && hero.index === 2">
      <svg class="links">
        <g v-for="l in links" :key="l.i" :style="{ '--i': l.i }">
          <line :x1="l.x1" :y1="l.y1" :x2="l.x2" :y2="l.y2" />
          <circle :cx="l.x2" :cy="l.y2" r="3" />
        </g>
      </svg>
      <ul class="chips">
        <li v-for="(chip, i) in chips" :key="chip" ref="chipEls" :data-i="i" :style="{ '--i': i }">
          {{ chip }}
        </li>
      </ul>
    </template>
  </div>
</template>

<style scoped>
.stage {
  position: absolute;
  inset: 0;
  cursor: grab;
  user-select: none;
  transition: opacity 250ms ease-in;
}
.stage.dragging {
  cursor: grabbing;
}
.stage.out {
  opacity: 0;
}
.view {
  position: absolute;
  inset: 0;
  min-height: 0;
  background: none;
}
.view,
.view :deep(*) {
  pointer-events: none !important;
}
.view :deep(.legends),
.view :deep(.empty),
.view :deep(.busy),
.view :deep(.gizmo) {
  display: none;
}
.grow {
  animation: grow 600ms cubic-bezier(0.34, 1.56, 0.64, 1);
}
@keyframes grow {
  from {
    opacity: 0;
    transform: scale(0.7);
  }
}
.links {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
}
.links g {
  animation: fade 330ms ease-out both;
  animation-delay: calc(400ms + var(--i) * 300ms);
}
.links line {
  stroke: var(--ink);
  stroke-width: 1.2;
  stroke-dasharray: 4 3;
}
.links circle {
  fill: var(--ink);
  stroke: #fff;
  stroke-width: 2;
}
@keyframes fade {
  from {
    opacity: 0;
  }
}
.chips {
  position: absolute;
  inset: 0;
  margin: 0;
  padding: 0;
  list-style: none;
  pointer-events: none;
}
.chips li {
  position: absolute;
  padding: 6px 12px;
  border: 1px solid var(--line);
  border-radius: 999px;
  background: var(--panel);
  box-shadow: 0 2px 8px rgb(24 33 43 / 8%);
  font-size: 14px;
  font-weight: 600;
  animation: pop 330ms cubic-bezier(0.34, 1.56, 0.64, 1) both;
  animation-delay: calc(400ms + var(--i) * 300ms);
}
.chips li:nth-child(1) {
  left: calc(50% - 300px);
  top: 18%;
}
.chips li:nth-child(2) {
  left: calc(50% + 190px);
  top: 26%;
}
.chips li:nth-child(3) {
  left: calc(50% - 320px);
  top: 64%;
}
.chips li:nth-child(4) {
  left: calc(50% + 170px);
  top: 72%;
}
@keyframes pop {
  from {
    opacity: 0;
    transform: scale(0.6);
  }
}
@media (max-width: 959.98px) {
  .chips li {
    font-size: 12px;
    padding: 4px 9px;
  }
  .chips li:nth-child(odd) {
    left: 4%;
  }
  .chips li:nth-child(even) {
    left: auto;
    right: 4%;
  }
}
@media (prefers-reduced-motion: reduce) {
  .stage {
    transition: none;
  }
  .grow,
  .chips li,
  .links g {
    animation: none;
  }
}
</style>
