<script setup lang="ts">
import { fmt } from '@/stores/project'

defineProps<{
  name: string
  meta: string
  supports: string
  loads: string
  safety: number | null
}>()
defineEmits<{ open: []; download: []; delete: [] }>()
</script>

<template>
  <li class="study">
    <div>
      <b><button type="button" class="name" @click="$emit('open')">{{ name }}</button></b
      ><span class="meta">{{ meta }}</span>
    </div>
    <div class="setup">
      <span
        ><svg viewBox="0 0 24 24" aria-hidden="true" style="color: var(--filament)">
          <path
            d="M12 5v9M6 14h12M7 18l-2 2M11 18l-2 2M15 18l-2 2M19 18l-2 2"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
          /></svg
        >{{ supports }}</span
      ><span
        ><svg viewBox="0 0 24 24" aria-hidden="true" style="color: #a87400">
          <path
            d="M12 3v15M6 12l6 6 6-6"
            fill="none"
            stroke="currentColor"
            stroke-width="2.2"
            stroke-linecap="round"
            stroke-linejoin="round"
          /></svg
        >{{ loads }}</span
      >
    </div>
    <div class="sf" :class="{ none: safety === null, low: safety !== null && safety < 1 }">
      <span>Min. safety factor</span
      ><strong>{{ safety === null ? 'Not solved' : fmt(safety) }}</strong>
    </div>
    <div class="row-actions">
      <button
        type="button"
        class="icon"
        :aria-label="`Download ${name}.fea`"
        @click="$emit('download')"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path
            d="M12 4v11M7 10l5 5 5-5M5 20h14"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg></button
      ><button
        type="button"
        class="icon del"
        :aria-label="`Delete ${name}`"
        @click="$emit('delete')"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path
            d="M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
      </button>
    </div>
  </li>
</template>

<style scoped>
.study {
  position: relative;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 250px auto auto;
  gap: 16px;
  align-items: center;
  padding: 10px 12px 10px 20px;
  border-top: 1px solid var(--soft);
}
.study:hover {
  background: #f8f9fb;
}
b {
  display: block;
  font-size: 15px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.name {
  padding: 0;
  border: 0;
  background: none;
  font-weight: inherit;
}
.name:hover {
  text-decoration: underline;
}
.name::after {
  content: '';
  position: absolute;
  inset: 0;
}
.meta {
  font-size: 13px;
  color: var(--muted);
}
.setup {
  display: flex;
  gap: 12px;
  font-size: 13px;
  color: var(--muted);
}
.setup span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.setup svg {
  width: 14px;
  height: 14px;
}
.sf {
  display: grid;
  justify-items: end;
  gap: 3px;
  min-width: 76px;
}
.sf span {
  font-size: 11px;
  color: var(--muted);
}
.sf strong {
  font-size: 18px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
}
.sf.low strong {
  color: var(--fail);
}
.sf.none strong {
  font-size: 14px;
  font-weight: 500;
  color: var(--muted);
}
.row-actions {
  position: relative;
  z-index: 1;
  display: flex;
}
.icon {
  width: 32px;
  height: 32px;
  display: grid;
  place-items: center;
  border: 0;
  background: none;
  border-radius: 6px;
  color: var(--muted);
}
.icon:hover {
  background: var(--soft);
  color: var(--ink);
}
.icon.del:hover {
  color: var(--fail);
}
.icon svg {
  width: 18px;
  height: 18px;
}
@media (max-width: 959.98px) {
  .study {
    grid-template-columns: minmax(0, 1fr) auto;
    padding: 10px 8px 10px 14px;
    gap: 4px 12px;
  }
  .setup {
    display: none;
  }
  .sf {
    grid-column: 1;
    grid-row: 2;
    justify-items: start;
  }
  .sf span {
    display: none;
  }
  .sf strong {
    font-size: 14px;
  }
  .row-actions {
    grid-column: 2;
    grid-row: 1 / 3;
  }
}
</style>
