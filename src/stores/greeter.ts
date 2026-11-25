import { greet } from '@wasm'
import { defineStore } from 'pinia'
import { computed, ref } from 'vue'

export const useGreeterStore = defineStore('greeter', () => {
  const name = ref('World')
  const greeting = computed(() => greet(name.value))
  return { name, greeting }
})
