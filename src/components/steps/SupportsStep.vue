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
const forceDirections = ['+X', '-X', '+Y', '-Y', '+Z', '-Z'].map((d) => [d, d] as const)

function supportFits(kind: SupportKind) {
  const { type, ids } = p.selection
  return ids.length > 0 && (kind === 'fixed' || (type === 'face' && ids.length === 1))
}

function anySupportFits() {
  return supportKinds.some(([kind]) => supportFits(kind))
}

function loadFits() {
  return p.selection.type === 'face' && p.selection.ids.length > 0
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
  if (!loadFits()) return
  p.addLoad(kind, [...p.selection.ids])
  p.select(null)
}

function changeSupport(id: number, kind: SupportKind) {
  if (supportFits(kind)) p.updateSupport(id, { target: selectedTarget() })
}

function changeLoad(id: number) {
  if (loadFits()) p.updateLoad(id, { faceIds: [...p.selection.ids] })
}

function selectTarget(type: SupportTarget['type'], ids: number[]) {
  p.select(null)
  for (const id of ids) p.select({ type, id }, true)
}

function targetText(target: SupportTarget) {
  return plural(target.ids.length, target.type)
}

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
      <li v-for="l in p.loads" :key="l.id" @click="selectTarget('face', l.faceIds)">
        <button
          class="target"
          :aria-label="`Select ${LOAD_KINDS[l.kind].label} target in viewer: ${plural(l.faceIds.length, 'face')}`"
          @click.stop="selectTarget('face', l.faceIds)"
        >
          <span class="ico load" aria-hidden="true">↓</span>
          <div>
            <b>{{ LOAD_KINDS[l.kind].label }}</b>
            <small>{{ plural(l.faceIds.length, 'face') }}</small>
          </div>
        </button>
        <label class="value" @click.stop>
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
          :disabled="!loadFits()"
          :aria-label="`Change ${LOAD_KINDS[l.kind].label} target`"
          @click.stop="changeLoad(l.id)"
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
        :disabled="!loadFits()"
        @click="addLoad(kind)"
      >
        {{ k.label }}
      </button>
      <span v-if="!loadFits()" class="help">Select one or more faces on the part.</span>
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
