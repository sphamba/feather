<script setup lang="ts">
import { computed } from 'vue'
import { useProjectStore } from '@/stores/project'

withDefaults(defineProps<{ picking?: boolean }>(), {
  picking: false,
})
const emit = defineEmits<{ donePicking: []; showChecks: []; home: [] }>()
const p = useProjectStore()
const running = computed(() => p.solve.running || p.bucklingCheck.running || p.modalCheck.running)
const active = computed(() =>
  p.modalCheck.running ? p.modalCheck : p.bucklingCheck.running ? p.bucklingCheck : p.solve,
)
const progressLabel = computed(() =>
  p.modalCheck.running
    ? 'Vibration progress'
    : p.bucklingCheck.running
      ? 'Buckling progress'
      : p.optimizing
        ? 'Optimize progress'
        : 'Solve progress',
)
const percent = computed(() => Math.round(active.value.progress * 100))
const problems = computed(() =>
  p.step === 2 && p.part ? p.supportChecks.filter((check) => !check.ok).length : 0,
)
const runDisabled = computed(
  () =>
    !p.canSolve || p.meshing || p.solve.running || p.bucklingCheck.running || p.modalCheck.running,
)

function stop() {
  if (p.modalCheck.running) p.stopModal()
  else if (p.bucklingCheck.running) p.stopBuckling()
  else p.stopSolve()
}
</script>

<template>
  <div class="step-actions">
    <button v-if="picking" class="btn go done-picking" @click="emit('donePicking')">
      Done picking
    </button>
    <template v-else>
      <button v-if="p.step > 0" class="btn ghost" @click="p.goTo(p.step - 1)">Back</button>
      <button v-else class="btn ghost" @click="emit('home')">Back to studies</button>
      <button v-if="problems" type="button" class="reason" @click="emit('showChecks')">
        {{ problems === 1 ? '1 problem stops' : `${problems} problems stop` }} Solve ▸
      </button>
      <button
        v-if="p.step < 3"
        class="btn next"
        :disabled="!p.canGo(p.step + 1)"
        @click="p.goTo(p.step + 1)"
      >
        Next
      </button>
      <template v-else-if="p.step === 3">
        <button v-if="running || p.meshing" class="btn ghost stop" @click="stop">Stop</button>
        <button class="btn go run" :disabled="runDisabled" @click="p.runSolve()">
          Run simulation
        </button>
        <p v-if="running" class="run-status">{{ active.stage }}</p>
        <div
          v-if="running"
          class="run-progress"
          role="progressbar"
          :aria-valuenow="percent"
          aria-valuemin="0"
          aria-valuemax="100"
          :aria-label="progressLabel"
        >
          <i :style="{ width: `${percent}%` }" />
        </div>
      </template>
      <button v-else class="btn ghost studies" @click="emit('home')">Back to studies</button>
    </template>
  </div>
</template>

<style scoped>
.step-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  padding: 12px 24px calc(12px + env(safe-area-inset-bottom));
  border-top: 1px solid var(--line);
  background: var(--panel);
}
.next,
.done-picking,
.reason,
.stop,
.run,
.studies {
  margin-left: auto;
}
.reason + .next,
.stop + .run {
  margin-left: 0;
}
.reason {
  padding: 0;
  border: 0;
  background: none;
  color: var(--fail);
  font: inherit;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}
.run-status {
  flex-basis: 100%;
  order: 3;
  color: var(--muted);
  font-size: 13px;
}
.run-progress {
  flex-basis: 100%;
  order: 4;
  height: 6px;
  overflow: hidden;
  border-radius: 99px;
  background: var(--soft);
}
.run-progress i {
  display: block;
  height: 100%;
  background: var(--filament);
}
@media (max-width: 959.98px) {
  .step-actions {
    padding: 8px 16px calc(8px + env(safe-area-inset-bottom));
  }
  .step-actions .btn {
    min-height: 40px;
    padding: 6px 12px;
    font-size: 14px;
    line-height: 20px;
  }
}
@media (prefers-reduced-motion: no-preference) {
  .run-progress i {
    transition: width 240ms ease-out;
  }
}
</style>
