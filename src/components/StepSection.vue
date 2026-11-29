<script setup lang="ts">
import { computed } from 'vue'
import { STEPS, useProjectStore } from '@/stores/project'
import PartStep from './steps/PartStep.vue'
import MaterialStep from './steps/MaterialStep.vue'
import SupportsStep from './steps/SupportsStep.vue'
import SolveStep from './steps/SolveStep.vue'
import ResultsStep from './steps/ResultsStep.vue'
import StepActions from './StepActions.vue'

defineProps<{ picking: boolean }>()
const emit = defineEmits<{ donePicking: [] }>()
const p = useProjectStore()
const PANELS = [PartStep, MaterialStep, SupportsStep, SolveStep, ResultsStep]
const HELP = [
  'Import an STL file, check the size, and set the orientation in use.',
  'Filament and slicer settings. Layers are weaker than lines.',
  'Select faces on the part to add supports and loads.',
  'Feather checks the setup, then runs the analysis.',
  'Colors show the failure index. Click the part to see values.',
]
const status = computed(() => {
  if (p.step === 3 && (p.meshing || p.solve.running)) return p.summaries[3]
  if (p.step === 4 && p.outdated) return 'Outdated: a new simulation is in progress.'
  return ''
})
</script>

<template>
  <section class="step-section" aria-labelledby="step-title">
    <header class="step-heading">
      <h2 id="step-title">{{ p.step + 1 }}. {{ STEPS[p.step] }}</h2>
      <p class="lead">{{ HELP[p.step] }}</p>
      <p v-if="status" class="step-status" role="status">{{ status }}</p>
    </header>
    <div class="step-scroll">
      <Transition name="step">
        <div class="step-panel" :key="p.step">
          <component :is="PANELS[p.step]" />
        </div>
      </Transition>
    </div>
    <StepActions :picking="picking" @done-picking="emit('donePicking')" />
  </section>
</template>

<style scoped>
.step-section {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr) auto;
  min-height: 0;
}
.step-heading {
  padding: 0 24px 14px;
}
h2 {
  font-size: 20px;
  line-height: 26px;
}
.lead,
.step-status {
  margin-top: 4px;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.45;
}
.step-status {
  color: var(--ink);
  font-weight: 600;
}
.step-scroll {
  position: relative;
  min-height: 0;
  padding: 0 24px 24px;
  overflow-y: auto;
  overscroll-behavior: contain;
}
.step-enter-active,
.step-leave-active {
  transition: opacity 120ms ease-out;
}
.step-leave-active {
  position: absolute;
  inset: 0 24px auto;
  pointer-events: none;
}
.step-enter-from,
.step-leave-to {
  opacity: 0;
}
@media (prefers-reduced-motion: reduce) {
  .step-enter-active,
  .step-leave-active {
    transition: none;
  }
}
</style>
