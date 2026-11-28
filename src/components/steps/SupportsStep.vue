<script setup lang="ts">
import {
  LOAD_KINDS,
  SUPPORT_KINDS,
  fmt,
  plural,
  useProjectStore,
  type Load,
  type LoadKind,
  type SupportKind,
  type SupportTarget,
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
function supportFits(kind: SupportKind) {
  const { type, ids } = p.selection
  return ids.length > 0 && (kind === 'fixed' || (type === 'face' && ids.length === 1))
}

function anySupportFits() {
  return supportKinds.some(([kind]) => supportFits(kind))
}

function loadFits(kind: LoadKind) {
  return p.selection.ids.length > 0 && (kind === 'force' || p.selection.type === 'face')
}

function selectedTarget(): SupportTarget {
  return { type: p.selection.type, ids: [...p.selection.ids] }
}

function addSupport(kind: SupportKind) {
  if (!supportFits(kind)) return
  p.addSupport(kind, selectedTarget())
  p.select(null)
}

function addLoad(kind: LoadKind) {
  if (!loadFits(kind)) return
  p.addLoad(kind, selectedTarget())
  p.select(null)
}

function changeSupport(id: number, kind: SupportKind) {
  if (supportFits(kind)) p.updateSupport(id, { target: selectedTarget() })
}

function changeLoad(id: number, kind: LoadKind) {
  if (loadFits(kind)) p.updateLoad(id, { target: selectedTarget() })
}

function selectTarget(type: SupportTarget['type'], ids: number[]) {
  p.select(null)
  for (const id of ids) p.select({ type, id }, true)
}

function targetText(target: SupportTarget) {
  return plural(target.ids.length, target.type)
}

function updateValue(load: Extract<Load, { kind: 'pressure' }>, event: Event) {
  const input = event.target as HTMLInputElement
  const value = input.valueAsNumber
  if (Number.isFinite(value) && value > 0) p.updateLoad(load.id, { value })
  else input.value = String(load.value)
}

function updateVector(load: Extract<Load, { kind: 'force' }>, axis: number, event: Event) {
  const input = event.target as HTMLInputElement
  const value = input.valueAsNumber
  if (!Number.isFinite(value)) {
    input.value = String(load.vector[axis])
    return
  }
  const vector = [...load.vector] as [number, number, number]
  vector[axis] = value
  p.updateLoad(load.id, { vector })
}

function updateRadius(load: Extract<Load, { kind: 'force' }>, event: Event) {
  const input = event.target as HTMLInputElement
  const radius = input.valueAsNumber
  if (Number.isFinite(radius) && radius > 0) p.updateLoad(load.id, { radius })
  else input.value = String(load.radius)
}
</script>

<template>
  <div class="field">
    <span class="label">Supports</span>
    <ul class="items">
      <li v-for="s in p.supports" :key="s.id" @click="selectTarget(s.target.type, s.target.ids)">
        <button
          class="target"
          :aria-label="`Select ${SUPPORT_KINDS[s.kind]} target in viewer: ${targetText(s.target)}`"
          @click.stop="selectTarget(s.target.type, s.target.ids)"
        >
          <span class="ico support" aria-hidden="true">⊗</span>
          <div>
            <b>{{ SUPPORT_KINDS[s.kind] }}</b>
            <small>{{ targetText(s.target) }}</small>
          </div>
        </button>
        <button
          class="btn ghost small"
          :disabled="!supportFits(s.kind)"
          :aria-label="`Change ${SUPPORT_KINDS[s.kind]} target`"
          @click.stop="changeSupport(s.id, s.kind)"
        >
          Change
        </button>
        <button
          class="x"
          :aria-label="`Remove ${SUPPORT_KINDS[s.kind]}`"
          @click.stop="p.removeSupport(s.id)"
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
        :disabled="!supportFits(kind)"
        @click="addSupport(kind)"
      >
        {{ label }}
      </button>
      <span v-if="!anySupportFits()" class="help"
        >Select faces, edges or vertices on the part.</span
      >
    </div>
  </div>
  <div class="field">
    <span class="label">Loads</span>
    <ul class="items">
      <li v-for="l in p.loads" :key="l.id" @click="selectTarget(l.target.type, l.target.ids)">
        <button
          class="target"
          :aria-label="`Select ${LOAD_KINDS[l.kind].label} target in viewer: ${targetText(l.target)}`"
          @click.stop="selectTarget(l.target.type, l.target.ids)"
        >
          <span class="ico load" aria-hidden="true">↓</span>
          <div>
            <b>{{ LOAD_KINDS[l.kind].label }}</b>
            <small>{{ targetText(l.target) }}</small>
          </div>
        </button>
        <label v-if="l.kind === 'pressure'" class="value" @click.stop>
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
          class="btn ghost small"
          :disabled="!loadFits(l.kind)"
          :aria-label="`Change ${LOAD_KINDS[l.kind].label} target`"
          @click.stop="changeLoad(l.id, l.kind)"
        >
          Change
        </button>
        <button
          class="x"
          :aria-label="`Remove ${LOAD_KINDS[l.kind].label}`"
          @click.stop="p.removeLoad(l.id)"
        >
          ×
        </button>
        <small class="resultant"
          >Resultant: ({{ p.resultant(l).map(fmt).join(', ') }}) N. Magnitude:
          {{ fmt(Math.hypot(...p.resultant(l))) }} N ({{
            fmt(Math.hypot(...p.resultant(l)) / 9.81)
          }}
          kg).</small
        >
        <div class="settings" @click.stop>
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
            <span class="help">Vector in the usage frame</span>
            <label v-for="(component, axis) in l.vector" :key="axis" class="vector">
              {{ 'XYZ'[axis] }}
              <input
                :value="component"
                type="number"
                step="any"
                :aria-label="`Force ${'XYZ'[axis]} in ${l.unit}`"
                @change="updateVector(l, axis, $event)"
              />
              {{ l.unit }}
            </label>
            <label v-if="l.target.type !== 'face'" class="vector">
              Radius
              <input
                :value="l.radius"
                type="number"
                min="0"
                step="any"
                aria-label="Load radius"
                @change="updateRadius(l, $event)"
              />
              {{ p.unit }}
            </label>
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
        :disabled="!loadFits(kind)"
        @click="addLoad(kind)"
      >
        {{ k.label }}
      </button>
      <span class="help">Pressure uses faces. Force uses faces, edges or vertices.</span>
    </div>
    <p class="help">
      Total: {{ fmt(Math.hypot(...p.totalLoad)) }} N ({{ fmt(Math.hypot(...p.totalLoad) / 9.81) }}
      kg).
    </p>
    <label class="toggle"
      ><input v-model="p.selfWeight" type="checkbox" role="switch" /> Include the weight of the
      part</label
    >
    <p v-if="p.selfWeight" class="help">
      Weight of the part: {{ fmt(p.partWeight) }} N
      <span>({{ fmt((p.partWeight / 9.81) * 1000) }} g) with {{ p.filament }}.</span>
    </p>
  </div>
  <div class="field">
    <span class="label">Checks</span>
    <ul class="checks">
      <li v-for="(c, i) in p.supportChecks" :key="i">
        <span class="mark" :class="{ ok: c.ok }" aria-hidden="true">{{ c.ok ? '✓' : '✗' }}</span>
        <span>{{ c.text }}<span class="sr-only">{{ c.ok ? ' Done.' : ' Not done.' }}</span></span>
      </li>
    </ul>
  </div>
</template>

<style scoped>
.checks {
  list-style: none;
  padding: 0;
  margin: 0;
  display: grid;
  gap: 8px;
  font-size: 14px;
}
.checks li {
  display: flex;
  gap: 10px;
  align-items: center;
}
.mark {
  width: 20px;
  height: 20px;
  border-radius: 50%;
  background: var(--fail);
  color: #fff;
  display: grid;
  place-items: center;
  font-size: 12px;
  flex: none;
}
.mark.ok {
  background: var(--safe);
}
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
.items > li {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px 4px;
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
.value input {
  width: 10ch;
}
.vector {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 13px;
  color: var(--muted);
}
.vector input {
  width: 8ch;
}
.resultant {
  flex-basis: 100%;
}
.settings {
  flex-basis: 100%;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.x {
  padding: 0;
  border: 0;
  background: none;
  color: var(--muted);
  font-size: 18px;
}
.target {
  display: flex;
  align-items: center;
  flex: 1;
  gap: 10px;
  padding: 0;
  border: 0;
  background: none;
  color: inherit;
  font: inherit;
  text-align: left;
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
