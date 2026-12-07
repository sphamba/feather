<script setup lang="ts">
import type { SupportKind } from '@/stores/project'

defineProps<{ kind: SupportKind | 'load' }>()
</script>

<template>
  <svg viewBox="0 0 24 24" aria-hidden="true">
    <path v-if="kind === 'load'" d="M12 4v15M6 13l6 6 6-6" />
    <path v-else-if="kind === 'fixed'" d="M12 3 8 11h8zM8 11l-2 4M12 11l-2 4M16 11l-2 4" />
    <path
      v-else-if="kind === 'contact'"
      d="M4 9h16M4 15h16M12 3v5M10 6l2 2 2-2M12 21v-5M10 18l2-2 2 2"
    />
    <template v-else>
      <path :d="kind === 'lift' ? 'M12 5 8 13h8z' : 'M12 3 8 11h8z'" />
      <circle cx="10" :cy="kind === 'lift' ? 15 : 13" r="2" />
      <circle cx="14" :cy="kind === 'lift' ? 15 : 13" r="2" />
      <path v-if="kind === 'lift'" d="M12 18v5M10 21l2 2 2-2" />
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
