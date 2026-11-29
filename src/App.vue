<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import { useProjectStore } from '@/stores/project'
import AppDialog from './components/AppDialog.vue'
import StepTimeline from './components/StepTimeline.vue'
import StepSection from './components/StepSection.vue'
import ViewPort from './components/ViewPort.vue'

const p = useProjectStore()
const PEEK_HEIGHT = 114
const media = window.matchMedia('(max-width: 959.98px)')
const mobile = ref(media.matches)
const open = ref(false)
const dragging = ref(false)
const dragOffset = ref<number | null>(null)
const resultsPicking = ref(false)
const picking = computed(
  () => (p.step === 2 && p.editingFeatures) || (p.step === 4 && resultsPicking.value),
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

function finishPicking() {
  if (p.editingFeatures) p.toggleFeatureEditing()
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
  <main class="shell">
    <ViewPort class="view" :inert="mobile && open && !picking ? true : undefined" />
    <div class="brand" :inert="mobile && open && !picking ? true : undefined">
      <svg viewBox="-1 1 24 24" aria-hidden="true">
        <defs>
          <mask
            id="feather-logo-cutouts"
            x="-1"
            y="1"
            width="24"
            height="24"
            maskUnits="userSpaceOnUse"
          >
            <rect x="-1" y="1" width="24" height="24" fill="#fff" />
            <path
              d="M5 19L18.125 5.875"
              fill="none"
              stroke="#000"
              stroke-width="1.5"
              stroke-linecap="round"
            />
            <path
              d="M10 14L8.191 10.383M15 9L18.038 10.519"
              fill="none"
              stroke="#000"
              stroke-width="1.5"
              stroke-linecap="butt"
            />
          </mask>
        </defs>
        <path
          d="M4 20C6 11 11 5 20 4C19 12 14 18 4 20Z"
          fill="#2747d8"
          stroke="none"
          mask="url(#feather-logo-cutouts)"
        />
        <path
          d="M2 22L5 19"
          fill="none"
          stroke="#2747d8"
          stroke-width="1.5"
          stroke-linecap="butt"
        />
      </svg>
      <h1>Feather</h1>
    </div>
    <div
      v-if="mobile && open && !picking"
      class="backdrop"
      aria-hidden="true"
      @click="setOpen(false)"
    />
    <aside
      id="step-drawer"
      ref="drawer"
      class="drawer"
      :class="{ open, dragging }"
      :style="dragOffset === null ? undefined : { transform: `translateY(${dragOffset}px)` }"
      :role="mobile && open && !picking ? 'dialog' : undefined"
      :aria-modal="mobile && open && !picking ? 'true' : undefined"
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
        <StepTimeline :peek="mobile && !open" />
      </nav>
      <div id="drawer-content" class="drawer-content" :inert="mobile && !open ? true : undefined">
        <StepSection :picking="mobile && picking" @done-picking="finishPicking" />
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
  pointer-events: none;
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
