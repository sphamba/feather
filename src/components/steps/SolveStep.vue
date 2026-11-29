<script setup lang="ts">
import { fmt, useProjectStore } from '@/stores/project'

const p = useProjectStore()
type SolveMode = 'largeRotation' | 'largeStrain' | 'plasticity' | 'buckling'

async function toggleSolveMode(event: MouseEvent, mode: SolveMode, value: boolean) {
  const input = event.currentTarget as HTMLInputElement
  await p.setSolveMode(mode, value)
  input.checked =
    mode === 'largeRotation'
      ? p.largeRotation || p.largeStrain
      : mode === 'buckling'
        ? p.bucklingEnabled
        : p[mode]
}
</script>

<template>
  <div class="field">
    <span class="label">Checks</span>
    <ul class="checks">
      <li v-for="(c, i) in p.checks" :key="i">
        <span class="mark" :class="{ ok: c.ok }" aria-hidden="true">{{ c.ok ? '✓' : '✗' }}</span>
        <span>{{ c.text }}<span class="sr-only">{{ c.ok ? ' Done.' : ' Not done.' }}</span></span>
      </li>
    </ul>
  </div>
  <div class="field" :aria-busy="p.meshing">
    <span class="label">Volume mesh</span>
    <p class="help">Make a solid mesh for the simulation.</p>
    <button
      class="btn ghost mesh"
      :disabled="!p.part || p.meshing || p.solve.running"
      @click="p.generateMesh"
    >
      {{ p.meshing ? 'Generating mesh…' : p.volumeMesh ? 'Regenerate mesh' : 'Generate mesh' }}
    </button>
    <p v-if="p.meshing" class="help" role="status">
      {{ p.meshStage || 'This can take some time.'
      }}<span v-if="p.meshPass"> (pass {{ p.meshPass }})</span>
    </p>
    <div
      v-if="p.meshing"
      class="bar"
      role="progressbar"
      :aria-valuenow="Math.round(p.meshProgress * 100)"
      aria-valuemin="0"
      aria-valuemax="100"
    >
      <i :style="{ width: `${p.meshProgress * 100}%` }" />
    </div>
    <p v-if="p.volumeMesh" class="help" aria-live="polite">
      {{ fmt(p.volumeMesh.nodeCount) }} nodes, {{ fmt(p.volumeMesh.tetCount) }} tetrahedra,
      {{ p.volumeMesh.passes }} passes.
    </p>
    <label v-if="p.volumeMesh" class="mesh-lines">
      <input v-model="p.showMeshLines" type="checkbox" />
      Show mesh lines
    </label>
    <p v-if="p.meshError" class="error" role="alert">{{ p.meshError }}</p>
    <ul v-if="p.meshWarnings.length" class="warnings" aria-label="Mesh warnings">
      <li v-for="warning in p.meshWarnings" :key="warning">{{ warning }}</li>
    </ul>
  </div>
  <div class="field">
    <label class="toggle">
      <input
        :checked="p.largeRotation || p.largeStrain"
        :disabled="p.largeStrain"
        type="checkbox"
        role="switch"
        @click="toggleSolveMode($event, 'largeRotation', !p.largeRotation)"
      />
      Large rotations
    </label>
    <p v-if="p.largeStrain" class="help">Large strain includes large rotations.</p>
    <p v-else class="help">
      Useful for compliant mechanisms and thin flexures that bend a lot. The strain must stay small.
      The solve takes about 10 times longer.
    </p>
  </div>
  <div class="field">
    <label class="toggle">
      <input
        :checked="p.largeStrain"
        type="checkbox"
        role="switch"
        @click="toggleSolveMode($event, 'largeStrain', !p.largeStrain)"
      />
      Large strain
    </label>
    <p class="help">
      Useful for rubber-like materials that stretch more than 3 %. The solve takes about 10 times
      longer.
    </p>
  </div>
  <div class="field">
    <label class="toggle">
      <input
        :checked="p.plasticity"
        type="checkbox"
        role="switch"
        @click="toggleSolveMode($event, 'plasticity', !p.plasticity)"
      />
      Plasticity
    </label>
    <p class="help">
      Useful for materials that yield and keep a permanent strain. The solve takes about 10 times
      longer.
    </p>
  </div>
  <div class="field">
    <label class="toggle">
      <input
        :checked="p.bucklingEnabled"
        type="checkbox"
        role="switch"
        @click="toggleSolveMode($event, 'buckling', !p.bucklingEnabled)"
      />
      Buckling
    </label>
    <p class="help">Runs a linear buckling check after the static solve.</p>
  </div>
  <div class="field">
    <button
      class="btn go"
      :disabled="!p.canSolve || p.meshing || p.solve.running || p.bucklingCheck.running"
      @click="p.runSolve()"
    >
      Run simulation
    </button>
    <button
      v-if="p.solve.running && !p.bucklingCheck.running"
      class="btn ghost"
      @click="p.stopSolve"
    >
      Stop
    </button>
    <div
      v-if="p.solve.running && !p.bucklingCheck.running"
      class="bar"
      role="progressbar"
      :aria-valuenow="Math.round(p.solve.progress * 100)"
      aria-valuemin="0"
      aria-valuemax="100"
    >
      <i :style="{ width: `${p.solve.progress * 100}%` }" />
    </div>
    <p class="help" aria-live="polite">{{ p.solve.stage }}</p>
    <p v-if="p.solve.error" class="error" role="alert">{{ p.solve.error }}</p>
    <template v-if="p.bucklingCheck.running">
      <div
        class="bar"
        role="progressbar"
        :aria-valuenow="Math.round(p.bucklingCheck.progress * 100)"
        aria-valuemin="0"
        aria-valuemax="100"
      >
        <i :style="{ width: `${p.bucklingCheck.progress * 100}%` }" />
      </div>
      <div class="row">
        <p class="help" role="status">{{ p.bucklingCheck.stage }}</p>
        <button class="btn ghost small" type="button" @click="p.stopBuckling()">Stop</button>
      </div>
    </template>
    <p v-if="p.bucklingCheck.error" class="error" role="alert">{{ p.bucklingCheck.error }}</p>
  </div>
</template>

<style scoped>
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
.mesh {
  justify-self: start;
}
.mesh-lines {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
}
.mesh-lines input {
  accent-color: var(--filament);
}
.warnings {
  margin: 0;
  padding-left: 20px;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.45;
}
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
.bar {
  height: 8px;
  background: var(--soft);
  border-radius: 99px;
  overflow: hidden;
}
.bar i {
  display: block;
  height: 100%;
  background: var(--filament);
  transition: width 0.3s;
}
.row .help {
  flex: 1;
}
</style>
