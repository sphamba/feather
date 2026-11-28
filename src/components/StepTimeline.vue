<script setup lang="ts">
import { computed, ref } from 'vue'
import { STEPS, useProjectStore } from '@/stores/project'
import PartStep from './steps/PartStep.vue'
import MaterialStep from './steps/MaterialStep.vue'
import SupportsStep from './steps/SupportsStep.vue'
import SolveStep from './steps/SolveStep.vue'
import ResultsStep from './steps/ResultsStep.vue'

const p = useProjectStore()
const busy = computed(() => p.meshing || p.solve.running)
const PANELS = [PartStep, MaterialStep, SupportsStep, SolveStep, ResultsStep]
const HELP = [
  'Import an STL file, check the size, and set the orientation in use.',
  'Filament and slicer settings. Layers are weaker than lines.',
  'Select faces on the part to add supports and loads.',
  'Feather checks the setup, then runs the analysis.',
  'Colors show the failure index. Click the part to see values.',
]
const PREVIEW = [
  '',
  'Filament, print direction, infill and walls.',
  'Where it is held and what pushes on it.',
  'Automatic checks, then the test.',
  'Weak points, deformation and tips.',
]

const pop = ref<{ step: number; left: number; top: number } | null>(null)
function summary(i: number) {
  if ((i === 3 && busy.value) || (i === 4 && p.outdated)) return p.summaries[i]
  return i < p.step ? p.summaries[i] : PREVIEW[i]
}
function showPop(step: number, e: Event) {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect()
  pop.value = p.details[step]!.length ? { step, left: r.right + 12, top: r.top } : null
}
</script>

<template>
  <ol>
    <li
      v-for="(name, i) in STEPS"
      :key="name"
      :class="i < p.step ? 'done' : i === p.step ? 'now' : 'later'"
      :aria-current="i === p.step ? 'step' : undefined"
    >
      <span class="dot" :class="{ busy: i === 3 && busy }" aria-hidden="true">
        {{ i === 3 && busy ? '•' : i < p.step ? '✓' : i + 1 }}
      </span>
      <template v-if="i === p.step">
        <h2>{{ name }}</h2>
        <p v-if="(i === 3 && busy) || (i === 4 && p.outdated)" class="sum" role="status">
          {{ p.summaries[i] }}
        </p>
        <p class="lead">{{ HELP[i] }}</p>
        <component :is="PANELS[i]" />
        <div class="nav">
          <button v-if="i > 0" class="btn ghost" @click="p.step--">Back</button>
          <button v-if="i < 3" class="btn" :disabled="!p.canGo(i + 1)" @click="p.step++">
            Next
          </button>
        </div>
      </template>
      <button
        v-else
        class="head"
        :disabled="!p.canGo(i)"
        @click="((p.step = i), (pop = null))"
        @mouseenter="i < p.step && showPop(i, $event)"
        @focus="i < p.step && showPop(i, $event)"
        @mouseleave="pop = null"
        @blur="pop = null"
      >
        <span class="name">{{ name }}</span>
        <span class="sum">{{ summary(i) }}</span>
      </button>
    </li>
  </ol>
  <dl v-if="pop" class="kv pop" :style="{ left: `${pop.left}px`, top: `${pop.top}px` }">
    <template v-for="[k, v] in p.details[pop.step]" :key="k">
      <dt>{{ k }}</dt>
      <dd>{{ v }}</dd>
    </template>
  </dl>
</template>

<style scoped>
ol {
  list-style: none;
  margin: 0;
  padding: 26px 26px 26px 22px;
}
li {
  position: relative;
  padding: 0 0 22px 40px;
}
li::before {
  content: '';
  position: absolute;
  left: 11px;
  top: 28px;
  bottom: 2px;
  width: 2px;
  background: var(--soft);
  border-radius: 2px;
}
li:last-child::before {
  display: none;
}
li.done::before {
  background: var(--filament);
}
.dot {
  position: absolute;
  left: 0;
  top: 0;
  width: 24px;
  height: 24px;
  border-radius: 50%;
  border: 2px solid var(--line);
  background: var(--panel);
  display: grid;
  place-items: center;
  font-size: 12px;
  font-weight: 700;
  color: var(--muted);
}
.done .dot {
  background: var(--filament);
  border-color: var(--filament);
  color: #fff;
}
.now .dot {
  border-color: var(--filament);
  color: var(--filament);
  box-shadow: 0 0 0 4px var(--filament-tint);
}
li .dot.busy {
  border-color: var(--filament);
  color: var(--filament);
}
h2 {
  font-size: 18px;
  line-height: 24px;
  margin-bottom: 2px;
}
.lead {
  font-size: 13px;
  color: var(--muted);
  line-height: 1.45;
  margin-bottom: 14px;
}
.head {
  all: unset;
  cursor: pointer;
  display: grid;
  gap: 2px;
  width: 100%;
  border-radius: 6px;
}
.head:disabled {
  cursor: default;
}
.head:focus-visible {
  outline: 2px solid var(--filament);
  outline-offset: 4px;
}
.head:hover:enabled .name {
  text-decoration: underline;
  text-underline-offset: 3px;
}
.name {
  font-weight: 600;
  line-height: 24px;
}
.later .name {
  color: var(--muted);
  font-weight: 500;
}
.sum {
  font-size: 13px;
  color: var(--muted);
  line-height: 1.4;
}
.nav {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  padding-top: 12px;
}
.nav .btn:not(.ghost) {
  margin-left: auto;
}
.pop {
  position: fixed;
  z-index: 10;
  width: 280px;
  border: 1px solid var(--line);
  box-shadow: 0 12px 30px -18px rgba(24, 33, 43, 0.5);
  pointer-events: none;
}
</style>
