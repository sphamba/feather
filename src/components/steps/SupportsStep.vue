<script setup lang="ts">
import { computed, onUnmounted } from 'vue'
import KindIcon from '@/components/controls/KindIcon.vue'
import SubStep from '@/components/app/SubStep.vue'
import {
  LOAD_KINDS,
  SUPPORT_KINDS,
  fmt,
  plural,
  targetText as entityText,
  useProjectStore,
  valueText,
  type Load,
  type Support,
  type SupportTarget,
} from '@/stores/project'

const p = useProjectStore()
const targetText = (target: SupportTarget) =>
  entityText(target, p.part ? p.part.mesh.vertexPositions.length / 3 : Infinity)

function leave(id: number) {
  if (p.hoverId === id) p.hoverId = null
}

function open(item: Support | Load) {
  p.openItem(item.id)
  window.dispatchEvent(new CustomEvent('show-item', { detail: item.id }))
}

const forces = computed<Load[]>(() => p.loads.filter((l) => l.kind !== 'displacement'))
const displacements = computed<Load[]>(() => p.loads.filter((l) => l.kind === 'displacement'))
const failedChecks = computed(() => p.supportChecks.filter((check) => !check.ok).length)
const loadSummary = computed(() =>
  [plural(forces.value.length, 'load'), p.selfWeight && 'part weight'].filter(Boolean).join(', '),
)

onUnmounted(() => (p.hoverId = null))
</script>

<template>
  <SubStep
    sub="supports"
    title="Supports"
    :summary="plural(p.supports.length, 'support')"
    :state="p.supports.length ? 'done' : 'not-done'"
    open
  >
    <p v-if="!p.supports.length" class="help">Click the part to add a support.</p>
    <ul v-if="p.supports.length" class="items">
      <li
        v-for="s in p.supports"
        :key="s.id"
        :class="{
          open: p.openId === s.id,
          hover: p.hoverId === s.id,
          error: p.itemErrors.has(s.id),
        }"
        :data-tip="p.itemErrors.get(s.id)"
        @mouseenter="p.hoverId = s.id"
        @mouseleave="leave(s.id)"
        @focusin="p.hoverId = s.id"
        @focusout="leave(s.id)"
      >
        <button class="target" :aria-label="`Open ${SUPPORT_KINDS[s.kind]}`" @click="open(s)">
          <span class="ico" :class="s.kind === 'fixed' ? 'fixed' : 'resting'">
            <KindIcon :kind="s.kind" />
          </span>
          <b>{{ SUPPORT_KINDS[s.kind] }}</b>
          <small
            >{{ targetText(s.target)
            }}{{
              s.kind === 'contact'
                ? ` · B: ${targetText({ type: 'face', ids: s.bFaces ?? [] })}`
                : ''
            }}</small
          >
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
  </SubStep>
  <SubStep
    sub="loads"
    title="Loads"
    :summary="loadSummary"
    :state="forces.length || p.selfWeight ? 'done' : 'not-done'"
    open
  >
    <ul v-if="forces.length" class="items">
      <li
        v-for="l in forces"
        :key="l.id"
        :class="{
          open: p.openId === l.id,
          hover: p.hoverId === l.id,
          error: p.itemErrors.has(l.id),
        }"
        :data-tip="p.itemErrors.get(l.id)"
        @mouseenter="p.hoverId = l.id"
        @mouseleave="leave(l.id)"
        @focusin="p.hoverId = l.id"
        @focusout="leave(l.id)"
      >
        <button class="target" :aria-label="`Open ${LOAD_KINDS[l.kind].label}`" @click="open(l)">
          <span class="ico" :class="l.kind === 'displacement' ? 'displacement' : 'load'"
            ><KindIcon :kind="l.kind === 'displacement' ? 'displacement' : 'load'"
          /></span>
          <b>{{ LOAD_KINDS[l.kind].label }}</b>
          <small>{{ valueText(l) }} · {{ targetText(l.target) }}</small>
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
  </SubStep>
  <SubStep
    v-if="displacements.length"
    sub="displacements"
    title="Displacements"
    :summary="plural(displacements.length, 'displacement')"
    open
  >
    <ul class="items">
      <li
        v-for="l in displacements"
        :key="l.id"
        :class="{
          open: p.openId === l.id,
          hover: p.hoverId === l.id,
          error: p.itemErrors.has(l.id),
        }"
        :data-tip="p.itemErrors.get(l.id)"
        @mouseenter="p.hoverId = l.id"
        @mouseleave="leave(l.id)"
        @focusin="p.hoverId = l.id"
        @focusout="leave(l.id)"
      >
        <button class="target" :aria-label="`Open ${LOAD_KINDS[l.kind].label}`" @click="open(l)">
          <span class="ico" :class="l.kind === 'displacement' ? 'displacement' : 'load'"
            ><KindIcon :kind="l.kind === 'displacement' ? 'displacement' : 'load'"
          /></span>
          <b>{{ LOAD_KINDS[l.kind].label }}</b>
          <small>{{ valueText(l) }} · {{ targetText(l.target) }}</small>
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
  </SubStep>
  <SubStep
    sub="checks"
    id="checks"
    title="Checks"
    :summary="failedChecks ? `${plural(failedChecks, 'check')} not done` : 'All checks pass'"
    :state="failedChecks ? 'failed' : 'done'"
    open
  >
    <p class="help">
      The conditions for a valid simulation. Solve starts only when all of them pass.
    </p>
    <ul class="checks">
      <li v-for="(c, i) in p.supportChecks" :key="i">
        <span class="mark" :class="{ ok: c.ok }" aria-hidden="true">{{ c.ok ? '✓' : '✗' }}</span>
        <span>{{ c.text }}<span class="sr-only">{{ c.ok ? ' Done.' : ' Not done.' }}</span></span>
      </li>
    </ul>
  </SubStep>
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
.items > li.open,
.items > li.hover {
  border-color: var(--filament);
}
.items > li.hover {
  background: var(--filament-tint);
}
.items > li.error {
  border-color: var(--fail);
  color: var(--fail);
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
  font-size: 18px;
}
.fixed {
  background: #1e9e6a;
}
.resting {
  background: #e3a81b;
}
.load {
  background: #2747d8;
}
.displacement {
  background: var(--displacement);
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
