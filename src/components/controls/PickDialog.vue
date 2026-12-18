<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, useTemplateRef, watch } from 'vue'
import { faceAreas } from '@/model/mesh'
import { partToUsage, type Vector3 } from '@/model/orientation'
import {
  SUPPORT_KINDS,
  fmt,
  targetText,
  useProjectStore,
  validateSupportOrLoad,
  type Load,
  type LoadKind,
  type Support,
  type SupportKind,
} from '@/stores/project'
import InfoTip from './InfoTip.vue'
import KindIcon from './KindIcon.vue'
import SegmentedControl from './SegmentedControl.vue'

const p = useProjectStore()
const root = useTemplateRef<HTMLElement>('root')
const supportKinds = Object.entries(SUPPORT_KINDS) as [SupportKind, string][]
const supportLines: Record<SupportKind, string> = {
  fixed: 'The area does not move.',
  rests: 'Slides on the area. Cannot go in.',
  lift: 'Slides and can lift off.',
  contact: 'Touches side B. Cannot go through.',
}
const loadKinds = [
  ['force', 'Force'],
  ['pressure', 'Pressure'],
] as const
const pressureUnits = [
  ['kPa', 'kPa'],
  ['MPa', 'MPa'],
] as const
const forceUnits = [
  ['N', 'N'],
  ['kg', 'kg'],
] as const
const otherDirections = [
  ['free', 'Free'],
  ['fixed', 'Fixed'],
] as const
const CHOICES = { support: 'Support', load: 'Load', displacement: 'Displacement' }
const pressureSenses = [
  ['push', 'Push'],
  ['pull', 'Pull'],
] as const
const RESTING_REASON = 'Resting needs faces or picked points.'
const baseVertices = () => (p.part ? p.part.mesh.vertexPositions.length / 3 : Infinity)

const item = computed(() => [...p.supports, ...p.loads].find((entry) => entry.id === p.openId))
const support = computed(() =>
  item.value && !('unit' in item.value) ? (item.value as Support) : undefined,
)
const load = computed(() => (item.value && 'unit' in item.value ? item.value : undefined))
const force = computed(() => (load.value && 'vector' in load.value ? load.value : undefined))
const displacement = computed(() => (load.value?.kind === 'displacement' ? load.value : undefined))
const vectorName = computed(() => (displacement.value ? 'Displacement' : 'Force'))
const target = computed(() => item.value?.target ?? p.selection)
const title = computed(() => targetText(target.value, baseVertices()))
const error = computed(() => (item.value ? validateSupportOrLoad(item.value, baseVertices()) : ''))
const choosingTarget = computed(() => !item.value && !!p.pick?.clicked?.open)
const canGoBack = computed(
  () => !item.value && (!!p.pick?.choice || (!!p.pick?.clicked && !p.pick.clicked.open)),
)

function chooseTarget(point: boolean) {
  const clicked = p.pick!.clicked!
  clicked.open = false
  if (point) p.addPoint(clicked.point)
}

function back() {
  const pick = p.pick!
  if (pick.choice) pick.choice = null
  else if (pick.clicked) {
    pick.clicked.open = true
    pick.point = pick.clicked.point
    p.setTarget(pick.clicked.target)
  }
}

function copyTarget() {
  return { type: target.value.type, ids: [...target.value.ids] }
}

function supportFits(kind: SupportKind) {
  const { type, ids } = target.value
  return (
    kind === 'fixed' ||
    kind === 'contact' ||
    type === 'face' ||
    (type === 'vertex' && ids.every((id) => id >= baseVertices()))
  )
}

function chooseSupport(kind: SupportKind) {
  if (support.value) p.updateSupport(support.value.id, { kind })
  else p.addSupport(kind, copyTarget())
}

function chooseLoad(kind: LoadKind | undefined) {
  if (!kind) return
  if (load.value) p.updateLoad(load.value.id, { kind })
  else p.addLoad(kind, copyTarget())
}

function remove() {
  if (support.value) p.removeSupport(support.value.id)
  else if (load.value) p.removeLoad(load.value.id)
}

const magnitude = computed(() => (force.value ? Math.hypot(...force.value.vector) : 0))
const direction = computed(() =>
  force.value && magnitude.value
    ? force.value.vector.map((value) => value / magnitude.value)
    : [0, 0, -1],
)
const axis = computed(() =>
  direction.value.findIndex((value) => Math.abs(Math.abs(value) - 1) < 1e-9),
)
const normal = computed<Vector3 | null>(() => {
  if (!p.part || target.value.type !== 'face') return null
  const areas = faceAreas(p.part.mesh)
  const sum: Vector3 = [0, 0, 0]
  for (const id of target.value.ids)
    for (let i = 0; i < 3; i++) sum[i] = sum[i]! - (areas[id]?.vector[i] ?? 0)
  const usage = partToUsage(sum, p.rotation)
  const length = Math.hypot(...usage)
  return length ? (usage.map((value) => value / length) as Vector3) : null
})
const along = (vector: number[]) =>
  vector.reduce((sum, value, i) => sum + value * direction.value[i]!, 0)
const mode = ref<'axis' | 'normal' | 'custom'>('axis')
watch(
  () => p.openId,
  () => {
    mode.value =
      axis.value >= 0
        ? 'axis'
        : normal.value && Math.abs(Math.abs(along(normal.value)) - 1) < 1e-9
          ? 'normal'
          : 'custom'
  },
  { immediate: true },
)
const flipped = computed(() =>
  mode.value === 'normal'
    ? along(normal.value ?? [0, 0, 0]) < 0
    : mode.value === 'axis' && axis.value >= 0 && direction.value[axis.value]! < 0,
)
const directionText = computed(() => {
  const i = axis.value
  if (i < 0) return `(${direction.value.map(fmt).join(', ')})`
  const down = direction.value[i]! < 0
  return `${i === 2 ? (down ? '↓ ' : '↑ ') : ''}${down ? '−' : '+'}${'XYZ'[i]}`
})

function setVector(unitVector: number[], size = magnitude.value) {
  if (force.value)
    p.updateLoad(force.value.id, {
      vector: unitVector.map((value) => value * size) as [number, number, number],
    })
}

function pickAxis(i: number) {
  const sign = flipped.value ? -1 : 1
  mode.value = 'axis'
  setVector([0, 1, 2].map((j) => (j === i ? sign : 0)))
}

function pickNormal() {
  if (!normal.value) return
  const sign = flipped.value ? -1 : 1
  mode.value = 'normal'
  setVector(normal.value.map((value) => value * sign))
}

function updateMagnitude(event: Event) {
  const input = event.target as HTMLInputElement
  const value = input.valueAsNumber
  const valid = Number.isFinite(value) && value > 0
  if (valid) setVector(direction.value, value)
  else input.value = String(magnitude.value)
  return valid
}

function updateValue(pressure: Extract<Load, { kind: 'pressure' }>, event: Event) {
  const input = event.target as HTMLInputElement
  const value = input.valueAsNumber
  const valid = Number.isFinite(value) && value > 0
  if (valid) p.updateLoad(pressure.id, { value })
  else input.value = String(pressure.value)
  return valid
}

// Prevented so the browser does not also fire change for the same Enter.
function enter(event: KeyboardEvent, apply: (event: Event) => boolean) {
  if (event.isComposing) return
  event.preventDefault()
  if (apply(event)) p.closePick()
}

function updateVector(axisIndex: number, event: Event) {
  const input = event.target as HTMLInputElement
  const value = input.valueAsNumber
  if (!force.value) return
  if (!Number.isFinite(value)) {
    input.value = String(force.value.vector[axisIndex])
    return
  }
  const vector = [...force.value.vector] as [number, number, number]
  vector[axisIndex] = value
  p.updateLoad(force.value.id, { vector })
}

const radiusItem = computed(() =>
  target.value.type === 'face' || support.value?.kind === 'contact'
    ? undefined
    : (support.value ?? force.value),
)
const radiusMin = computed(() => (support.value || displacement.value ? 0 : 0.01))
const diagonal = () => (p.part ? Math.hypot(...p.part.size) : 0)

function radiusT(radius = 0) {
  if (diagonal() <= 0 || !Number.isFinite(radius)) return radiusMin.value
  return Math.min(1, Math.max(radiusMin.value, Math.sqrt(Math.max(0, radius) / diagonal())))
}

function setRadius(radius: number) {
  const entry = radiusItem.value
  if (!entry || !Number.isFinite(radius) || radius < 0 || (radiusMin.value > 0 && radius <= 0))
    return false
  if ('unit' in entry) p.updateLoad(entry.id, { radius })
  else p.updateSupport(entry.id, { radius })
  return true
}

function updateRadius(event: Event) {
  setRadius((event.target as HTMLInputElement).valueAsNumber ** 2 * diagonal())
}

function typeRadius(event: Event) {
  const input = event.target as HTMLInputElement
  if (!setRadius(input.valueAsNumber)) input.value = String(radiusValue.value)
}

const radiusValue = computed(() => Math.round((radiusItem.value?.radius ?? 0) * 100) / 100)

function escape(event: KeyboardEvent) {
  if (event.key === 'Escape') p.closePick()
}

function focusFirst() {
  root.value
    ?.querySelector<HTMLElement>('button:not(.close), input')
    ?.focus({ preventScroll: true })
}

watch(choosingTarget, (open) => open && focusFirst(), { flush: 'post' })

let returnFocus: Element | null = null
onMounted(() => {
  returnFocus = document.activeElement
  focusFirst()
  window.addEventListener('keydown', escape)
})
onUnmounted(() => {
  window.removeEventListener('keydown', escape)
  if (returnFocus instanceof HTMLElement && returnFocus.isConnected) returnFocus.focus()
})
</script>

<template>
  <div ref="root" class="pick" role="dialog" :aria-label="title">
    <header>
      <button v-if="canGoBack" type="button" class="icon-btn" aria-label="Back" @click="back">
        ‹
      </button>
      <b>{{ title }}</b>
      <span v-if="p.pick?.choice" :class="p.pick.choice"> · {{ CHOICES[p.pick.choice] }} </span>
      <button type="button" class="icon-btn close" aria-label="Close" @click="p.closePick()">
        ×
      </button>
    </header>

    <p v-if="p.step === 0" class="help">
      Deletes the selected faces. The supports and the loads are cleared.
    </p>
    <div v-else-if="choosingTarget" class="first">
      <button type="button" class="choice target" @click="chooseTarget(false)">
        <b>Select {{ target.type }}</b>
        <small>Uses all of the {{ target.type }}</small>
      </button>
      <button type="button" class="choice target" @click="chooseTarget(true)">
        <b>Select clicked point</b>
        <small>Uses an area around the point</small>
      </button>
    </div>
    <div v-else-if="!p.pick?.choice" class="first">
      <button type="button" class="choice support" @click="p.pick!.choice = 'support'">
        <KindIcon kind="fixed" />
        <b>Support</b>
        <small>Holds the part</small>
      </button>
      <button
        type="button"
        class="choice load"
        @click="
          p.pick!.choice = 'load';
          if (target.type !== 'face') chooseLoad('force')
        "
      >
        <KindIcon kind="load" />
        <b>Load</b>
        <small>Pushes or pulls</small>
      </button>
      <button
        type="button"
        class="choice displacement"
        @click="
          p.pick!.choice = 'displacement';
          chooseLoad('displacement')
        "
      >
        <KindIcon kind="displacement" />
        <b>Displacement</b>
        <small>Moves the area by a set distance</small>
      </button>
    </div>

    <div v-else-if="p.pick.choice === 'support'" class="group cards" role="group" aria-label="Kind">
      <div v-for="[kind, label] in supportKinds" :key="kind" class="slot">
        <button
          type="button"
          class="card"
          :class="kind === 'fixed' ? 'fixed' : 'resting'"
          :aria-pressed="support?.kind === kind"
          :disabled="!supportFits(kind)"
          :data-tip="supportFits(kind) ? undefined : RESTING_REASON"
          @click="chooseSupport(kind)"
        >
          <KindIcon :kind="kind" />
          <span>
            <b>{{ label }}</b>
            <small>{{ supportLines[kind] }}</small>
          </span>
        </button>
        <InfoTip v-if="kind === 'lift' || kind === 'contact'" clock />
      </div>
      <small v-if="!supportFits('rests')" class="reason">{{ RESTING_REASON }}</small>
    </div>

    <template v-else>
      <div v-if="!displacement" class="group">
        <SegmentedControl
          :model-value="load?.kind"
          :options="loadKinds"
          :disabled="{ pressure: target.type === 'face' ? '' : 'Pressure needs a face.' }"
          label="Load kind"
          class="wide"
          @update:model-value="chooseLoad"
        />
        <small v-if="target.type !== 'face'" class="reason">Pressure needs a face.</small>
      </div>
      <template v-if="force">
        <div class="row">
          <label class="help" for="pick-value">Value</label>
          <input
            id="pick-value"
            :value="magnitude"
            type="number"
            min="0"
            step="any"
            :aria-label="`${vectorName} in ${force.unit}`"
            @change="updateMagnitude"
            @keydown.enter="enter($event, updateMagnitude)"
          />
          <span v-if="displacement" class="help">mm</span>
          <SegmentedControl
            v-else
            :model-value="force.unit"
            :options="forceUnits"
            label="Force unit"
            @update:model-value="p.updateLoad(force.id, { unit: $event })"
          />
          <small v-if="!displacement" class="help">
            = {{ fmt(force.unit === 'N' ? magnitude / 9.81 : magnitude * 9.81) }}
            {{ force.unit === 'N' ? 'kg' : 'N' }}
          </small>
        </div>
        <div class="group">
          <span class="help">Direction <b>{{ directionText }}</b></span>
          <div class="directions" role="group" aria-label="Direction">
            <button
              v-for="(name, i) in 'XYZ'"
              :key="name"
              type="button"
              :aria-pressed="mode === 'axis' && axis === i"
              @click="pickAxis(i)"
            >
              {{ flipped ? '−' : '+' }}{{ name }}
            </button>
            <button
              type="button"
              :aria-pressed="mode === 'normal'"
              :disabled="!normal"
              :data-tip="normal ? undefined : 'Normal needs a face.'"
              @click="pickNormal"
            >
              ⊥ Normal
            </button>
            <button
              type="button"
              :aria-pressed="mode === 'normal' ? flipped : undefined"
              @click="setVector(direction.map((value) => -value))"
            >
              ⇅ Flip
            </button>
            <button
              type="button"
              class="custom"
              :aria-pressed="mode === 'custom'"
              @click="mode = 'custom'"
            >
              Custom X, Y, Z
            </button>
          </div>
          <small v-if="!normal" class="reason">Normal needs a face.</small>
          <div v-if="mode === 'custom'" class="vectors">
            <label v-for="(component, i) in force.vector" :key="i" class="vector">
              {{ 'XYZ'[i] }}
              <input
                :value="component"
                type="number"
                step="any"
                :aria-label="`${vectorName} ${'XYZ'[i]} in ${force.unit}`"
                @change="updateVector(i, $event)"
              />
            </label>
          </div>
        </div>
        <div v-if="displacement" class="row">
          <span class="help">Other directions</span>
          <SegmentedControl
            :model-value="displacement.others"
            :options="otherDirections"
            label="Other directions"
            @update:model-value="p.updateLoad(displacement.id, { others: $event })"
          />
        </div>
      </template>
      <div v-else-if="load?.kind === 'pressure'" class="row">
        <label class="help" for="pick-value">Value</label>
        <input
          id="pick-value"
          :value="load.value"
          type="number"
          min="0"
          :aria-label="`Pressure in ${load.unit}`"
          @change="updateValue(load, $event)"
          @keydown.enter="enter($event, updateValue.bind(null, load))"
        />
        <SegmentedControl
          :model-value="load.unit"
          :options="pressureUnits"
          label="Pressure unit"
          @update:model-value="p.updateLoad(load.id, { unit: $event })"
        />
        <SegmentedControl
          :model-value="load.sense"
          :options="pressureSenses"
          label="Push or pull"
          @update:model-value="p.updateLoad(load.id, { sense: $event })"
        />
      </div>
    </template>

    <div v-if="support?.kind === 'contact'" class="row">
      <span class="help">Side B</span>
      <small>{{
        support.bFaces?.length ? targetText({ type: 'face', ids: support.bFaces }) : 'No faces'
      }}</small>
      <button
        type="button"
        class="btn small"
        :class="{ ghost: !p.pick?.sideB }"
        :aria-pressed="!!p.pick?.sideB"
        @click="p.pick!.sideB = !p.pick!.sideB"
      >
        {{ p.pick?.sideB ? 'Done' : 'Pick faces' }}
      </button>
    </div>

    <div v-if="radiusItem" class="row">
      <label class="help" for="pick-radius">Radius</label>
      <input
        id="pick-radius"
        class="radius"
        :value="radiusValue"
        type="number"
        :min="radiusMin"
        step="any"
        @change="typeRadius"
      />
      <span class="help">{{ p.unit }}</span>
      <input
        :value="radiusT(radiusItem.radius)"
        type="range"
        :min="radiusMin"
        max="1"
        step="0.01"
        aria-label="Radius slider"
        @input="updateRadius"
      />
    </div>

    <p v-if="error" class="error" role="alert">{{ error }}</p>

    <button
      type="button"
      class="link add-more"
      :aria-pressed="p.pick?.addMore"
      @click="p.pick!.addMore = !p.pick!.addMore"
    >
      Add more
    </button>

    <footer>
      <button
        v-if="p.step === 0"
        type="button"
        class="btn small danger"
        :disabled="p.simplifying"
        @click="p.deleteFaces(p.selection.ids)"
      >
        Delete
      </button>
      <template v-if="item">
        <button type="button" class="btn small danger" @click="remove">Delete</button>
        <button type="button" class="btn small" @click="p.closePick()">Done</button>
      </template>
      <button v-else type="button" class="btn ghost small" @click="p.closePick()">Cancel</button>
    </footer>
  </div>
</template>

<style scoped>
.pick {
  position: absolute;
  z-index: 10;
  left: var(--x, 16px);
  top: var(--y, 16px);
  display: grid;
  gap: 12px;
  width: 296px;
  max-height: calc(100% - 32px);
  overflow-y: auto;
  padding: 14px 14px 12px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--panel);
  box-shadow: 0 10px 30px rgb(24 33 43 / 14%);
  font-size: 13px;
}
header {
  display: flex;
  align-items: center;
  gap: 6px;
}
header .close {
  margin-left: auto;
}
.icon-btn {
  padding: 0 4px;
  border: 0;
  background: none;
  color: var(--muted);
  font-size: 18px;
  line-height: 1;
}
header .support {
  color: #157a52;
  font-weight: 600;
}
header .load {
  color: var(--filament);
  font-weight: 600;
}
header .displacement {
  color: var(--displacement);
  font-weight: 600;
}
svg {
  font-size: 22px;
}
.first {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.choice {
  display: grid;
  grid-template-columns: auto 1fr;
  align-items: center;
  gap: 2px 8px;
  padding: 12px;
  border: 1px solid;
  border-radius: 10px;
  text-align: left;
  font-size: 15px;
}
.choice small {
  grid-column: 1 / -1;
  color: var(--muted);
  font-size: 12px;
}
.choice.support {
  border-color: #9fd8bf;
  background: #effaf5;
  color: #157a52;
}
.choice.load {
  border-color: #b9c6f5;
  background: var(--filament-tint);
  color: var(--filament);
}
.choice.target {
  border-color: var(--line);
  background: var(--panel);
  color: var(--ink);
}
.choice.displacement {
  grid-column: 1 / -1;
  border-color: #d6c1ef;
  background: var(--displacement-tint);
  color: var(--displacement);
}
.group {
  display: grid;
  gap: 6px;
}
.slot {
  display: grid;
  position: relative;
}
.slot :deep(.info-tip) {
  position: absolute;
  top: 8px;
  right: 10px;
}
.card {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px;
  border: 1px solid var(--line);
  border-radius: 10px;
  background: var(--panel);
  text-align: left;
}
.card span {
  display: grid;
}
.card small {
  color: var(--muted);
}
.card svg {
  box-sizing: content-box;
  padding: 4px;
  border-radius: 6px;
}
.card.fixed svg {
  color: #1e9e6a;
  background: #effaf5;
}
.card.resting svg {
  color: #e3a81b;
  background: #fdf6e3;
}
.card.fixed[aria-pressed='true'] {
  border: 2px solid #1e9e6a;
  background: #effaf5;
}
.card.resting[aria-pressed='true'] {
  border: 2px solid #e3a81b;
  background: #fdf6e3;
}
.card:disabled {
  opacity: 0.45;
}
.wide {
  display: flex;
}
.wide :deep(button) {
  flex: 1;
}
.seg :deep(button:disabled) {
  opacity: 0.45;
}
.row input[type='number'] {
  width: 9ch;
}
.row input[type='range'] {
  flex: 1;
  min-width: 80px;
}
.directions {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 6px;
}
.directions button {
  padding: 8px 4px;
  border: 1px solid var(--line);
  border-radius: 8px;
  background: var(--panel);
  color: var(--ink);
}
.directions button[aria-pressed='true'] {
  border-color: var(--ink);
  background: var(--ink);
  color: #fff;
}
.directions button:disabled {
  border-style: dashed;
  color: var(--muted);
}
.directions .custom {
  grid-column: span 3;
}
.vectors {
  display: flex;
  gap: 6px;
}
.vector {
  display: flex;
  flex: 1;
  align-items: center;
  gap: 4px;
  color: var(--muted);
}
.vector input {
  flex: 1;
  width: 0;
  min-width: 0;
}
.reason {
  display: none;
  color: var(--muted);
}
.link {
  justify-self: start;
  padding: 0;
  border: 0;
  background: none;
  color: var(--filament);
  font-size: 13px;
}
.add-more {
  display: none;
}
.add-more[aria-pressed='true'] {
  font-weight: 700;
}
.error {
  margin: 0;
}
footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding-top: 10px;
  border-top: 1px solid var(--soft);
}
footer .btn.ghost {
  margin-left: auto;
}
@media (pointer: coarse) {
  .reason,
  .add-more {
    display: block;
  }
}
@media (max-width: 959.98px) {
  .pick {
    position: fixed;
    z-index: 40;
    inset: auto 0 0;
    width: auto;
    max-height: 56dvh;
    padding: 20px 16px max(16px, env(safe-area-inset-bottom));
    border: 0;
    border-radius: 16px 16px 0 0;
    box-shadow: 0 -12px 30px rgb(24 33 43 / 18%);
    font-size: 15px;
  }
  .pick::before {
    position: absolute;
    top: 8px;
    left: calc(50% - 18px);
    width: 36px;
    height: 4px;
    border-radius: 2px;
    background: var(--line);
    content: '';
  }
}
</style>
