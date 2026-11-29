<script setup lang="ts">
type StepId = 0 | 1 | 2 | 3 | 4

const props = defineProps<{ step: StepId }>()

const paths: Record<StepId, string[]> = {
  0: ['M12 2l8 4.5v10L12 21l-8-4.5v-10Z', 'M4 6.5l8 4.5 8-4.5M12 11V2M12 11v10'],
  1: ['M6 4h12v3H6zM6 17h12v3H6zM8 7h8v10H8z', 'M9 10h6M9 13h6'],
  2: ['M5 3v18M5 9h14M2 7l3-4M2 13l3-4M2 19l3-4', 'M18 2v5m-3-3 3 3 3-3'],
  3: ['M12 3l9 15H3Z', 'M12 3v15M3 18l9-7 9 7M7.5 10.5h9'],
  4: [
    'M4 18a8 8 0 0 1 2.7-6.1M9.3 10.8a8 8 0 0 1 5.4 0M17.3 11.9a8 8 0 0 1 2.7 6.1',
    'M4 21h16M12 18l4-6',
  ],
}
</script>

<template>
  <svg
    width="24"
    height="24"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.75"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path v-for="d in paths[props.step]" :key="d" :d="d" />
  </svg>
</template>
