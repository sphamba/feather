<script setup lang="ts">
import AppDialog from './components/AppDialog.vue'
import StepTimeline from './components/StepTimeline.vue'
import StepSection from './components/StepSection.vue'
import ViewPort from './components/ViewPort.vue'
</script>

<template>
  <main class="shell">
    <ViewPort class="view" />
    <div class="brand">
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M4 20 C8 12 13 6 21 3 C19 11 13 17 6 19 Z" fill="#2747d8" />
        <path d="M4 20 L15 9" stroke="#fff" stroke-width="1.4" />
      </svg>
      <h1>Feather</h1>
    </div>
    <aside class="drawer" aria-label="Simulation steps">
      <div class="drawer-content">
        <nav aria-label="Steps"><StepTimeline /></nav>
        <StepSection :picking="false" />
      </div>
    </aside>
  </main>
  <AppDialog />
</template>

<style scoped>
.shell {
  --viewer-bottom-inset: 0px;
  position: relative;
  display: grid;
  grid-template-columns: 430px minmax(0, 1fr);
  height: 100dvh;
  overflow: hidden;
}
.view {
  grid-column: 2;
  min-width: 0;
  min-height: 0;
}
.brand {
  position: absolute;
  z-index: 4;
  top: 20px;
  left: 24px;
  display: flex;
  align-items: center;
  gap: 8px;
  pointer-events: none;
}
.brand svg {
  width: 24px;
  height: 24px;
}
h1 {
  font-size: 20px;
  font-weight: 800;
  letter-spacing: -0.02em;
}
.drawer {
  grid-column: 1;
  grid-row: 1;
  min-height: 0;
  padding-top: 72px;
  border-right: 1px solid var(--line);
  background: var(--panel);
}
.drawer-content {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  height: 100%;
  min-height: 0;
}
@media (max-width: 959.98px) {
  .shell {
    grid-template-columns: 1fr;
    height: auto;
  }
  .view {
    grid-column: 1;
    order: -1;
    height: 52vh;
  }
  .drawer {
    grid-column: 1;
    padding-top: 0;
  }
  .drawer-content {
    height: auto;
  }
}
</style>
