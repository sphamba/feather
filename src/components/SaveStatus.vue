<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useId, useTemplateRef, watch } from 'vue'
import { downloadStudy, sizeText, storageUse } from '@/files'
import { useProjectStore } from '@/stores/project'

const p = useProjectStore()
const LABELS = { idle: '', saving: 'Saving', saved: 'Saved', failed: 'Not saved' }
const id = useId()
const root = useTemplateRef<HTMLElement>('root')
const button = useTemplateRef<HTMLButtonElement>('button')
const tip = useTemplateRef<HTMLElement>('tip')
const hover = ref(false)
const focus = ref(false)
const pinned = ref(false)
const open = computed(() => hover.value || focus.value || pinned.value)
const position = ref({ right: 0, top: 0 })
const storage = ref('')

const time = (date: number) =>
  new Date(date).toLocaleTimeString('en-GB', {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  })

function close() {
  hover.value = focus.value = pinned.value = false
}
function toggle() {
  if (pinned.value) close()
  else pinned.value = true
}

let leave: ReturnType<typeof setTimeout> | undefined
function pointer(event: PointerEvent, inside: boolean) {
  if (event.pointerType !== 'mouse') return
  clearTimeout(leave)
  if (inside) hover.value = true
  else leave = setTimeout(() => (hover.value = false), 200)
}

function place() {
  const anchor = button.value?.getBoundingClientRect()
  if (!anchor) return
  const height = tip.value?.offsetHeight ?? 0
  position.value = {
    right: Math.max(8, innerWidth - anchor.right),
    top:
      anchor.bottom + 6 + height <= innerHeight
        ? anchor.bottom + 6
        : Math.max(8, anchor.top - 6 - height),
  }
}

function onPointerDown(event: PointerEvent) {
  if (!root.value?.contains(event.target as Node)) close()
}

let listeners: AbortController | undefined
watch(open, async (value) => {
  listeners?.abort()
  listeners = undefined
  if (!value) return tip.value?.hidePopover?.()
  listeners = new AbortController()
  const { signal } = listeners
  document.addEventListener('pointerdown', onPointerDown, { signal })
  document.addEventListener('keydown', (event) => event.key === 'Escape' && close(), { signal })
  addEventListener('scroll', place, { capture: true, signal })
  addEventListener('resize', place, { signal })
  tip.value?.showPopover?.()
  await nextTick()
  place()
  storage.value = await storageUse()
})
onBeforeUnmount(() => {
  listeners?.abort()
  clearTimeout(leave)
})
</script>

<template>
  <div
    v-if="p.saveStatus !== 'idle'"
    ref="root"
    class="save-status"
    @pointerenter="pointer($event, true)"
    @pointerleave="pointer($event, false)"
    @focusin="focus = true"
    @focusout="focus = root?.contains($event.relatedTarget as Node) ?? false"
  >
    <div role="status" aria-live="polite" aria-label="Save status">
      <button
        ref="button"
        type="button"
        :class="p.saveStatus"
        :aria-describedby="id"
        @click="toggle"
      >
        <svg
          viewBox="0 0 24 24"
          aria-hidden="true"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <path v-if="p.saveStatus === 'saved'" d="M5 12.5l4.5 4.5L19 7.5" />
          <path v-else-if="p.saveStatus === 'saving'" class="arc" d="M12 4a8 8 0 1 0 8 8" />
          <path v-else d="M12 4 2.5 20h19zM12 10v4M12 17v.01" />
        </svg>
        {{ LABELS[p.saveStatus] }}
      </button>
    </div>
    <div
      :id="id"
      ref="tip"
      popover="manual"
      class="save-info"
      :style="{ right: `${position.right}px`, top: `${position.top}px` }"
    >
      <template v-if="p.saveStatus === 'failed'">
        <p>
          The browser cannot save the study, for example because the browser or the disk has no more
          space. The browser keeps the last saved version.
        </p>
        <p class="error">{{ p.saveError }}</p>
        <p>To keep the changes, download the .fea file.</p>
        <p v-if="p.retryAt">The next try is at {{ time(p.retryAt) }}.</p>
        <button type="button" class="download" @click="downloadStudy(p)">Download .fea</button>
      </template>
      <dl>
        <template v-if="p.savedAt">
          <dt>Last save</dt>
          <dd>{{ time(p.savedAt) }}</dd>
          <dt>Study file</dt>
          <dd>{{ sizeText(p.savedSize) }}</dd>
        </template>
        <template v-if="storage">
          <dt>Browser storage</dt>
          <dd>{{ storage }}</dd>
        </template>
      </dl>
    </div>
  </div>
</template>

<style scoped>
button {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 3px 8px 3px 6px;
  border: 1px solid transparent;
  border-radius: 999px;
  background: transparent;
  color: var(--muted);
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
}
button:hover,
button:focus-visible {
  border-color: var(--line);
}
svg {
  width: 16px;
  height: 16px;
}
.saved svg {
  color: var(--safe);
}
.saving svg {
  color: var(--filament);
}
.failed {
  color: var(--fail);
}
@media (prefers-reduced-motion: no-preference) {
  .arc {
    transform-origin: 12px 12px;
    animation: spin 0.8s linear infinite;
  }
}
.save-info {
  position: fixed;
  inset: auto;
  margin: 0;
  width: max-content;
  max-width: min(280px, calc(100vw - 16px));
  padding: 8px 10px;
  border: 0;
  border-radius: 8px;
  background: var(--ink);
  box-shadow: 0 6px 18px rgb(24 33 43 / 18%);
  color: #fff;
  font-size: 13px;
  line-height: 1.4;
}
.save-info p {
  margin: 0 0 6px;
}
.save-info .error {
  font-family: ui-monospace, monospace;
  font-size: 12px;
}
dl {
  display: grid;
  grid-template-columns: auto auto;
  gap: 2px 12px;
  margin: 0;
}
dt {
  opacity: 0.75;
}
dd {
  margin: 0;
  text-align: right;
}
.download {
  margin: 0 0 8px;
  border-color: #fff;
  color: #fff;
}
</style>
