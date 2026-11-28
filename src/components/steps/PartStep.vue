<script setup lang="ts">
import { nextTick, ref } from 'vue'
import { clampDegrees } from '@/orientation'
import { fmt, UNITS, useProjectStore, type Unit } from '@/stores/project'
import SegmentedControl from '../SegmentedControl.vue'
import bracketUrl from '../../../assets/bracket.stl?url'
import cubeUrl from '../../../assets/cube_ascii.stl?url'
import cylinderUrl from '../../../assets/cylinder.stl?url'
import thinPlateUrl from '../../../assets/thin_plate.stl?url'
import wedgeUrl from '../../../assets/wedge.stl?url'
import teardropUrl from '../../../assets/teardrop.stl?url'

const p = useProjectStore()
const units = Object.keys(UNITS).map((u) => [u as Unit, u] as const)
const angle = ref(90)
const examplesOpen = ref(false)
const exampleSelect = ref<HTMLSelectElement | null>(null)
const examples = [
  { label: 'Bracket', file: 'bracket.stl', url: bracketUrl },
  { label: 'Cube', file: 'cube_ascii.stl', url: cubeUrl },
  { label: 'Cylinder', file: 'cylinder.stl', url: cylinderUrl },
  { label: 'Thin plate', file: 'thin_plate.stl', url: thinPlateUrl },
  { label: 'Wedge', file: 'wedge.stl', url: wedgeUrl },
  { label: 'Teardrop', file: 'teardrop.stl', url: teardropUrl },
]

function clampAngle() {
  angle.value = clampDegrees(angle.value)
}

function turn(axis: 0 | 1 | 2) {
  clampAngle()
  p.turn(axis, angle.value)
}

function pick(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0]
  if (file) p.importFile(file)
}
async function openExamples() {
  examplesOpen.value = true
  await nextTick()
  exampleSelect.value?.focus()
}
async function example(e: Event) {
  const selectedExample = examples.find(
    (item) => item.file === (e.target as HTMLSelectElement).value,
  )
  if (!selectedExample) return
  const res = await fetch(selectedExample.url)
  p.importBytes(selectedExample.file, new Uint8Array(await res.arrayBuffer()))
}
</script>

<template>
  <div class="field">
    <span class="label">Part file</span>
    <div class="drop">
      <div v-if="p.part" class="file">
        <b>{{ p.part.name }}</b>
        <span class="help">{{ fmt(p.part.triangles) }} triangles</span>
      </div>
      <span v-else class="help file">Drop an STL file on the 3D view, or select a file.</span>
      <label class="btn ghost small">
        {{ p.part ? 'Replace' : 'Select file' }}
        <input type="file" accept=".stl" class="sr-only" @change="pick" />
      </label>
    </div>
    <p v-if="p.error" class="error" role="alert">{{ p.error }}</p>
    <button
      v-if="!p.part"
      class="btn ghost small start"
      :aria-expanded="examplesOpen"
      aria-controls="example-part"
      @click="openExamples"
    >
      Try an example
    </button>
    <select
      v-if="examplesOpen && !p.part"
      id="example-part"
      ref="exampleSelect"
      aria-label="Example part"
      class="start"
      @change="example"
    >
      <option value="" disabled selected>Select an example</option>
      <option v-for="item in examples" :key="item.file" :value="item.file">
        {{ item.label }}
      </option>
    </select>
  </div>
  <template v-if="p.part">
    <div class="field">
      <span class="label">Size</span>
      <span class="big">{{ p.sizeMm!.map(fmt).join(' × ') }} mm</span>
      <div class="row">
        <span class="help">Units in the file</span>
        <SegmentedControl v-model="p.unit" :options="units" label="Units in the file" />
      </div>
      <p class="help">Is this the correct size? For comparison, a bank card is 86 mm long.</p>
    </div>
    <div class="field" :aria-busy="p.simplifying">
      <label class="label toggle">
        <input
          v-model="p.simplify"
          type="checkbox"
          :disabled="p.simplifying"
          @change="p.applySimplify"
        />
        Simplify geometry
      </label>
      <template v-if="p.simplify">
        <div class="row">
          <label class="help" for="simplify-size">
            Remove features smaller than
            {{ fmt(p.simplifyT ** 2 * Math.hypot(...p.part.size) * UNITS[p.unit]) }} mm
          </label>
          <input
            id="simplify-size"
            v-model.number="p.simplifyT"
            type="range"
            min="0"
            max="1"
            step="0.01"
            :disabled="p.simplifying"
            @change="p.applySimplify"
          />
        </div>
        <p class="help">
          Removes short edges, thin faces and small holes. The supports and the loads are cleared.
        </p>
      </template>
      <p v-if="p.simplifying" class="help" role="status">Simplifying geometry…</p>
      <p v-if="p.simplifyError" class="error" role="alert">{{ p.simplifyError }}</p>
    </div>
    <div class="field">
      <span class="label">Orientation in use</span>
      <p class="help">Turn the part as it is when you use it. Gravity points down (−Z).</p>
      <label class="row">
        <span class="help">Angle</span>
        <input
          v-model.number="angle"
          type="number"
          aria-label="Turn angle in degrees"
          min="-180"
          max="180"
          step="1"
          class="angle"
          @change="clampAngle"
        />
        <span class="help">degrees</span>
      </label>
      <div class="row">
        <button
          v-for="(axis, i) in ['X', 'Y', 'Z']"
          :key="axis"
          class="btn ghost small"
          @click="turn(i as 0 | 1 | 2)"
        >
          Turn around {{ axis }}
        </button>
      </div>
    </div>
  </template>
</template>

<style scoped>
.drop {
  border: 1.5px dashed var(--line);
  border-radius: 12px;
  padding: 14px;
  display: flex;
  align-items: center;
  gap: 12px;
  background: var(--paper);
}
.file {
  flex: 1;
  display: grid;
}
label.btn {
  position: relative;
  cursor: pointer;
}
label.btn:focus-within {
  outline: 2px solid var(--filament);
  outline-offset: 2px;
}
.start {
  justify-self: start;
}
.angle {
  width: 7ch;
}
.toggle {
  display: flex;
  align-items: center;
  gap: 8px;
}
.toggle input {
  accent-color: var(--filament);
}
</style>
