<script setup lang="ts">
import { onMounted, onUnmounted, watch } from 'vue'
import {
  LOAD_KINDS,
  SUPPORT_KINDS,
  fmt,
  plural,
  useProjectStore,
  validateSupportOrLoad,
  type Load,
  type LoadKind,
  type Support,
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
const baseVertices = () => (p.part ? p.part.mesh.vertexPositions.length / 3 : Infinity)

function supportFits(kind: SupportKind) {
  const { type, ids } = p.selection
  return (
    ids.length > 0 &&
    (kind === 'fixed' ||
      (type === 'face' && ids.length === 1) ||
      (type === 'vertex' && ids.every((id) => id >= baseVertices())))
  )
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
  if (supportFits(kind)) p.addSupport(kind, selectedTarget())
}

function addLoad(kind: LoadKind) {
  if (loadFits(kind)) p.addLoad(kind, selectedTarget())
}

function targetText(target: SupportTarget) {
  if (target.type !== 'vertex' || !p.points.length) return plural(target.ids.length, target.type)
  const base = p.part!.mesh.vertexPositions.length / 3
  const points = target.ids.filter((id) => id >= base).length
  const own = target.ids.length - points
  if (!points) return plural(own, 'vertex')
  return own ? `${plural(own, 'vertex')}, ${plural(points, 'point')}` : plural(points, 'point')
}

function shortValue(load: Load) {
  if (load.kind === 'pressure') return `${fmt(load.value)} ${load.unit}, ${load.sense}`
  const magnitude = Math.hypot(...load.vector)
  const direction = load.vector.map((value) => fmt(magnitude ? value / magnitude : 0))
  return `${fmt(magnitude)} ${load.unit}, (${direction.join(', ')})`
}

function itemText(item: Support | Load) {
  const kind = 'unit' in item ? LOAD_KINDS[item.kind].label : SUPPORT_KINDS[item.kind]
  const value = 'unit' in item ? `, ${shortValue(item)}` : ''
  return `${kind}${value}, ${targetText(item.target)}`
}

function toggle(item: Support | Load) {
  const open = p.openId !== item.id
  p.openId = open ? item.id : null
  if (open) p.selection = { type: item.target.type, ids: [] }
}

function selectedItemTarget(item: Support | Load): SupportTarget {
  return { type: item.target.type, ids: [...item.target.ids] }
}

function highlight(item: Support | Load) {
  window.dispatchEvent(
    new CustomEvent('support-highlight', {
      detail: {
        target: selectedItemTarget(item),
        text: itemText(item),
        color: 'unit' in item ? 'load' : 'support',
      },
    }),
  )
}

function clearHighlight() {
  window.dispatchEvent(new CustomEvent('support-highlight', { detail: null }))
}

let hoveredId: number | null = null
let focusedId: number | null = null
let activeId: number | null = null

function findItem(id: number) {
  return [...p.supports, ...p.loads].find((item) => item.id === id)
}

function restoreHighlight() {
  if (hoveredId !== null && !findItem(hoveredId)) hoveredId = null
  if (focusedId !== null && !findItem(focusedId)) focusedId = null
  if (
    activeId === null ||
    (activeId !== hoveredId && activeId !== focusedId && activeId !== p.openId)
  )
    activeId = hoveredId ?? focusedId ?? p.openId
  const item = findItem(activeId ?? -1)
  if (item) highlight(item)
  else clearHighlight()
}

function mouseEnter(item: Support | Load) {
  hoveredId = item.id
  activeId = item.id
  highlight(item)
}

function mouseLeave() {
  hoveredId = null
  restoreHighlight()
}

function focusIn(item: Support | Load) {
  focusedId = item.id
  activeId = item.id
  highlight(item)
}

function focusOut(id: number, event: FocusEvent) {
  const card = event.currentTarget as HTMLElement
  const next = event.relatedTarget
  if (next instanceof Node && card.contains(next)) return
  if (focusedId === id) focusedId = null
  restoreHighlight()
}

watch(
  () => [p.supports, p.loads],
  () => {
    if (hoveredId !== null || focusedId !== null || p.openId !== null) restoreHighlight()
  },
  { deep: true, flush: 'sync' },
)

watch(() => p.openId, restoreHighlight, { flush: 'sync' })

function escape(event: KeyboardEvent) {
  if (event.key !== 'Escape') return
  p.openId = null
  p.pickingPoint = false
}

onMounted(() => {
  window.addEventListener('keydown', escape)
  restoreHighlight()
})
onUnmounted(() => {
  window.removeEventListener('keydown', escape)
  clearHighlight()
})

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

type WithRadius = Support | Extract<Load, { kind: 'force' }>

function radiusT(item: WithRadius) {
  const diagonal = p.part ? Math.hypot(...p.part.size) : 0
  const radius = item.radius ?? 0
  if (diagonal <= 0 || !Number.isFinite(radius)) return 0.01
  return Math.min(1, Math.max(0.01, Math.sqrt(Math.max(0, radius) / diagonal)))
}

function updateRadius(item: WithRadius, event: Event) {
  const t = (event.target as HTMLInputElement).valueAsNumber
  const radius = t ** 2 * (p.part ? Math.hypot(...p.part.size) : 0)
  if (!Number.isFinite(radius) || radius <= 0) return
  if ('unit' in item) p.updateLoad(item.id, { radius })
  else p.updateSupport(item.id, { radius })
}
</script>

<template>
  <div class="field row">
    <button
      type="button"
      class="btn ghost small"
      :aria-pressed="p.pickingPoint"
      @click="p.pickingPoint = !p.pickingPoint"
    >
      Select arbitrary point
    </button>
  </div>
  <div class="field">
    <span class="label">Supports</span>
    <ul class="items">
      <li
        v-for="s in p.supports"
        :key="s.id"
        @mouseenter="mouseEnter(s)"
        @mouseleave="mouseLeave"
        @focusin="focusIn(s)"
        @focusout="focusOut(s.id, $event)"
      >
        <button
          class="target"
          :aria-expanded="p.openId === s.id"
          :aria-label="`${p.openId === s.id ? 'Close' : 'Open'} ${SUPPORT_KINDS[s.kind]}`"
          @click="toggle(s)"
        >
          <span class="ico support" aria-hidden="true">⊗</span>
          <b>{{ SUPPORT_KINDS[s.kind] }}</b>
          <small>{{ targetText(s.target) }}</small>
        </button>
        <button
          class="x"
          :aria-label="`Remove ${SUPPORT_KINDS[s.kind]}`"
          @click.stop="p.removeSupport(s.id)"
        >
          ×
        </button>
        <div v-if="p.openId === s.id" class="card-details" @click.stop>
          <button
            type="button"
            class="btn ghost small edit-features"
            :aria-pressed="p.editingFeatures"
            @click="p.toggleFeatureEditing()"
          >
            Edit features
          </button>
          <small
            >Target: {{ targetText(s.target)
            }}<span v-if="p.editingFeatures">. Click the part to change it.</span></small
          >
          <div v-if="s.target.type !== 'face'" class="row">
            <label class="help" :for="`support-radius-${s.id}`">Radius</label>
            <input
              :id="`support-radius-${s.id}`"
              :value="radiusT(s)"
              type="range"
              min="0.01"
              max="1"
              step="0.01"
              aria-label="Support radius"
              @input="updateRadius(s, $event)"
            />
            <output :for="`support-radius-${s.id}`">{{ fmt(s.radius ?? 0) }} {{ p.unit }}</output>
          </div>
          <p v-if="validateSupportOrLoad(s, baseVertices())" class="error" role="alert">
            {{ validateSupportOrLoad(s, baseVertices()) }}
          </p>
        </div>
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
      <li
        v-for="l in p.loads"
        :key="l.id"
        @mouseenter="mouseEnter(l)"
        @mouseleave="mouseLeave"
        @focusin="focusIn(l)"
        @focusout="focusOut(l.id, $event)"
      >
        <button
          class="target"
          :aria-expanded="p.openId === l.id"
          :aria-label="`${p.openId === l.id ? 'Close' : 'Open'} ${LOAD_KINDS[l.kind].label}`"
          @click="toggle(l)"
        >
          <span class="ico load" aria-hidden="true">↓</span>
          <b>{{ LOAD_KINDS[l.kind].label }}</b>
          <small>{{ shortValue(l) }}</small>
          <small>{{ targetText(l.target) }}</small>
        </button>
        <button
          class="x"
          :aria-label="`Remove ${LOAD_KINDS[l.kind].label}`"
          @click.stop="p.removeLoad(l.id)"
        >
          ×
        </button>
        <div v-if="p.openId === l.id" class="card-details" @click.stop>
          <button
            type="button"
            class="btn ghost small edit-features"
            :aria-pressed="p.editingFeatures"
            @click="p.toggleFeatureEditing()"
          >
            Edit features
          </button>
          <small
            >Target: {{ targetText(l.target)
            }}<span v-if="p.editingFeatures">. Click the part to change it.</span></small
          >
          <div class="settings">
            <label v-if="l.kind === 'pressure'" class="value">
              <input
                :value="l.value"
                type="number"
                min="0"
                :aria-label="`${LOAD_KINDS[l.kind].label} in ${l.unit}`"
                @change="updateValue(l, $event)"
              />
              {{ l.unit }}
            </label>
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
              <div class="vectors">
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
              </div>
              <div v-if="l.target.type !== 'face'" class="row">
                <label class="help" :for="`load-radius-${l.id}`">Radius</label>
                <input
                  :id="`load-radius-${l.id}`"
                  :value="radiusT(l)"
                  type="range"
                  min="0.01"
                  max="1"
                  step="0.01"
                  aria-label="Load radius"
                  @input="updateRadius(l, $event)"
                />
                <output :for="`load-radius-${l.id}`">{{ fmt(l.radius ?? 0) }} {{ p.unit }}</output>
              </div>
            </template>
          </div>
          <p v-if="validateSupportOrLoad(l)" class="error" role="alert">
            {{ validateSupportOrLoad(l) }}
          </p>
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
  font-size: 14px;
  white-space: nowrap;
}
li small {
  color: var(--muted);
}
.value,
.vector {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 13px;
  color: var(--muted);
}
.value input {
  width: 10ch;
}
.vectors {
  display: flex;
  flex-basis: 100%;
  gap: 8px;
}
.vector {
  flex: 1;
  min-width: 0;
}
.vector input {
  flex: 1;
  width: 0;
  min-width: 0;
}
.card-details {
  flex-basis: 100%;
  display: grid;
  gap: 8px;
}
.card-details > small {
  line-height: 1.45;
}
.card-details .error {
  margin: 0;
}
.edit-features {
  justify-self: start;
}
.btn[aria-pressed='true'] {
  border-color: var(--ink);
  background: var(--ink);
  color: #fff;
}
.settings {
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
  flex: none;
}
.target {
  display: flex;
  align-items: center;
  flex: 1;
  gap: 10px;
  min-width: 0;
  padding: 0;
  border: 0;
  background: none;
  color: inherit;
  font: inherit;
  text-align: left;
}
.target > small {
  white-space: nowrap;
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
