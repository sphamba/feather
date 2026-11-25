<script setup lang="ts" generic="T extends string">
defineProps<{ options: readonly (readonly [T, string])[]; label: string }>()
const model = defineModel<T>({ required: true })
</script>

<template>
  <div class="seg" role="group" :aria-label="label">
    <button
      v-for="[value, text] in options"
      :key="value"
      type="button"
      :aria-pressed="model === value"
      @click="model = value"
    >
      {{ text }}
    </button>
  </div>
</template>
