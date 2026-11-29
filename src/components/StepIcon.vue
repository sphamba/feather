<script setup lang="ts">
type StepId = 0 | 1 | 2 | 3 | 4

const props = defineProps<{ step: StepId }>()

const paths: Record<StepId, string[]> = {
  0: ['M12 3 20 7v10l-8 4-8-4V7Z', 'M4 7l8 4 8-4M12 11v10'],
  1: ['M3 6h9v3H3zM3 15h9v3H3zM5 9h5v6H5z', 'M12 12h5l3 3h1'],
  2: ['M5 3v18M5 9h14M2 7l3-4M2 13l3-4M2 19l3-4', 'M18 2v5m-3-3 3 3 3-3'],
  3: ['M12 4 4 17.856 20 17.856Z', 'M8 10.928 16 10.928 12 17.856Z'],
  4: ['M4 18A8 8 0 0 1 20 18', 'M3 21h18M10.5 19 16 11l-3 8'],
}

const transforms: Record<StepId, string> = {
  0: 'translate(-.168 -.168) scale(1.014)',
  1: 'translate(-.168 -.168) scale(1.014)',
  2: 'translate(.949 .949) scale(.961)',
  3: 'translate(-1.404 -.207) scale(1.117)',
  4: 'translate(-1.5 -5.438) scale(1.125)',
}

const solveNodes =
  'M10.15 4a1.85 1.85 0 1 0 3.7 0a1.85 1.85 0 1 0-3.7 0M2.15 17.856a1.85 1.85 0 1 0 3.7 0a1.85 1.85 0 1 0-3.7 0M18.15 17.856a1.85 1.85 0 1 0 3.7 0a1.85 1.85 0 1 0-3.7 0M6.15 10.928a1.85 1.85 0 1 0 3.7 0a1.85 1.85 0 1 0-3.7 0M14.15 10.928a1.85 1.85 0 1 0 3.7 0a1.85 1.85 0 1 0-3.7 0M10.15 17.856a1.85 1.85 0 1 0 3.7 0a1.85 1.85 0 1 0-3.7 0'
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
    <g :transform="transforms[props.step]">
      <path v-for="d in paths[props.step]" :key="d" :d="d" vector-effect="non-scaling-stroke" />
      <path v-if="props.step === 3" :d="solveNodes" fill="currentColor" stroke="none" />
    </g>
  </svg>
</template>
