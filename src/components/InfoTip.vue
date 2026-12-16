<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useId, useTemplateRef, watch } from 'vue'

defineProps<{ text?: string; clock?: boolean }>()

const id = useId()
const button = useTemplateRef<HTMLButtonElement>('button')
const tip = useTemplateRef<HTMLElement>('tip')
const hover = ref(false)
const focus = ref(false)
const pinned = ref(false)
const open = computed(() => hover.value || focus.value || pinned.value)
const position = ref({ left: 0, top: 0 })

function close() {
  hover.value = focus.value = pinned.value = false
}

function toggle() {
  if (pinned.value) close()
  else pinned.value = true
}

function place() {
  const anchor = button.value?.getBoundingClientRect()
  if (!anchor) return
  const width = tip.value?.offsetWidth ?? 0
  const left = anchor.left + anchor.width / 2 - width / 2
  position.value = {
    left: Math.max(8, Math.min(left, innerWidth - width - 8)),
    top: anchor.bottom + 6,
  }
}

function onPointerDown(event: PointerEvent) {
  const target = event.target as Node
  if (!button.value?.contains(target) && !tip.value?.contains(target)) close()
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') close()
}

let listeners: AbortController | undefined
watch(open, async (value) => {
  listeners?.abort()
  listeners = undefined
  if (!value) return
  listeners = new AbortController()
  const { signal } = listeners
  document.addEventListener('pointerdown', onPointerDown, { signal })
  document.addEventListener('keydown', onKeydown, { signal })
  addEventListener('scroll', place, { capture: true, signal })
  addEventListener('resize', place, { signal })
  await nextTick()
  place()
})
onBeforeUnmount(() => listeners?.abort())
</script>

<template>
  <button
    ref="button"
    type="button"
    class="info-tip"
    :aria-label="clock ? 'Slow solve' : 'More information'"
    :aria-describedby="id"
    @pointerenter="$event.pointerType === 'mouse' && (hover = true)"
    @pointerleave="$event.pointerType === 'mouse' && (hover = false)"
    @focus="focus = true"
    @blur="close"
    @click.stop.prevent="toggle"
  >
    <svg
      v-if="clock"
      viewBox="0 0 24 24"
      width="12"
      height="12"
      fill="none"
      stroke="currentColor"
      stroke-width="2.5"
      stroke-linecap="round"
      aria-hidden="true"
    >
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    </svg>
    <template v-else> ? </template>
  </button>
  <Teleport to="body">
    <span
      v-show="open"
      :id="id"
      ref="tip"
      role="tooltip"
      class="info-tip-text"
      :style="{ left: `${position.left}px`, top: `${position.top}px` }"
    >
      {{ clock ? 'The solve takes about 10 times longer.' : text }}
    </span>
  </Teleport>
</template>

<style scoped>
.info-tip {
  display: inline-grid;
  flex: none;
  place-items: center;
  width: 18px;
  height: 18px;
  margin-left: 4px;
  padding: 0;
  border: 1px solid var(--line);
  border-radius: 50%;
  background: var(--panel);
  color: var(--muted);
  font: inherit;
  font-size: 11px;
  font-weight: 700;
  line-height: 1;
  vertical-align: middle;
  cursor: help;
}
.info-tip:hover,
.info-tip:focus-visible {
  border-color: var(--filament);
  color: var(--filament);
}
.info-tip-text {
  position: fixed;
  z-index: 1000;
  max-width: min(260px, calc(100vw - 16px));
  padding: 8px 10px;
  border-radius: 8px;
  background: var(--ink);
  box-shadow: 0 6px 18px rgb(24 33 43 / 18%);
  color: #fff;
  font-size: 13px;
  font-weight: 400;
  line-height: 1.4;
  text-align: left;
  white-space: normal;
}
</style>
