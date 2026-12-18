<script setup lang="ts">
import type { GizmoAxis } from '@/viewer/overlay/overlay'

defineProps<{ axes: GizmoAxis[] }>()
const COLORS = ['#dc2626', '#16a34a', '#2563eb']
</script>

<template>
  <svg class="gizmo" viewBox="0 0 80 80" aria-hidden="true">
    <g v-for="(axis, index) in axes" :key="index">
      <line x1="40" y1="40" :x2="axis.x" :y2="axis.y" :stroke="COLORS[index]" />
      <text :x="axis.labelX" :y="axis.labelY" :fill="COLORS[index]" text-anchor="middle">
        {{ 'XYZ'[index] }}
      </text>
    </g>
  </svg>
</template>

<style scoped>
.gizmo {
  position: absolute;
  right: 8px;
  bottom: calc(8px + var(--viewer-bottom-inset, 0px));
  width: 72px;
  height: 72px;
  pointer-events: none;
}
.gizmo line {
  stroke-width: 2;
}
.gizmo text {
  font-size: 12px;
  font-weight: 700;
  dominant-baseline: middle;
}
</style>
