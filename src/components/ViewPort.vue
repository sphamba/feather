<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import { useProjectStore } from '@/stores/project'
import { Viewer } from '@/viewer/viewer'

const p = useProjectStore()
const over = ref(false)
const canvas = useTemplateRef('canvas')
let viewer: Viewer | undefined

function updateSupportsAndLoads() {
  const show = p.step === 2 || p.step === 3
  viewer?.setSupportsAndLoads(show ? p.supports : [], show ? p.loads : [], p.axes, p.unit)
}

onMounted(() => {
  viewer = new Viewer(canvas.value!, p.select)
  if (p.part) viewer.setMesh(p.part.mesh)
  viewer.setVolumeMesh(p.volumeMesh)
  viewer.setShowMeshLines(p.step === 3 && p.showMeshLines)
  viewer.setPicking(p.step === 2)
  viewer.setSelection(p.selection)
  updateSupportsAndLoads()
})
onBeforeUnmount(() => viewer?.dispose())
watch(
  () => p.part?.mesh,
  (mesh) => mesh && viewer?.setMesh(mesh),
)
watch(
  () => p.volumeMesh,
  (mesh) => viewer?.setVolumeMesh(mesh),
)
watch(
  () => [p.step, p.showMeshLines] as const,
  ([step, show]) => viewer?.setShowMeshLines(step === 3 && show),
)
watch(
  () => p.step,
  (step) => {
    viewer?.setPicking(step === 2)
    if (step !== 2) p.select(null)
  },
)
watch(() => [p.step, p.supports, p.loads, p.axes, p.unit] as const, updateSupportsAndLoads, {
  deep: true,
})
watch(
  () => p.selection,
  (selection) => viewer?.setSelection(selection),
  { deep: true },
)
const HINTS = [
  'Drag the part to turn it. Click a face to put it at the bottom.',
  'Layer lines show the print direction.',
  'Click a face to add a support or a load.',
  '',
  '',
]

function drop(e: DragEvent) {
  over.value = false
  const file = e.dataTransfer?.files[0]
  if (file) p.importFile(file)
}
</script>

<template>
  <section
    class="vp"
    :class="{ over }"
    aria-label="3D view"
    @dragover.prevent="over = true"
    @dragleave="over = false"
    @drop.prevent="drop"
  >
    <canvas ref="canvas" aria-hidden="true" />
    <p v-if="!p.part" class="empty">Drop an STL file here</p>
    <p v-else-if="HINTS[p.step]" class="hint">{{ HINTS[p.step] }}</p>
    <div v-if="p.step === 4 && p.result" class="legend">
      <template v-if="p.field === 'weak'">
        <b>Weak points</b>
        <div class="ramp weak" />
        <div class="ends"><span>Safe</span><span>Near the limit</span><span>Breaks</span></div>
      </template>
      <template v-else>
        <b>Bend</b>
        <div class="ramp bend" />
        <div class="ends"><span>0 mm</span><span>{{ p.result.maxBend }} mm</span></div>
      </template>
    </div>
  </section>
</template>

<style scoped>
.vp {
  position: relative;
  min-height: 320px;
  overflow: hidden;
  background-color: var(--paper);
  background-image: radial-gradient(#cfd6dd 1px, transparent 1px);
  background-size: 18px 18px;
}
.vp.over {
  outline: 3px dashed var(--filament);
  outline-offset: -12px;
}
canvas {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  touch-action: none;
}
.empty {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  color: var(--muted);
  font-size: 18px;
  pointer-events: none;
}
.hint {
  position: absolute;
  left: 16px;
  top: 14px;
  background: rgba(255, 255, 255, 0.9);
  border: 1px solid var(--line);
  border-radius: 8px;
  padding: 6px 10px;
  font-size: 13px;
  color: var(--muted);
}
.legend {
  position: absolute;
  left: 16px;
  bottom: 16px;
  width: 230px;
  background: rgba(255, 255, 255, 0.92);
  border: 1px solid var(--line);
  border-radius: 10px;
  padding: 10px 12px;
  font-size: 12px;
}
.ramp {
  height: 10px;
  border-radius: 3px;
  margin: 6px 0 4px;
}
.ramp.weak {
  background: linear-gradient(90deg, #1e9e6a, #9cc43a 50%, #e3c21b 68%, #ee8a1f 85%, #d33a2c);
}
.ramp.bend {
  background: linear-gradient(90deg, #eef2ff, #7d93ec, #1a33a6);
}
.ends {
  display: flex;
  justify-content: space-between;
  color: var(--muted);
}
</style>
