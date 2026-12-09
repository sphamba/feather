<script setup lang="ts">
import type { SupportKind } from '@/stores/project'

defineProps<{ kind: SupportKind | 'load' | 'displacement' }>()
</script>

<template>
  <svg viewBox="0 0 24 24" aria-hidden="true">
    <path v-if="kind === 'load'" d="M12 4v15M6 13l6 6 6-6" />
    <path v-else-if="kind === 'displacement'" d="M12 2v18M7 10l5 5 5-5M7 15l5 5 5-5M8 2h8" />
    <path
      v-else-if="kind === 'fixed'"
      d="M12 2.5L5 16.5L19 16.5ZM8.5 16.5L5 21.75M13.75 16.5L10.25 21.75M19 16.5L15.5 21.75"
    />
    <path
      v-else-if="kind === 'contact'"
      d="M4 9h16M4 15h16M12 3v5M10 6l2 2 2-2M12 21v-5M10 18l2-2 2 2"
    />
    <path
      v-else-if="kind === 'lift'"
      d="M3 13.8A9 9 0 0 1 12 4.8A9 9 0 0 1 21 13.8ZM6.6 13.8L3 19.2M13.8 13.8L10.2 19.2M21 13.8L17.4 19.2"
    />
    <template v-else>
      <path d="M12 2.4L5.6 15.2L18.4 15.2Z" />
      <circle cx="8.8" cy="18.4" r="3.2" />
      <circle cx="15.2" cy="18.4" r="3.2" />
    </template>
  </svg>
</template>

<style scoped>
svg {
  width: 1em;
  height: 1em;
  flex: none;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}
</style>
