<script setup lang="ts">
import { ref } from 'vue'
import { clampDegrees } from '@/model/orientation'

const emit = defineEmits<{ turn: [axis: 0 | 1 | 2, degrees: number] }>()
const angle = ref(90)

function clampAngle() {
  angle.value = clampDegrees(angle.value)
}

function turn(axis: 0 | 1 | 2) {
  clampAngle()
  emit('turn', axis, angle.value)
}
</script>

<template>
  <label class="row">
    <span class="help">Angle</span>
    <input
      v-model.number="angle"
      type="number"
      aria-label="Turn angle in degrees"
      min="-180"
      max="180"
      step="1"
      class="angle"
      @change="clampAngle"
    />
    <span class="help">degrees</span>
  </label>
  <div class="row">
    <button
      v-for="(axis, i) in ['X', 'Y', 'Z']"
      :key="axis"
      type="button"
      class="btn ghost small"
      @click="turn(i as 0 | 1 | 2)"
    >
      Turn around {{ axis }}
    </button>
  </div>
</template>

<style scoped>
.angle {
  width: 7ch;
}
</style>
