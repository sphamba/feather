<script setup lang="ts">
import { computed } from 'vue'
import { STEPS, useProjectStore } from '@/stores/project'
import StepIcon from './StepIcon.vue'

const props = withDefaults(defineProps<{ peek?: boolean }>(), { peek: false })
const p = useProjectStore()
const running = computed(() => p.solve.running || p.bucklingCheck.running)
const active = computed(() => (p.bucklingCheck.running ? p.bucklingCheck : p.solve))
const percent = computed(() => Math.round(active.value.progress * 100))
const SHORT = ['Part', 'Material', 'Supports', 'Solve', 'Results']
const STATE_TEXT = { done: 'Done', failed: 'Failed', 'not-done': 'Not done' }
type StepState = keyof typeof STATE_TEXT

function stepState(i: number): StepState {
  if (i < 2) return i < p.step ? 'done' : 'not-done'
  if (i === 2) {
    if (p.canGo(3)) return 'done'
    const [, , rigid, fixedFace, ...items] = p.supportChecks
    if (
      (p.supports.length > 0 && rigid?.ok === false) ||
      fixedFace?.ok === false ||
      items.some((check) => !check.ok)
    )
      return 'failed'
  }
  if (i === 3) {
    if (p.meshing || p.solve.running) return 'not-done'
    if (p.solve.error) return 'failed'
    return p.result ? 'done' : 'not-done'
  }
  if (i === 4) {
    if (p.solve.error || p.outdated) return 'failed'
    return p.result ? 'done' : 'not-done'
  }
  return 'not-done'
}

function disabledReason(i: number) {
  if (p.canGo(i)) return undefined
  if (!p.part) return 'Import a part first.'
  if (i >= 3) {
    const failed = p.supportChecks.find((check) => !check.ok)
    if (failed) return failed.text
  }
  if (i >= 4 && !p.result) return 'Run a simulation first.'
  return 'This step is not available yet.'
}

function stateText(i: number) {
  return i === 3 && p.solve.running ? 'In progress' : STATE_TEXT[stepState(i)]
}
</script>

<template>
  <ol class="timeline" aria-label="Simulation progress">
    <li
      v-for="(name, i) in STEPS"
      :key="name"
      :class="[stepState(i), { current: i === p.step }]"
      :title="disabledReason(i)"
    >
      <button
        type="button"
        :disabled="!p.canGo(i)"
        :aria-current="i === p.step ? 'step' : undefined"
        :aria-label="`${name}, step ${i + 1} of ${STEPS.length}, ${stateText(i)}${disabledReason(i) ? `. ${disabledReason(i)}` : ''}`"
        @click="p.goTo(i)"
      >
        <span class="step-icon">
          <StepIcon :step="i as 0 | 1 | 2 | 3 | 4" />
          <span v-if="i === 3 && p.solve.running" class="badge spinner" aria-hidden="true" />
          <span v-else-if="stepState(i) === 'done'" class="badge done" aria-hidden="true">✓</span>
          <span v-else-if="stepState(i) === 'failed'" class="badge failed" aria-hidden="true"
            >×</span
          >
        </span>
        <span class="short-label">{{ SHORT[i] }}</span>
      </button>
    </li>
  </ol>
  <div
    v-if="props.peek && running"
    class="peek-progress"
    role="progressbar"
    :aria-valuenow="percent"
    aria-valuemin="0"
    aria-valuemax="100"
    :aria-label="p.bucklingCheck.running ? 'Buckling progress' : 'Solve progress'"
  >
    <i :style="{ width: `${percent}%` }" />
  </div>
</template>

<style scoped>
.timeline {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  list-style: none;
  margin: 0;
  padding: 12px 18px 16px;
}
li {
  position: relative;
  min-width: 0;
}
li:not(:last-child)::after {
  content: '';
  position: absolute;
  z-index: 0;
  top: 19px;
  left: calc(50% + 23px);
  width: calc(100% - 46px);
  height: 2px;
  background: var(--line);
}
li.done:not(:last-child)::after {
  background: var(--safe);
}
li.failed:not(:last-child)::after {
  background: var(--fail);
}
button {
  position: relative;
  z-index: 1;
  display: grid;
  justify-items: center;
  gap: 6px;
  width: 100%;
  min-width: 0;
  padding: 0 2px;
  border: 0;
  background: transparent;
  color: var(--muted);
}
button:disabled {
  opacity: 1;
  cursor: not-allowed;
}
button:hover:enabled .short-label {
  color: var(--ink);
}
.step-icon {
  position: relative;
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  border: 1px solid var(--line);
  border-radius: 50%;
  background: var(--panel);
  color: var(--muted);
}
.step-icon > svg {
  display: block;
  width: 20px;
  height: 20px;
}
.done .step-icon {
  border-color: var(--safe);
  background: var(--safe);
  color: var(--panel);
}
.current .step-icon {
  border-color: var(--filament);
  color: var(--filament);
  box-shadow: 0 0 0 3px var(--filament-tint);
}
.current.done .step-icon {
  color: var(--panel);
}
.current .short-label {
  color: var(--filament);
  font-weight: 700;
}
.short-label {
  max-width: 100%;
  font-size: 12px;
  line-height: 16px;
  white-space: nowrap;
}
.badge {
  position: absolute;
  top: -5px;
  right: -5px;
  display: grid;
  place-items: center;
  width: 16px;
  height: 16px;
  border: 2px solid var(--panel);
  border-radius: 50%;
  color: var(--panel);
  font-size: 11px;
  font-weight: 800;
  line-height: 1;
}
.badge.done {
  background: var(--safe);
}
.badge.failed {
  background: var(--fail);
}
.spinner {
  background: var(--panel);
  border: 2px solid var(--filament);
  border-right-color: transparent;
  animation: spin 0.8s linear infinite;
}
@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}
.peek-progress {
  position: absolute;
  right: 0;
  bottom: 0;
  left: 0;
  height: 3px;
  overflow: hidden;
  background: var(--soft);
}
.peek-progress i {
  display: block;
  height: 100%;
  background: var(--filament);
}
@media (prefers-reduced-motion: no-preference) {
  .peek-progress i {
    transition: width 240ms ease-out;
  }
}
@media (prefers-reduced-motion: reduce) {
  .spinner {
    animation: none;
  }
}
</style>
