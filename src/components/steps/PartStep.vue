<script setup lang="ts">
import { computed } from 'vue'
import { vSliderValue } from '@/ui/slider-value'
import { vSizeCircle } from '@/viewer/overlay/size-circle'
import { openBracket, pickFile, useOnline } from '@/study/files'
import { fmt, fmt1, plural, UNITS, useProjectStore, type Unit } from '@/stores/project'
import SegmentedControl from '@/components/controls/SegmentedControl.vue'
import SubStep from '@/components/app/SubStep.vue'
import TurnControls from '@/components/controls/TurnControls.vue'

const p = useProjectStore()
const units = Object.keys(UNITS).map((u) => [u as Unit, u] as const)
const online = useOnline()
function toggleSimplify(event: Event) {
  p.simplifyOpen = (event.target as HTMLDetailsElement).open
  if (p.simplifyOpen) return
  p.setSmallFaces(false)
  p.closePick()
}
const orientation = computed(() =>
  p.rotation.every((value, i) => value === (i % 4 ? 0 : 1)) ? 'As in the file' : 'Turned',
)
</script>

<template>
  <SubStep
    sub="file"
    title="File"
    :summary="p.part ? `${p.part.name}, ${plural(p.part.triangles, 'triangle')}` : 'No file'"
    :state="p.part ? 'done' : 'not-done'"
    open
  >
    <div class="drop">
      <div v-if="p.part" class="file">
        <b>{{ p.part.name }}</b>
        <span class="help">{{ plural(p.part.triangles, 'triangle') }}</span>
      </div>
      <span v-else class="help file"
        >Drop an STL file or a FEAther study (.fea) on the 3D view, or select a file.</span
      >
      <label class="btn ghost small">
        {{ p.part ? 'Replace' : 'Select file' }}
        <input type="file" accept=".stl,.fea" class="sr-only" @change="pickFile(p, $event)" />
      </label>
    </div>
    <button
      v-if="p.optimized"
      class="btn ghost small start"
      type="button"
      :disabled="p.meshing || p.solve.running"
      @click="p.restoreOriginal"
    >
      Restore the original part
    </button>
    <p v-if="p.part?.mesh.repairs?.length" class="help" role="status" aria-label="STL repairs">
      {{ p.part.mesh.repairs.join(' ') }}
    </p>
    <p v-if="p.error" class="error" role="alert">{{ p.error }}</p>
    <button v-if="!p.part && online" class="btn ghost small start" @click="openBracket(p)">
      Try an example
    </button>
  </SubStep>
  <template v-if="p.part">
    <SubStep sub="size" title="Size" :summary="`${p.sizeMm!.map(fmt).join(' × ')} mm`" open>
      <span class="big">{{ p.sizeMm!.map(fmt).join(' × ') }} mm</span>
      <div class="row">
        <span class="help">Units in the file</span>
        <SegmentedControl v-model="p.unit" :options="units" label="Units in the file" />
      </div>
    </SubStep>
    <SubStep
      sub="simplify"
      title="Simplify"
      :summary="
        p.optimized ? 'Shape optimized' : p.geometryEdited ? 'Geometry edited' : 'Original geometry'
      "
      :aria-busy="p.simplifying"
      @toggle="toggleSimplify"
    >
      <button
        class="btn ghost small start"
        :disabled="!p.geometryEdited || p.simplifying"
        @click="p.restoreGeometry"
      >
        Restore original geometry
      </button>
      <details
        class="fold"
        :open="p.showSmallFaces"
        @toggle="p.setSmallFaces(($event.target as HTMLDetailsElement).open)"
      >
        <summary :aria-disabled="p.simplifying" @click="p.simplifying && $event.preventDefault()">
          Delete small faces
        </summary>
        <div class="row">
          <label class="help" for="simplify-size">Faces smaller than</label>
          <input
            id="simplify-size"
            v-model.number="p.smallFacesT"
            v-size-circle="p.smallFacesT ** 2 * Math.hypot(...p.part.size) * UNITS[p.unit]"
            type="range"
            min="0"
            max="1"
            step="0.01"
          />
          <output v-slider-value for="simplify-size"
            >{{ fmt1(p.smallFacesT ** 2 * Math.hypot(...p.part.size) * UNITS[p.unit]) }} mm</output
          >
          <button
            class="btn small"
            :disabled="!p.smallFaces.length || p.simplifying"
            @click="p.deleteFaces(p.smallFaces)"
          >
            Delete
          </button>
        </div>
      </details>
      <p class="help">
        {{
          p.showSmallFaces
            ? 'The 3D view shows the faces that Delete removes.'
            : 'Click faces in the 3D view to delete them.'
        }}
        The supports and the loads are cleared.
      </p>
      <p v-if="p.simplifying" class="help row" role="status">
        <span class="spinner" aria-hidden="true" />Simplifying geometry…
      </p>
      <p v-if="p.simplifyError" class="error" role="alert">{{ p.simplifyError }}</p>
    </SubStep>
    <SubStep sub="orientation" title="Orientation" :summary="orientation" open>
      <p class="help">Turn the part as it is when you use it. Gravity points down.</p>
      <TurnControls @turn="p.turn" />
    </SubStep>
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
.row .spinner {
  width: 14px;
  height: 14px;
}
</style>
