<script setup lang="ts" generic="T extends string">
defineProps<{
  options: readonly (readonly [T, string])[]
  label: string
  disabled?: Partial<Record<T, string>>
}>()
const model = defineModel<T>()
</script>

<template>
  <div class="seg" role="group" :aria-label="label">
    <button
      v-for="[value, text] in options"
      :key="value"
      type="button"
      :aria-pressed="model === value"
      :disabled="!!disabled?.[value]"
      :data-tip="disabled?.[value] || undefined"
      @click="model = value"
    >
      {{ text }}
    </button>
  </div>
</template>
