<script setup lang="ts">
import { useGreeterStore } from '@/stores/greeter'

const greeter = useGreeterStore()
</script>

<template>
  <main>
    <input v-model="greeter.name" placeholder="Name" />
    <h1>{{ greeter.greeting }}</h1>
  </main>
</template>
