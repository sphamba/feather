<script lang="ts">
import { defineAsyncComponent } from 'vue'

const importChunks = () =>
  Promise.all([import('./components/ViewPort.vue'), import('./components/StepSection.vue')])
// A second import() of a loaded chunk can resolve after a paint. A resolved promise does not.
let chunks: ReturnType<typeof importChunks> | undefined
const loadChunks = () =>
  (chunks ??= importChunks().catch((error) => {
    chunks = undefined
    throw error
  }))
const ViewPort = defineAsyncComponent(async () => (await loadChunks())[0])
const StepSection = defineAsyncComponent(async () => (await loadChunks())[1])
</script>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import { setOpenStudyId } from '@/storage'
import { fmt, useProjectStore, verdictClass } from '@/stores/project'
import AppDialog from './components/AppDialog.vue'
import StartPage from './components/StartPage.vue'
import StepTimeline from './components/StepTimeline.vue'

const p = useProjectStore()
const base = import.meta.env.BASE_URL
const home = ref(false)
const PEEK_HEIGHT = 114
const media = window.matchMedia('(max-width: 959.98px)')
const mobile = ref(media.matches)
const open = ref(false)
const dragging = ref(false)
const dragOffset = ref<number | null>(null)
const resultsPicking = ref(false)
const picking = computed(() => p.step === 4 && resultsPicking.value)
const sheet = computed(() => mobile.value && p.pick !== null)
const modal = computed(() => mobile.value && open.value && !picking.value && !sheet.value)
const problems = computed(() => p.supportChecks.filter((check) => !check.ok).length)
const chip = computed(() => mobile.value && p.step === 2 && !!p.part && !sheet.value && !open.value)
const resultChip = computed(
  () => mobile.value && p.step === 4 && !!p.result && !sheet.value && !open.value && !picking.value,
)
const drawer = useTemplateRef<HTMLElement>('drawer')
const handle = useTemplateRef<HTMLButtonElement>('handle')

let suppressClick = false
let drag: {
  id: number
  startY: number
  lastY: number
  lastTime: number
  travel: number
  velocity: number
  moved: boolean
} | null = null

async function setOpen(value: boolean) {
  if (!mobile.value) return
  open.value = value
  dragOffset.value = null
  dragging.value = false
  await nextTick()
  handle.value?.focus()
}

async function showChecks() {
  if (mobile.value) await setOpen(true)
  const checks = document.getElementById('checks') as HTMLDetailsElement | null
  if (checks) checks.open = true
  checks?.scrollIntoView({ block: 'start' })
}

function finishPicking() {
  resultsPicking.value = false
  window.dispatchEvent(new CustomEvent('result-pick-mode', { detail: false }))
  void setOpen(true)
}

function toggleDrawer() {
  if (suppressClick) {
    suppressClick = false
    return
  }
  void setOpen(!open.value)
}

function dragStart(event: PointerEvent) {
  if (!mobile.value || !event.isPrimary || event.button !== 0) return
  const height = drawer.value?.offsetHeight ?? 0
  drag = {
    id: event.pointerId,
    startY: event.clientY,
    lastY: event.clientY,
    lastTime: performance.now(),
    travel: Math.max(1, height - PEEK_HEIGHT),
    velocity: 0,
    moved: false,
  }
  dragging.value = true
  dragOffset.value = open.value ? 0 : Math.max(1, height - PEEK_HEIGHT)
  handle.value?.setPointerCapture(event.pointerId)
}

function dragMove(event: PointerEvent) {
  if (!drag || event.pointerId !== drag.id) return
  const now = performance.now()
  const elapsed = Math.max(1, now - drag.lastTime)
  const currentVelocity = (event.clientY - drag.lastY) / elapsed
  drag.velocity = currentVelocity
  drag.lastY = event.clientY
  drag.lastTime = now
  const delta = event.clientY - drag.startY
  drag.moved ||= Math.abs(delta) > 4
  const base = open.value ? 0 : drag.travel
  dragOffset.value = Math.min(drag.travel, Math.max(0, base + delta))
}

function dragEnd(event: PointerEvent) {
  if (!drag || event.pointerId !== drag.id) return
  const current = drag
  const now = performance.now()
  const elapsed = Math.max(1, now - current.lastTime)
  current.velocity = (event.clientY - current.lastY) / elapsed
  const delta = event.clientY - current.startY
  current.moved ||= Math.abs(delta) > 4
  const base = open.value ? 0 : current.travel
  const offset = Math.min(current.travel, Math.max(0, base + delta))
  const shouldOpen =
    current.velocity < -0.5 ? true : current.velocity > 0.5 ? false : offset < current.travel / 2
  suppressClick = current.moved
  setTimeout(() => (suppressClick = false), 0)
  if (handle.value?.hasPointerCapture(event.pointerId))
    handle.value.releasePointerCapture(event.pointerId)
  drag = null
  void setOpen(shouldOpen)
}

function dragCancel() {
  drag = null
  dragging.value = false
  dragOffset.value = null
}

function onResultPickMode(event: Event) {
  resultsPicking.value = (event as CustomEvent<boolean>).detail
}

function onMediaChange(event: MediaQueryListEvent) {
  mobile.value = event.matches
  open.value = false
  dragCancel()
}

function focusable() {
  if (!drawer.value) return []
  return Array.from(
    drawer.value.querySelectorAll<HTMLElement>(
      'button:not([disabled]), a[href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    ),
  ).filter((element) => element.getClientRects().length > 0 && !element.closest('[inert]'))
}

function onDrawerKeydown(event: KeyboardEvent) {
  if (!mobile.value || !open.value) return
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    void setOpen(false)
    return
  }
  if (picking.value || event.key !== 'Tab') return
  const items = focusable()
  const first = items[0]
  const last = items[items.length - 1]
  if (!first || !last) return
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault()
    first.focus()
  }
}

watch(
  () => p.part,
  (part) => {
    if (part) home.value = false
  },
)
watch(
  () => p.loading,
  (loading) => loading && void loadChunks().catch(console.error),
)
watch(home, (value) => {
  if (value) setOpenStudyId(null)
  else if (p.studyId) setOpenStudyId(p.studyId)
})
watch(picking, async (active) => {
  if (!active || !mobile.value) return
  open.value = false
  dragCancel()
  await nextTick()
  handle.value?.focus()
})
watch(
  () => p.step,
  (step) => {
    if (step !== 4) resultsPicking.value = false
  },
)

onMounted(() => {
  media.addEventListener('change', onMediaChange)
  window.addEventListener('result-pick-mode', onResultPickMode)
})
onBeforeUnmount(() => {
  media.removeEventListener('change', onMediaChange)
  window.removeEventListener('result-pick-mode', onResultPickMode)
})
</script>

<template>
  <StartPage v-if="home || !p.part" @open="home = false" />
  <main v-else class="shell">
    <ViewPort class="view" :inert="modal ? true : undefined" />
    <a
      class="brand"
      :href="base"
      title="Start page"
      :inert="modal ? true : undefined"
      @click.prevent="home = true"
    >
      <svg viewBox="-3.5 5 104 104" aria-hidden="true">
        <defs>
          <clipPath id="feather-logo-clip">
            <path
              d="M86.5 8C76 19 79 36 63 52.5L57.5 55.5L43.5 61.5L58.5 61.8C50 72 38 79.5 25.4 81.4L21.2 89.5L16.5 97L9.5 106C12.5 97 17 86 17.6 78.7C18 66 19 56 20.5 46L27.6 57L26.8 42.5C32 32 38.5 25.5 45.5 18.5L48.2 31L54.5 16C64 11 75 9 86.5 8Z"
            />
          </clipPath>
        </defs>
        <g clip-path="url(#feather-logo-clip)">
          <path
            d="M39 43.2L50.2 31.8M58.5 61.8L43 75M50.2 31.8L56.9 41.5M78.9 21.9L73.9 36.1M17.6 86.4L25.4 81.4M63 52.5L58.5 61.8M29.6 56.5L43.5 61.5M63 52.5L56.9 41.5M43 75L25.4 81.4M76.5 13.3L78.9 21.9M50.2 31.8L62.9 21.8M62.9 21.8L76.5 13.3M62.9 21.8L73.9 36.1M39 43.2L56.9 41.5M73.9 36.1L63 52.5M62.9 21.8L56.9 41.5M17.6 86.4L22.5 70.9M22.5 70.9L29.6 56.5M63 52.5L43.5 61.5M22.5 70.9L43.5 61.5M43.5 61.5L43 75M22.5 70.9L25.4 81.4M76.5 13.3L86.5 8M39 43.2L43.5 61.5M62.9 21.8L78.9 21.9M73.9 36.1L58.5 61.8M73.9 36.1L56.9 41.5M29.6 56.5L39 43.2M43.5 61.5L58.5 61.8M22.5 70.9L43 75M43.5 61.5L56.9 41.5M86.5 8L78.9 21.9"
            fill="none"
            stroke="#2747d8"
            stroke-width="1.8"
            stroke-linecap="round"
          />
          <path
            d="M17.6 86.5C24.3 59.1 39.7 31.2 86.5 8L100 -10H-10V120H30L24.5 83.5Z"
            fill="#2747d8"
          />
        </g>
        <path
          d="M86.5 8C76 19 79 36 63 52.5L57.5 55.5L43.5 61.5L58.5 61.8C50 72 38 79.5 25.4 81.4L21.2 89.5L16.5 97L9.5 106C12.5 97 17 86 17.6 78.7C18 66 19 56 20.5 46L27.6 57L26.8 42.5C32 32 38.5 25.5 45.5 18.5L48.2 31L54.5 16C64 11 75 9 86.5 8Z"
          fill="none"
          stroke="#2747d8"
          stroke-width="3"
          stroke-linejoin="round"
        />
      </svg>
      <h1>FEAther</h1>
    </a>
    <button v-if="chip" type="button" class="chip" :class="{ fail: problems }" @click="showChecks">
      <template v-if="problems">
        {{ problems === 1 ? '1 problem stops' : `${problems} problems stop` }} Solve
      </template>
      <template v-else>✓ Ready · {{ fmt(Math.hypot(...p.totalLoad)) }} N total</template>
    </button>
    <button
      v-if="resultChip"
      type="button"
      class="chip result"
      :class="verdictClass(p.result!.minSafetyFactor)"
      :aria-label="`Minimum safety factor ${fmt(p.result!.minSafetyFactor)}: ${p.verdict}. Open the results.`"
      @click="setOpen(true)"
    >
      SF {{ fmt(p.result!.minSafetyFactor) }} · {{ p.verdict }}
    </button>
    <div v-if="modal" class="backdrop" aria-hidden="true" @click="setOpen(false)" />
    <aside
      v-show="!sheet"
      id="step-drawer"
      ref="drawer"
      class="drawer"
      :class="{ open, dragging }"
      :style="dragOffset === null ? undefined : { transform: `translateY(${dragOffset}px)` }"
      :role="modal ? 'dialog' : undefined"
      :aria-modal="modal ? 'true' : undefined"
      aria-label="Simulation steps"
      @keydown="onDrawerKeydown"
    >
      <div class="peek">
        <button
          ref="handle"
          class="drawer-handle"
          type="button"
          :aria-expanded="mobile && open"
          aria-controls="drawer-content"
          :aria-label="open ? 'Close simulation steps' : 'Open simulation steps'"
          @click="toggleDrawer"
          @pointerdown="dragStart"
          @pointermove="dragMove"
          @pointerup="dragEnd"
          @pointercancel="dragCancel"
        >
          <span aria-hidden="true" />
        </button>
      </div>
      <nav class="timeline-nav" aria-label="Steps">
        <StepTimeline :peek="mobile && !open" @current="open || setOpen(true)" />
      </nav>
      <div id="drawer-content" class="drawer-content" :inert="mobile && !open ? true : undefined">
        <StepSection
          :picking="mobile && picking"
          @done-picking="finishPicking"
          @show-checks="showChecks"
          @home="home = true"
        />
      </div>
    </aside>
  </main>
  <AppDialog />
</template>

<style scoped>
.shell {
  --viewer-bottom-inset: 0px;
  position: relative;
  display: grid;
  grid-template-columns: 430px minmax(0, 1fr);
  height: 100dvh;
  overflow: hidden;
}
.view {
  grid-column: 2;
  min-width: 0;
  min-height: 0;
}
.brand {
  position: absolute;
  z-index: 4;
  top: 20px;
  left: 24px;
  display: flex;
  align-items: center;
  gap: 8px;
  color: inherit;
  text-decoration: none;
}
.brand svg {
  width: 24px;
  height: 24px;
}
h1 {
  font-size: 20px;
  font-weight: 800;
  letter-spacing: -0.02em;
}
.drawer {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  grid-column: 1;
  grid-row: 1;
  min-height: 0;
  padding-top: 64px;
  border-right: 1px solid var(--line);
  background: var(--panel);
}
.drawer-content {
  display: grid;
  min-height: 0;
}
.peek {
  display: none;
}
.timeline-nav {
  position: relative;
  min-width: 0;
}
.backdrop {
  display: none;
}
.chip {
  position: fixed;
  z-index: 10;
  bottom: calc(var(--peek-height) + 12px);
  left: 50%;
  transform: translateX(-50%);
  padding: 6px 14px;
  border: 1px solid color-mix(in srgb, var(--safe) 45%, transparent);
  border-radius: 999px;
  background: var(--panel);
  box-shadow: 0 4px 12px rgb(24 33 43 / 12%);
  color: #157a52;
  font: inherit;
  font-size: 13px;
  font-weight: 600;
  white-space: nowrap;
}
.chip.result {
  top: 11px;
  bottom: auto;
  left: auto;
  right: 16px;
  transform: none;
}
.chip.near {
  border-color: color-mix(in srgb, var(--warn) 60%, transparent);
  color: #8a5f00;
}
.chip.fail {
  border-color: color-mix(in srgb, var(--fail) 45%, transparent);
  color: var(--fail);
}
@media (max-width: 959.98px) {
  .shell {
    --peek-height: 114px;
    --viewer-bottom-inset: var(--peek-height);
    grid-template-columns: 1fr;
  }
  .view {
    grid-column: 1;
    height: 100dvh;
  }
  .brand {
    top: max(14px, env(safe-area-inset-top));
    left: 16px;
    text-shadow:
      0 1px 3px var(--panel),
      0 0 10px var(--panel);
  }
  .brand svg {
    filter: drop-shadow(0 1px 2px var(--panel));
  }
  .backdrop {
    position: fixed;
    z-index: 20;
    inset: 0;
    display: block;
    background: rgb(24 33 43 / 45%);
  }
  .drawer {
    position: fixed;
    z-index: 30;
    right: 0;
    bottom: 0;
    left: 0;
    grid-template-rows: 32px auto minmax(0, 1fr);
    height: 85dvh;
    padding-top: 0;
    overflow: hidden;
    border: 0;
    border-radius: 16px 16px 0 0;
    box-shadow: 0 -12px 30px rgb(24 33 43 / 18%);
    transform: translateY(calc(100% - var(--peek-height)));
    transition: transform 240ms ease-out;
  }
  .drawer.open {
    transform: translateY(0);
  }
  .drawer.dragging {
    transition: none;
  }
  .peek {
    display: block;
    height: 32px;
  }
  .drawer-handle {
    display: grid;
    place-items: center;
    width: 72px;
    height: 32px;
    margin: 0 auto;
    padding: 0;
    border: 0;
    background: transparent;
    touch-action: none;
    -webkit-tap-highlight-color: transparent;
  }
  .drawer-handle:focus:not(:focus-visible) {
    outline: none;
  }
  .drawer-handle span {
    display: block;
    width: 36px;
    height: 4px;
    border-radius: 99px;
    background: var(--line);
  }
}
@media (max-width: 959.98px) and (prefers-reduced-motion: reduce) {
  .drawer {
    transition: none;
  }
}
</style>
