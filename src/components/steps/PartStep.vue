<script setup lang="ts">
import { fmt, UNITS, useProjectStore, type Unit } from '@/stores/project'
import SegmentedControl from '../SegmentedControl.vue'
import bracketUrl from '../../../assets/bracket.stl?url'

const p = useProjectStore()
const units = Object.keys(UNITS).map((u) => [u as Unit, u] as const)

function pick(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0]
  if (file) p.importFile(file)
}
async function example() {
  const res = await fetch(bracketUrl)
  p.importBytes('bracket.stl', new Uint8Array(await res.arrayBuffer()))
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
    <button v-if="!p.part" class="btn ghost small start" @click="example">Try an example</button>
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
    <div class="field">
      <span class="label">Orientation in use</span>
      <p class="help">Turn the part as it is when you use it. Gravity points down (−Z).</p>
      <div class="row">
        <button
          v-for="(axis, i) in ['X', 'Y', 'Z']"
          :key="axis"
          class="btn ghost small"
          @click="p.turn(i as 0 | 1 | 2)"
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
</style>
