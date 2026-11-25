<script setup lang="ts">
import {
  LOAD_KINDS,
  SUPPORT_KINDS,
  useProjectStore,
  type LoadKind,
  type SupportKind,
} from '@/stores/project'

const p = useProjectStore()
const supportKinds = Object.entries(SUPPORT_KINDS) as [SupportKind, string][]
const loadKinds = Object.entries(LOAD_KINDS) as [LoadKind, (typeof LOAD_KINDS)[LoadKind]][]
</script>

<template>
  <div class="field">
    <span class="label">Supports</span>
    <ul class="items">
      <li v-for="s in p.supports" :key="s.id">
        <span class="ico support" aria-hidden="true">⊗</span>
        <div>
          <b>{{ SUPPORT_KINDS[s.kind] }}</b>
          <small>No face selected</small>
        </div>
        <button
          class="x"
          :aria-label="`Remove ${SUPPORT_KINDS[s.kind]}`"
          @click="p.removeSupport(s.id)"
        >
          ×
        </button>
      </li>
    </ul>
    <div class="row">
      <span class="help">Add</span>
      <button
        v-for="[kind, label] in supportKinds"
        :key="kind"
        class="btn ghost small"
        @click="p.addSupport(kind)"
      >
        {{ label }}
      </button>
    </div>
  </div>
  <div class="field">
    <span class="label">Loads</span>
    <ul class="items">
      <li v-for="l in p.loads" :key="l.id">
        <span class="ico load" aria-hidden="true">↓</span>
        <div>
          <b>{{ LOAD_KINDS[l.kind].label }}</b>
          <small>No face selected</small>
        </div>
        <label class="value">
          <input
            v-model.number="l.value"
            type="number"
            min="0"
            :aria-label="`${LOAD_KINDS[l.kind].label} in ${LOAD_KINDS[l.kind].unit}`"
          />
          {{ LOAD_KINDS[l.kind].unit }}
        </label>
        <button
          class="x"
          :aria-label="`Remove ${LOAD_KINDS[l.kind].label}`"
          @click="p.removeLoad(l.id)"
        >
          ×
        </button>
      </li>
    </ul>
    <div class="row">
      <span class="help">Add</span>
      <button
        v-for="[kind, k] in loadKinds"
        :key="kind"
        class="btn ghost small"
        @click="p.addLoad(kind)"
      >
        {{ k.label }}
      </button>
    </div>
    <label class="toggle"
      ><input v-model="p.selfWeight" type="checkbox" /> Include the weight of the part</label
    >
  </div>
</template>

<style scoped>
.items {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 6px;
}
.items:empty {
  display: none;
}
li {
  display: flex;
  align-items: center;
  gap: 10px;
  border: 1px solid var(--line);
  border-radius: 10px;
  padding: 10px 12px;
}
.ico {
  width: 30px;
  height: 30px;
  border-radius: 8px;
  display: grid;
  place-items: center;
  flex: none;
  color: #fff;
}
.support {
  background: var(--ink);
}
.load {
  background: var(--filament);
}
li b {
  display: block;
  font-size: 14px;
}
li small {
  color: var(--muted);
}
.value {
  margin-left: auto;
  font-size: 13px;
  color: var(--muted);
}
.x {
  border: 0;
  background: none;
  color: var(--muted);
  font-size: 18px;
}
li > div + .x {
  margin-left: auto;
}
.toggle {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 14px;
}
.toggle input {
  accent-color: var(--filament);
  width: 18px;
  height: 18px;
}
</style>
