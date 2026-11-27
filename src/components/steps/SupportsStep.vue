<script setup lang="ts">
import {
  LOAD_KINDS,
  SUPPORT_KINDS,
  useProjectStore,
  type Load,
  type LoadKind,
  type SupportKind,
} from '@/stores/project'
import SegmentedControl from '../SegmentedControl.vue'

const p = useProjectStore()
const supportKinds = Object.entries(SUPPORT_KINDS) as [SupportKind, string][]
const loadKinds = Object.entries(LOAD_KINDS) as [LoadKind, (typeof LOAD_KINDS)[LoadKind]][]
const pressureUnits = [
  ['kPa', 'kPa'],
  ['MPa', 'MPa'],
] as const
const forceUnits = [
  ['N', 'N'],
  ['kg', 'kg'],
] as const
const pressureSenses = [
  ['push', 'Push'],
  ['pull', 'Pull'],
] as const
const forceDirections = ['+X', '-X', '+Y', '-Y', '+Z', '-Z'].map((d) => [d, d] as const)

function updateValue(load: Load, event: Event) {
  const input = event.target as HTMLInputElement
  const value = input.valueAsNumber
  if (Number.isFinite(value) && value > 0) p.updateLoad(load.id, { value })
  else input.value = String(load.value)
}

function directionName(direction: [number, number, number]) {
  const axis = direction.findIndex((n) => n !== 0)
  return axis < 0 ? '' : `${direction[axis]! < 0 ? '-' : '+'}${'XYZ'[axis]}`
}

function setDirection(load: Extract<Load, { kind: 'force' }>, name: string) {
  const direction: [number, number, number] = [0, 0, 0]
  direction['XYZ'.indexOf(name[1]!)] = name[0] === '-' ? -1 : 1
  p.updateLoad(load.id, { direction })
}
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
        @click="p.addSupport(kind, { type: 'face', ids: [] })"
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
            :value="l.value"
            type="number"
            min="0"
            :aria-label="`${LOAD_KINDS[l.kind].label} in ${l.unit}`"
            @change="updateValue(l, $event)"
          />
          {{ l.unit }}
        </label>
        <button
          class="x"
          :aria-label="`Remove ${LOAD_KINDS[l.kind].label}`"
          @click="p.removeLoad(l.id)"
        >
          ×
        </button>
        <div class="settings">
          <SegmentedControl
            v-if="l.kind === 'pressure'"
            :model-value="l.unit"
            :options="pressureUnits"
            label="Pressure unit"
            @update:model-value="p.updateLoad(l.id, { unit: $event })"
          />
          <SegmentedControl
            v-if="l.kind === 'pressure'"
            :model-value="l.sense"
            :options="pressureSenses"
            label="Push or pull"
            @update:model-value="p.updateLoad(l.id, { sense: $event })"
          />
          <template v-else>
            <SegmentedControl
              :model-value="l.unit"
              :options="forceUnits"
              label="Force unit"
              @update:model-value="p.updateLoad(l.id, { unit: $event })"
            />
            <span class="help">Direction in the usage frame</span>
            <SegmentedControl
              :model-value="directionName(l.direction)"
              :options="forceDirections"
              label="Force direction in the usage frame"
              @update:model-value="setDirection(l, $event)"
            />
          </template>
        </div>
      </li>
    </ul>
    <div class="row">
      <span class="help">Add</span>
      <button
        v-for="[kind, k] in loadKinds"
        :key="kind"
        class="btn ghost small"
        @click="p.addLoad(kind, [])"
      >
        {{ k.label }}
      </button>
    </div>
    <label class="toggle"
      ><input v-model="p.selfWeight" type="checkbox" role="switch" /> Include the weight of the
      part</label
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
  flex-wrap: wrap;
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
.settings {
  flex-basis: 100%;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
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
