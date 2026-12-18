<script setup lang="ts">
import { computed, ref, useTemplateRef, watch } from 'vue'
import { STEPS, useProjectStore } from '@/stores/project'
import PartStep from '@/components/steps/PartStep.vue'
import MaterialStep from '@/components/steps/MaterialStep.vue'
import SupportsStep from '@/components/steps/SupportsStep.vue'
import SolveStep from '@/components/steps/SolveStep.vue'
import ResultsStep from '@/components/steps/ResultsStep.vue'
import StepActions from './StepActions.vue'

defineProps<{ picking: boolean }>()
const emit = defineEmits<{ donePicking: []; showChecks: []; home: [] }>()
const p = useProjectStore()
const stepScroll = useTemplateRef<HTMLDivElement>('stepScroll')
const scrolled = ref(false)

function updateScrolled() {
  scrolled.value = (stepScroll.value?.scrollTop ?? 0) > 0
}

watch(
  () => p.step,
  () => {
    if (stepScroll.value) stepScroll.value.scrollTop = 0
    scrolled.value = false
  },
  { flush: 'post' },
)

const PANELS = [PartStep, MaterialStep, SupportsStep, SolveStep, ResultsStep]
const HELP = [
  'Import an STL file, check the size, and set the orientation in use.',
  'Filament and slicer settings. Interfaces between layers are weak.',
  'Click the part to add a support or a load. Shift + click adds more.',
  'Generate a volume mesh and run the analysis.',
  'Shows the loaded state and potential failure points.',
]
const status = computed(() => {
  if (p.step === 3 && (p.meshing || p.solve.running)) return p.summaries[3]
  if (p.step === 4 && p.outdated && p.solve.running)
    return 'Outdated: a new simulation is in progress.'
  if (p.step >= 3 && p.settingsChanged)
    return 'Outdated: the settings changed after the last simulation. Run it again, or restore the solved settings.'
  if (p.step === 4 && p.outdated)
    return 'These results come from another solver version. Solve again to update them.'
  return p.studyNote
})
</script>

<template>
  <section class="step-section" aria-labelledby="step-title">
    <header class="step-heading">
      <h2 id="step-title">{{ STEPS[p.step] }}</h2>
      <button
        v-if="p.settingsChanged"
        class="btn ghost small"
        type="button"
        :disabled="p.meshing || p.solve.running"
        data-tip="Apply the settings of the shown result"
        @click="p.restoreSolved"
      >
        Restore solved settings
      </button>
    </header>
    <div
      ref="stepScroll"
      class="step-scroll"
      :class="{ scrolled }"
      @scroll.passive="updateScrolled"
    >
      <Transition name="step">
        <div class="step-panel" :key="p.step">
          <p class="lead">{{ HELP[p.step] }}</p>
          <p v-if="status" class="step-status" role="status">{{ status }}</p>
          <component :is="PANELS[p.step]" />
        </div>
      </Transition>
    </div>
    <StepActions
      :picking="picking"
      @done-picking="emit('donePicking')"
      @show-checks="emit('showChecks')"
      @home="emit('home')"
    />
  </section>
</template>

<style scoped>
.step-section {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr) auto;
  min-height: 0;
}
.step-heading {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
  justify-content: space-between;
  padding: 0 24px 12px;
}
h2 {
  font-size: 20px;
  line-height: 26px;
}
.lead,
.step-status {
  color: var(--muted);
  font-size: 13px;
  line-height: 1.45;
}
.lead {
  margin-bottom: 4px;
}
.step-status {
  margin: 4px 0 8px;
  color: var(--ink);
  font-weight: 600;
}
.step-panel > .field:first-of-type {
  border-top: 0;
  padding-top: 4px;
}
.step-scroll {
  position: relative;
  min-height: 0;
  padding: 0 24px 24px;
  overflow-y: auto;
  overscroll-behavior: contain;
  border-top: 1px solid transparent;
}
.step-scroll.scrolled {
  border-top-color: var(--line);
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
