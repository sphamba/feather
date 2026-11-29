<script setup lang="ts">
import AppDialog from './components/AppDialog.vue'
import StepTimeline from './components/StepTimeline.vue'
import StepSection from './components/StepSection.vue'
import ViewPort from './components/ViewPort.vue'
</script>

<template>
  <header>
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4 20 C8 12 13 6 21 3 C19 11 13 17 6 19 Z" fill="#2747d8" />
      <path d="M4 20 L15 9" stroke="#fff" stroke-width="1.4" />
    </svg>
    <h1>Feather</h1>
  </header>
  <main>
    <aside>
      <nav aria-label="Steps"><StepTimeline /></nav>
      <StepSection :picking="false" />
    </aside>
    <ViewPort />
  </main>
  <AppDialog />
</template>

<style scoped>
header {
  height: 56px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 20px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
header svg {
  width: 22px;
  height: 22px;
}
h1 {
  font-weight: 800;
  font-size: 19px;
  letter-spacing: -0.02em;
}
main {
  display: grid;
  grid-template-columns: 430px 1fr;
  height: calc(100vh - 56px);
}
aside {
  background: var(--panel);
  border-right: 1px solid var(--line);
  overflow: auto;
}
@media (max-width: 960px) {
  main {
    grid-template-columns: 1fr;
    height: auto;
  }
  main > :last-child {
    order: -1;
    height: 52vh;
  }
}
</style>
