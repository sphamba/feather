<script setup lang="ts">
import { computed } from 'vue'
import { mathHtml, texText } from './tex'

/** `text` has inline math between `$` signs. With `display`, all of `text` is one display formula. */
const props = defineProps<{ text: string; display?: boolean }>()
const parts = computed(() => (props.display ? ['', props.text] : props.text.split('$')))
</script>

<template>
  <template v-for="(part, index) in parts" :key="index">
    <template v-if="index % 2 === 0">{{ part }}</template>
    <span
      v-else
      :class="['math', { display }]"
      role="img"
      :aria-label="texText(part)"
      v-html="mathHtml(part, display)"
    />
  </template>
</template>

<style>
.math {
  font-family: 'Latin Modern Math', 'STIX Two Math', 'Cambria Math', 'Times New Roman', serif;
  font-size: 1.1em;
  font-weight: 400;
}
.math.display {
  display: block;
  margin: 8px 0;
  text-align: center;
}
.math :is(sup, sub) {
  line-height: 0;
}
.math mjx-container {
  font-size: 100%;
}
</style>
