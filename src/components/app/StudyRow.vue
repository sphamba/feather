<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useTemplateRef, watch } from 'vue'
import { fmt } from '@/stores/project'
import type { StudyRecord } from '@/study/storage'
import { resultColorMap } from '@/viewer/render/result'

const props = defineProps<{ study: StudyRecord; loading?: boolean }>()
const emit = defineEmits<{
  open: []
  download: []
  duplicate: []
  rename: [name: string]
  delete: []
}>()

const SAFETY = resultColorMap('safetyFactor')
const menu = ref(false)
const renaming = ref(false)
const more = useTemplateRef<HTMLButtonElement>('more')
const items = useTemplateRef<HTMLDivElement>('items')
const input = useTemplateRef<HTMLInputElement>('input')
const nameButton = useTemplateRef<HTMLButtonElement>('nameButton')
const actions = useTemplateRef<HTMLDivElement>('actions')

const outside = (event: PointerEvent) =>
  actions.value?.contains(event.target as Node) || (menu.value = false)
watch(menu, (open) =>
  open ? addEventListener('pointerdown', outside) : removeEventListener('pointerdown', outside),
)
onBeforeUnmount(() => removeEventListener('pointerdown', outside))

const summary = computed(() => props.study.summary)
const color = computed(() => {
  const i = Math.min(255, Math.floor(Math.min(1, 1 / (1.5 * (summary.value.safety ?? 1))) * 256))
  return `rgb(${SAFETY[i * 3]}, ${SAFETY[i * 3 + 1]}, ${SAFETY[i * 3 + 2]})`
})
const date = computed(() => {
  const date = new Date(props.study.date)
  const now = new Date()
  if (date.toDateString() === now.toDateString())
    return `Today ${date.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })}`
  return date.toLocaleDateString('en-GB', {
    day: 'numeric',
    month: 'short',
    year: date.getFullYear() === now.getFullYear() ? undefined : 'numeric',
  })
})

const menuItems = () => [...(items.value?.querySelectorAll('button') ?? [])]

async function openMenu() {
  menu.value = true
  await nextTick()
  items.value?.showPopover?.()
  items.value?.scrollIntoView?.({ block: 'nearest' })
  menuItems()[0]?.focus()
}
function closeMenu(focus = true) {
  menu.value = false
  if (focus) more.value?.focus()
}
function menuKey(event: KeyboardEvent) {
  const list = menuItems()
  const index = list.indexOf(document.activeElement as HTMLButtonElement)
  const next = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: -1 }[event.key]
  if (next !== undefined) {
    event.preventDefault()
    list[(next + list.length) % list.length]?.focus()
  } else if (event.key === 'Escape') {
    event.preventDefault()
    closeMenu()
  } else if (event.key === 'Tab') closeMenu(false)
}
function menuBlur(event: FocusEvent) {
  const next = event.relatedTarget as Node | null
  if (next && !actions.value?.contains(next)) menu.value = false
}
function choose(action: 'download' | 'duplicate' | 'delete') {
  closeMenu()
  if (action === 'download') emit('download')
  else if (action === 'duplicate') emit('duplicate')
  else emit('delete')
}

async function startRename() {
  closeMenu(false)
  renaming.value = true
  await nextTick()
  input.value?.focus()
  input.value?.select()
}
async function endRename(save: boolean) {
  if (!renaming.value) return
  renaming.value = false
  if (save) emit('rename', input.value?.value ?? '')
  await nextTick()
  nameButton.value?.focus()
}
</script>

<template>
  <li class="study">
    <span class="thumb"
      ><span v-if="loading" class="spinner" role="status"
        ><span class="sr-only">Loading the study</span></span
      ><img
        v-else-if="study.thumbnail"
        :class="{ raw: summary.safety === null }"
        :src="study.thumbnail"
        alt=""
    /></span>
    <div>
      <b v-if="!renaming"
        ><button ref="nameButton" type="button" class="name" @click="$emit('open')">
          {{ study.name }}
        </button></b
      ><input
        v-else
        ref="input"
        class="rename"
        :value="study.name"
        aria-label="Study name"
        @keydown.enter.prevent="endRename(true)"
        @keydown.esc.prevent="endRename(false)"
        @blur="endRename(true)"
      /><span class="meta">{{ summary.meta }} · {{ date }}</span>
    </div>
    <div class="setup">
      <span class="sl"
        ><span
          ><svg viewBox="0 0 24 24" aria-hidden="true" style="color: var(--filament)">
            <path
              d="M12 5v9M6 14h12M7 18l-2 2M11 18l-2 2M15 18l-2 2M19 18l-2 2"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
            /></svg
          >{{ summary.supports }}</span
        ><span
          ><svg viewBox="0 0 24 24" aria-hidden="true" style="color: #a87400">
            <path
              d="M12 3v15M6 12l6 6 6-6"
              fill="none"
              stroke="currentColor"
              stroke-width="2.2"
              stroke-linecap="round"
              stroke-linejoin="round"
            /></svg
          >{{ summary.loads }}</span
        ></span
      ><span v-if="summary.cause" class="cause" :class="{ bad: summary.failed }">{{
        summary.cause
      }}</span>
    </div>
    <div
      class="sf"
      :class="{ none: summary.safety === null, low: summary.failed }"
      :style="{ '--c': color }"
    >
      <span>Min. safety factor</span
      ><strong>{{ summary.safety === null ? 'Not solved' : fmt(summary.safety) }}</strong>
    </div>
    <div ref="actions" class="row-actions" @focusout="menuBlur">
      <button
        type="button"
        class="icon dl"
        :aria-label="`Download ${study.name}.fea`"
        @click="$emit('download')"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path
            d="M12 4v11M7 10l5 5 5-5M5 20h14"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg></button
      ><button
        ref="more"
        type="button"
        class="icon more"
        :class="{ active: menu }"
        :aria-label="`More actions for ${study.name}`"
        aria-haspopup="menu"
        :aria-expanded="menu"
        @click="menu ? closeMenu() : openMenu()"
        @keydown.down.prevent="openMenu"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <g fill="currentColor">
            <circle cx="5" cy="12" r="1.8" />
            <circle cx="12" cy="12" r="1.8" />
            <circle cx="19" cy="12" r="1.8" />
          </g>
        </svg>
      </button>
      <div v-if="menu" ref="items" class="menu" role="menu" popover="manual" @keydown="menuKey">
        <button type="button" role="menuitem" @click="choose('duplicate')">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <rect
              x="8"
              y="8"
              width="12"
              height="12"
              rx="2"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
            />
            <path
              d="M16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
            /></svg
          >Duplicate</button
        ><button type="button" role="menuitem" @click="startRename">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path
              d="M4 20h4L19 9l-4-4L4 16zM13 7l4 4"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linejoin="round"
            /></svg
          >Rename</button
        ><button type="button" role="menuitem" @click="choose('download')">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path
              d="M12 4v11M7 10l5 5 5-5M5 20h14"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linecap="round"
              stroke-linejoin="round"
            /></svg
          >Download .fea
        </button>
        <hr />
        <button type="button" role="menuitem" class="danger" @click="choose('delete')">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path
              d="M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linecap="round"
              stroke-linejoin="round"
            /></svg
          >Delete
        </button>
      </div>
    </div>
  </li>
</template>

<style scoped>
.study {
  position: relative;
  display: grid;
  grid-template-columns: 64px minmax(0, 1fr) 250px auto auto;
  gap: 16px;
  align-items: center;
  padding: 10px 12px 10px 20px;
  border-top: 1px solid var(--soft);
}
.study:hover {
  background: #f8f9fb;
}
.thumb {
  display: grid;
  place-items: center;
  width: 64px;
  height: 56px;
  border-radius: 8px;
  background: var(--paper);
}
.thumb img {
  width: 50px;
  height: 44px;
  object-fit: contain;
}
.thumb img.raw {
  filter: grayscale(1) contrast(0.7) brightness(1.2);
}
b {
  display: block;
  font-size: 15px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.name {
  padding: 0;
  border: 0;
  background: none;
  font-weight: inherit;
}
.name:hover {
  text-decoration: underline;
}
.name::after {
  content: '';
  position: absolute;
  inset: 0;
}
.rename {
  position: relative;
  z-index: 1;
  display: block;
  width: 100%;
  max-width: 320px;
  padding: 4px 8px;
  margin: -5px 0 1px -9px;
  font: inherit;
  font-size: 15px;
  font-weight: 600;
  border: 1.5px solid var(--filament);
  border-radius: 6px;
  outline: 3px solid var(--filament-tint);
}
.meta {
  font-size: 13px;
  color: var(--muted);
}
.setup {
  display: grid;
  gap: 4px;
  font-size: 13px;
  color: var(--muted);
}
.sl {
  display: flex;
  gap: 12px;
}
.sl span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.sl svg {
  width: 14px;
  height: 14px;
}
.cause {
  color: var(--ink);
}
.cause.bad {
  color: var(--fail);
  font-weight: 600;
}
.sf {
  display: grid;
  justify-items: end;
  gap: 3px;
  min-width: 76px;
}
.sf span {
  font-size: 11px;
  color: var(--muted);
}
.sf strong {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 18px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
}
.sf strong::before {
  content: '';
  width: 10px;
  height: 10px;
  border-radius: 3px;
  background: var(--c);
  box-shadow: inset 0 0 0 1px rgb(0 0 0 / 15%);
}
.sf.low strong {
  color: var(--fail);
}
.sf.none strong {
  font-size: 14px;
  font-weight: 500;
  color: var(--muted);
}
.sf.none strong::before {
  content: none;
}
.row-actions {
  position: relative;
  z-index: 1;
  display: flex;
}
.icon {
  width: 32px;
  height: 32px;
  display: grid;
  place-items: center;
  border: 0;
  background: none;
  border-radius: 6px;
  color: var(--muted);
}
.icon:hover,
.icon.active {
  background: var(--soft);
  color: var(--ink);
}
.icon.active {
  anchor-name: --study-menu;
}
.icon svg {
  width: 18px;
  height: 18px;
}
.menu {
  position-anchor: --study-menu;
  position-try-fallbacks: flip-block;
  inset: anchor(bottom) anchor(right) auto auto;
  margin: 6px 0;
  min-width: 200px;
  padding: 6px;
  color: inherit;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 10px;
  box-shadow: 0 12px 30px -18px rgb(24 33 43 / 50%);
}
.menu button {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 8px 10px;
  border: 0;
  border-radius: 6px;
  background: none;
  font-size: 14px;
  text-align: left;
}
.menu button:hover,
.menu button:focus-visible {
  background: var(--soft);
}
.menu svg {
  width: 18px;
  height: 18px;
  color: var(--muted);
}
.menu hr {
  border: 0;
  border-top: 1px solid var(--soft);
  margin: 6px 0;
}
.menu .danger,
.menu .danger svg {
  color: var(--fail);
}
@container studies (width < 720px) or style(--compact: 1) {
  .study {
    grid-template-columns: 56px minmax(0, 1fr) auto;
    padding: 10px 8px 10px 14px;
    gap: 0 12px;
  }
  .thumb {
    grid-row: 1 / 4;
    width: 56px;
    height: 50px;
  }
  .setup {
    grid-column: 2;
    grid-row: 3;
    margin-top: 2px;
  }
  .sl,
  .icon.dl {
    display: none;
  }
  .sf {
    grid-column: 2;
    grid-row: 2;
    justify-items: start;
    margin-top: 4px;
  }
  .sf span {
    display: none;
  }
  .sf strong {
    font-size: 14px;
  }
  .row-actions {
    grid-column: 3;
    grid-row: 1 / 3;
  }
}
</style>
