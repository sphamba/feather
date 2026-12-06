<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, watch } from 'vue'
import { openExample } from '@/files'
import { openStudyId, setOpenStudyId } from '@/storage'
import { useProjectStore } from '@/stores/project'
import ViewPort from './ViewPort.vue'

const p = useProjectStore()
const running = computed(() => p.meshing || p.solve.running)
const progress = computed(() => Math.round(100 * (p.meshing ? p.meshProgress : p.solve.progress)))

watch(
  () => p.result,
  (result) => {
    if (!result) return
    p.scale = 5
    p.slice.on = true
    p.slice.axis = 'y'
  },
)

onBeforeUnmount(p.$dispose)

onMounted(async () => {
  const open = openStudyId()
  await openExample(p)
  if (openStudyId() === p.studyId) setOpenStudyId(open)
  // A file dropped on the example opens on the start page, not in this view.
  p.importFile = async () => {}
  p.showMeshLines = true
  p.showResultMeshLines = true
  p.showInitialShape = true
  if (!p.result) {
    p.step = 3
    await p.runSolve()
  }
})
</script>

<template>
  <ViewPort class="view" />
  <div class="refine">
    <div v-if="running" class="progress">
      <span>{{ p.meshing ? 'Meshing' : 'Solving' }}</span>
      <div
        class="bar"
        role="progressbar"
        aria-label="Refinement progress"
        aria-valuemin="0"
        aria-valuemax="100"
        :aria-valuenow="progress"
      >
        <i :style="{ width: `${progress}%` }" />
      </div>
    </div>
    <button class="btn go" type="button" :disabled="running || !p.result" @click="p.refine">
      Refine simulation
    </button>
  </div>
</template>

<style scoped>
.view {
  --viewer-bottom-inset: 72px;
  position: absolute;
  inset: 0;
  min-height: 0;
}
.refine {
  position: absolute;
  left: 50%;
  bottom: 16px;
  transform: translateX(-50%);
  display: grid;
  justify-items: center;
  gap: 10px;
}
.refine .btn {
  font-size: 15px;
}
.progress {
  display: grid;
  gap: 4px;
  width: 220px;
  font-size: 12px;
  font-weight: 600;
  color: var(--muted);
  text-align: center;
}
.bar {
  height: 6px;
  border-radius: 3px;
  background: var(--soft);
  overflow: hidden;
}
.bar i {
  display: block;
  height: 100%;
  background: var(--filament);
}
</style>
