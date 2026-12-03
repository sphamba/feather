<script setup lang="ts">
import { onMounted, onUnmounted, watch } from 'vue'
import {
  LOAD_KINDS,
  SUPPORT_KINDS,
  fmt,
  targetText as entityText,
  useProjectStore,
  type Load,
  type Support,
  type SupportTarget,
} from '@/stores/project'

const p = useProjectStore()
const targetText = (target: SupportTarget) =>
  entityText(target, p.part ? p.part.mesh.vertexPositions.length / 3 : Infinity)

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

onMounted(restoreHighlight)
onUnmounted(clearHighlight)
</script>

<template>
  <div v-if="p.supports.length" class="field">
    <span class="label">Supports</span>
    <ul class="items">
      <li
        v-for="s in p.supports"
        :key="s.id"
        :class="{ open: p.openId === s.id }"
        @mouseenter="mouseEnter(s)"
        @mouseleave="mouseLeave"
        @focusin="focusIn(s)"
        @focusout="focusOut(s.id, $event)"
      >
        <button
          class="target"
          :aria-label="`Open ${SUPPORT_KINDS[s.kind]}`"
          @click="p.openItem(s.id)"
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
      </li>
    </ul>
  </div>
  <div v-if="p.loads.length" class="field">
    <span class="label">Loads</span>
    <ul class="items">
      <li
        v-for="l in p.loads"
        :key="l.id"
        :class="{ open: p.openId === l.id }"
        @mouseenter="mouseEnter(l)"
        @mouseleave="mouseLeave"
        @focusin="focusIn(l)"
        @focusout="focusOut(l.id, $event)"
      >
        <button
          class="target"
          :aria-label="`Open ${LOAD_KINDS[l.kind].label}`"
          @click="p.openItem(l.id)"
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
      </li>
    </ul>
  </div>
  <div class="field">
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
.items > li.open {
  border-color: var(--filament);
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
