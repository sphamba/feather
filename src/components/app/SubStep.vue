<script setup lang="ts">
import { computed } from 'vue'
import { vFold } from '@/study/storage'

const props = defineProps<{
  sub: keyof typeof ICONS
  title: string
  summary: string
  state?: 'done' | 'failed' | 'outdated' | 'not-done'
  open?: boolean
  warn?: boolean
}>()
const foldArg = computed(() => (props.open ? 'open' : ''))
</script>

<script lang="ts">
export const ICONS = {
  file: 'M6 3h8l4 4v14H6ZM14 3v4h4M9 17.5l3-6 3 6Z',
  size: 'M4 8h16a1.5 1.5 0 0 1 1.5 1.5v5a1.5 1.5 0 0 1-1.5 1.5H4a1.5 1.5 0 0 1-1.5-1.5v-5A1.5 1.5 0 0 1 4 8ZM7 8v3.5M12 8v4.5M17 8v3.5',
  simplify:
    'M3.2 6a2.8 2.8 0 1 0 5.6 0 2.8 2.8 0 1 0-5.6 0M3.2 18a2.8 2.8 0 1 0 5.6 0 2.8 2.8 0 1 0-5.6 0M8.3 7.6 20 17M8.3 16.4 20 7',
  orientation:
    'M3 20.5h18M6 15h12a1 1 0 0 1 1 1v3.5a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V16a1 1 0 0 1 1-1ZM6 10.5A7 7 0 0 1 18 8M18.5 4v4.5H14',
  filament:
    'M9 3h6M10 3v6l-5.3 9.3A1.8 1.8 0 0 0 6.3 21h11.4a1.8 1.8 0 0 0 1.6-2.7L14 9V3M7.5 15h9',
  infill:
    'M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2ZM4 9.5c2.7-3 5.3 3 8 0s5.3-3 8 0M4 15.5c2.7-3 5.3 3 8 0s5.3-3 8 0',
  walls:
    'M7 3h10a4 4 0 0 1 4 4v10a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V7a4 4 0 0 1 4-4ZM9 7h6a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2Z',
  'print-direction': 'M9 2.5h6V6l-2 2.5h-2L9 6ZM5 13h14M5 17h14M5 21h14',
  supports: 'M12 6 6.5 16h11ZM4 20h16',
  loads:
    'M12 3v9M8.5 8.5 12 12l3.5-3.5M4 15h16a1 1 0 0 1 1 1v2.5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V16a1 1 0 0 1 1-1Z',
  displacements: 'M5 19 18 6M11 6h7v7',
  checks:
    'M10 3h4a1 1 0 0 1 1 1v1.5a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1ZM9 5H6a1 1 0 0 0-1 1v14a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V6a1 1 0 0 0-1-1h-3M9 14l2 2 4-4',
  mesh: 'M5 4h14a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1ZM12 4v16M4 12h16M4 12l8-8M4 20 20 4M12 20l8-8',
  physics: 'M4 3v17h17M4 20 8 10c1-3 3-4 5-4h7',
  'extra-checks': 'M4 3h16M4 21h16M10 3c-5 6-5 12 0 18M14 3c-5 6-5 12 0 18',
  compute:
    'M8.5 7h7A1.5 1.5 0 0 1 17 8.5v7a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 7 15.5v-7A1.5 1.5 0 0 1 8.5 7ZM10 3v4M14 3v4M10 17v4M14 17v4M3 10h4M3 14h4M17 10h4M17 14h4',
  safety:
    'M4 7h16a1.5 1.5 0 0 1 1.5 1.5v7A1.5 1.5 0 0 1 20 17H4a1.5 1.5 0 0 1-1.5-1.5v-7A1.5 1.5 0 0 1 4 7ZM12.5 7l-2 3.5 3 2-2 4.5',
  'load-history': 'M4 4v16h16M7.5 16l4-5 3 3 5-7',
  display: 'M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12ZM9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0',
  refine:
    'M5 4h14a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1ZM12 4v16M4 12h16M16 4v8M12 8h8',
  optimize: 'M4 5h16v14H4ZM8 12a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0M15.5 9v6',
  'print-advice':
    'M9 18h6M10 21h4M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2.1h5c0-.9.4-1.6 1-2.1A6 6 0 0 0 12 3Z',
  export: 'M12 4v11M8 11l4 4 4-4M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4',
}
const DOTS: Partial<Record<keyof typeof ICONS, string>> = {
  supports: 'M10.4 6a1.6 1.6 0 1 0 3.2 0 1.6 1.6 0 1 0-3.2 0',
  displacements: 'M3.2 19a1.8 1.8 0 1 0 3.6 0 1.8 1.8 0 1 0-3.6 0',
}
const BADGES = { done: '✓', failed: '×', outdated: '!', 'not-done': '' }
const STATE_TEXT = { done: 'done', failed: 'problem', outdated: 'outdated', 'not-done': 'not done' }
</script>

<template>
  <details
    v-fold:[foldArg]="props.sub"
    class="substep"
    :class="props.state && ['task', props.state]"
  >
    <summary>
      <span class="node">
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.75"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <path :d="ICONS[props.sub]" />
          <path v-if="DOTS[props.sub]" :d="DOTS[props.sub]" fill="currentColor" stroke="none" />
        </svg>
        <span v-if="props.state && BADGES[props.state]" class="badge" aria-hidden="true">{{
          BADGES[props.state]
        }}</span>
      </span>
      <b
        >{{ props.title
        }}<span v-if="props.state" class="sr-only">, {{ STATE_TEXT[props.state] }}</span
        ><slot name="title"
      /></b>
      <span class="sum" :class="{ warn: props.warn }">{{ props.summary }}</span>
    </summary>
    <div class="clip">
      <div class="body"><slot /></div>
    </div>
  </details>
</template>

<style scoped>
.substep {
  position: relative;
  margin-left: -10px;
}
.substep:has(~ .substep)::before {
  content: '';
  position: absolute;
  top: 34px;
  bottom: -10px;
  left: 11px;
  width: 2px;
  background: var(--line);
}
.substep[open]:has(~ .substep)::before {
  background: var(--safe);
}
summary {
  display: grid;
  grid-template-columns: 24px minmax(0, 1fr) 16px;
  column-gap: 10px;
  padding: 12px 0 8px;
  cursor: pointer;
  list-style: none;
}
summary::-webkit-details-marker {
  display: none;
}
summary::after {
  content: '›';
  grid-area: 1 / 3 / 3;
  align-self: start;
  height: 20px;
  color: var(--muted);
  font-size: 18px;
  line-height: 20px;
  text-align: center;
  transition: rotate 120ms ease-out;
}
.substep[open] > summary::after {
  rotate: 90deg;
}
summary:hover b {
  color: var(--filament);
}
.node {
  position: relative;
  z-index: 1;
  grid-area: 1 / 1 / 3;
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  margin-top: -2px;
  border: 1px solid var(--line);
  border-radius: 50%;
  background: var(--panel);
  color: var(--muted);
}
.node svg {
  display: block;
  width: 16px;
  height: 16px;
}
.task .node {
  border-color: var(--ink);
  color: var(--ink);
}
.substep[open] > summary .node {
  border-color: var(--safe);
  background: var(--safe);
  color: var(--panel);
}
b {
  grid-area: 1 / 2;
  font-size: 15px;
  line-height: 20px;
}
.sum {
  grid-area: 2 / 2;
  color: var(--muted);
  font-size: 13px;
  line-height: 18px;
}
.sum.warn {
  color: var(--fail);
}
.badge {
  position: absolute;
  top: -4px;
  right: -6px;
  display: grid;
  place-items: center;
  width: 14px;
  height: 14px;
  border: 2px solid var(--panel);
  border-radius: 50%;
  color: var(--panel);
  font-size: 9px;
  font-weight: 800;
  line-height: 1;
}
.done .badge {
  background: var(--safe);
}
.failed .badge {
  background: var(--fail);
}
.outdated .badge {
  background: var(--warn);
}
.body {
  display: grid;
  gap: 10px;
  padding: 2px 0 14px 34px;
}
.body > :deep(.fold) {
  padding-top: 0;
}
.body :deep(.row > .help) {
  white-space: nowrap;
}
.body :deep(input[type='range']) {
  min-width: 100px;
}
.body :deep(label > input[type='checkbox']) {
  margin-left: 0;
}
.body > :deep(.field) {
  padding: 10px 0 0;
}
.body > :deep(.field:first-child) {
  border-top: 0;
  padding-top: 0;
}
@media (prefers-reduced-motion: no-preference) {
  .substep::details-content {
    display: grid;
    grid-template-rows: 0fr;
    opacity: 0;
    transition:
      grid-template-rows 120ms ease-out,
      opacity 120ms ease-out,
      content-visibility 120ms allow-discrete;
  }
  .substep[open]::details-content {
    grid-template-rows: 1fr;
    opacity: 1;
  }
  .clip {
    min-height: 0;
    overflow: clip;
    overflow-clip-margin: 4px;
  }
  .substep::before,
  .node {
    transition:
      background-color 120ms ease-out,
      border-color 120ms ease-out,
      color 120ms ease-out;
  }
}
</style>
