<script setup lang="ts">
import { useId } from 'vue'
import type { CaseText } from './cases'

defineProps<{ shape: CaseText['shape']; parameters: Record<string, number>; title: string }>()
const id = useId()
const hatch = `url(#${id}-hatch)`
const arrow = `url(#${id}-arrow)`
</script>

<template>
  <svg class="schematic" viewBox="0 0 320 160" role="img" :aria-label="`Schematic: ${title}`">
    <defs>
      <pattern :id="`${id}-hatch`" width="6" height="6" patternUnits="userSpaceOnUse">
        <path d="M 0 6 L 6 0" stroke="var(--muted)" />
      </pattern>
      <marker
        :id="`${id}-arrow`"
        viewBox="0 0 10 10"
        refX="9"
        refY="5"
        markerWidth="7"
        markerHeight="7"
        orient="auto-start-reverse"
      >
        <path d="M 0 0 L 10 5 L 0 10 Z" fill="var(--filament)" />
      </marker>
    </defs>

    <template v-if="['bar', 'cantilever', 'torsion', 'bending'].includes(shape)">
      <rect x="60" y="55" width="200" height="40" class="body" />
      <template v-if="parameters.t !== undefined">
        <rect x="66" y="61" width="188" height="28" class="dim" stroke-dasharray="4 3" />
        <text x="160" y="46" text-anchor="middle">
          Walls t = {{ parameters.t }}, infill r = {{ parameters.r }}
        </text>
      </template>
      <template v-if="shape === 'cantilever' || shape === 'torsion'">
        <rect x="44" y="35" width="16" height="80" :fill="hatch" />
        <line x1="60" x2="60" y1="35" y2="115" class="edge" />
      </template>
      <template v-else>
        <rect x="38" y="45" width="8" height="60" :fill="hatch" />
        <circle v-for="y in [61, 75, 89]" :key="y" cx="53" :cy="y" r="6" class="roller" />
      </template>
      <template v-if="shape === 'bar'">
        <line x1="262" x2="304" y1="75" y2="75" class="load" :marker-end="arrow" />
        <text x="292" y="66">{{ parameters.M === undefined ? 'P' : 'P, M' }}</text>
      </template>
      <template v-else-if="shape === 'cantilever'">
        <line x1="260" x2="260" y1="12" y2="52" class="load" :marker-end="arrow" />
        <text x="268" y="26">P</text>
      </template>
      <template v-else-if="shape === 'torsion'">
        <path d="M 266 45 A 12 30 0 1 1 266 105" class="load" :marker-end="arrow" />
        <text x="290" y="40">T</text>
      </template>
      <template v-else>
        <path d="M 272 50 A 26 26 0 0 1 272 100" class="load" :marker-end="arrow" />
        <text x="302" y="80">M</text>
      </template>
      <template v-if="parameters.phi !== undefined">
        <line
          x1="110"
          y1="40"
          :x2="110 + 26 * Math.cos((parameters.phi * Math.PI) / 180)"
          :y2="40 - 26 * Math.sin((parameters.phi * Math.PI) / 180)"
          class="edge"
          :marker-end="arrow"
        />
        <text x="146" y="26">d, φ = {{ parameters.phi }}°</text>
      </template>
      <line x1="60" x2="260" y1="132" y2="132" class="dim" />
      <text x="160" y="148" text-anchor="middle">L = {{ parameters.L }}</text>
      <text x="160" y="80" text-anchor="middle">a × a, a = {{ parameters.a }}</text>
    </template>

    <template v-else-if="shape === 'sphere'">
      <path
        d="M 110 140 L 160 140 A 100 100 0 0 0 60 40 L 60 90 A 50 50 0 0 1 110 140 Z"
        class="body"
      />
      <rect x="110" y="149" width="50" height="6" :fill="hatch" />
      <circle v-for="x in [118, 135, 152]" :key="x" :cx="x" cy="145" r="4" class="roller" />
      <rect x="45" y="40" width="6" height="50" :fill="hatch" />
      <circle v-for="y in [48, 65, 82]" :key="y" cx="55" :cy="y" r="4" class="roller" />
      <line
        v-for="angle in [15, 45, 75]"
        :key="angle"
        :x1="60 + 22 * Math.cos((angle * Math.PI) / 180)"
        :y1="140 - 22 * Math.sin((angle * Math.PI) / 180)"
        :x2="60 + 48 * Math.cos((angle * Math.PI) / 180)"
        :y2="140 - 48 * Math.sin((angle * Math.PI) / 180)"
        class="load"
        :marker-end="arrow"
      />
      <text x="82" y="132">p</text>
      <text x="190" y="60">a = {{ parameters.a }}</text>
      <text x="190" y="80">b = {{ parameters.b }}</text>
      <text x="190" y="100">1/8 model,</text>
      <text x="190" y="116">3 symmetry planes</text>
    </template>

    <template v-else-if="shape === 'elastica'">
      <rect x="24" y="100" width="8" height="50" :fill="hatch" />
      <circle v-for="y in [113, 127]" :key="y" cx="38" :cy="y" r="5" class="roller" />
      <rect x="44" y="113" width="170" height="14" class="body" />
      <path d="M 44 120 A 108 108 0 0 0 152 12" class="dim" stroke-dasharray="4 3" />
      <path d="M 222 104 A 16 16 0 0 1 222 136" class="load" :marker-end="arrow" />
      <text x="244" y="124">M</text>
      <text x="180" y="40">L = {{ parameters.L }}</text>
      <text x="180" y="58">a = {{ parameters.a }}</text>
      <text x="180" y="76">Dashed: deformed</text>
    </template>

    <template v-else-if="shape === 'stretch' || shape === 'shear'">
      <rect
        v-if="shape === 'stretch'"
        x="100"
        y="58"
        width="160"
        height="62"
        class="dim"
        stroke-dasharray="4 3"
        fill="none"
      />
      <path
        v-else
        d="M 100 120 L 180 120 L 260 40 L 180 40 Z"
        class="dim"
        stroke-dasharray="4 3"
        fill="none"
      />
      <rect x="100" y="40" width="80" height="80" class="body" />
      <template v-if="shape === 'stretch'">
        <rect x="86" y="40" width="6" height="80" :fill="hatch" />
        <circle v-for="y in [55, 80, 105]" :key="y" cx="96" :cy="y" r="4" class="roller" />
        <rect x="100" y="134" width="80" height="6" :fill="hatch" />
        <circle v-for="x in [115, 140, 165]" :key="x" :cx="x" cy="129" r="4" class="roller" />
        <line x1="264" x2="304" y1="90" y2="90" class="load" :marker-end="arrow" />
        <text x="270" y="80">λ = {{ parameters.lambda }}</text>
      </template>
      <template v-else>
        <rect x="90" y="120" width="100" height="10" :fill="hatch" />
        <line x1="120" x2="170" y1="28" y2="28" class="load" :marker-end="arrow" />
        <text x="176" y="24">γ = {{ parameters.gamma }}</text>
      </template>
      <text x="140" y="84" text-anchor="middle">a = {{ parameters.a }}</text>
    </template>

    <template v-else-if="shape === 'contact'">
      <rect x="28" y="45" width="8" height="60" :fill="hatch" />
      <circle v-for="y in [61, 75, 89]" :key="y" cx="43" :cy="y" r="6" class="roller" />
      <rect x="50" y="55" width="104" height="40" class="body" />
      <rect x="166" y="55" width="104" height="40" class="body" />
      <circle v-for="y in [61, 75, 89]" :key="y" cx="277" :cy="y" r="6" class="roller" />
      <rect x="284" y="45" width="8" height="60" :fill="hatch" />
      <line x1="100" x2="150" y1="75" y2="75" class="load" :marker-end="arrow" />
      <text x="104" y="70">P</text>
      <text x="160" y="44" text-anchor="middle">g = {{ parameters.g }}</text>
      <text x="160" y="124" text-anchor="middle">
        L = {{ parameters.L }}, a = {{ parameters.a }}
      </text>
      <text x="160" y="142" text-anchor="middle">Frictionless contact in the gap</text>
    </template>

    <template v-else-if="shape === 'vibration'">
      <rect x="44" y="35" width="16" height="80" :fill="hatch" />
      <rect x="60" y="62" width="200" height="26" class="body" />
      <path d="M 60 75 C 140 75 200 64 260 40" class="dim" stroke-dasharray="4 3" fill="none" />
      <line x1="60" x2="260" y1="132" y2="132" class="dim" />
      <text x="160" y="148" text-anchor="middle">L = {{ parameters.L }}</text>
      <text x="160" y="112" text-anchor="middle">
        b × h = {{ parameters.b }} × {{ parameters.h }}, ρ = {{ parameters.rho }}
      </text>
    </template>

    <template v-else-if="shape === 'arch'">
      <rect x="28" y="80" width="12" height="44" :fill="hatch" />
      <rect x="280" y="80" width="12" height="44" :fill="hatch" />
      <path
        d="M 40 96 C 100 96 120 56 160 56 C 200 56 220 96 280 96 L 280 108 C 220 108 200 68 160 68 C 120 68 100 108 40 108 Z"
        class="body"
      />
      <line
        v-for="x in [130, 160, 190]"
        :key="x"
        :x1="x"
        :x2="x"
        y1="20"
        y2="52"
        class="load"
        :marker-end="arrow"
      />
      <line
        v-for="x in [62, 258]"
        :key="x"
        :x1="x"
        :x2="x"
        y1="136"
        y2="110"
        class="load"
        :marker-end="arrow"
      />
      <text x="200" y="28">q₀ cos kx</text>
      <line x1="40" x2="280" y1="150" y2="150" class="dim" />
      <text x="160" y="146" text-anchor="middle">
        L = {{ parameters.L }}, e = {{ parameters.e?.toFixed(2) }}
      </text>
    </template>

    <template v-else>
      <rect x="120" y="140" width="40" height="12" :fill="hatch" />
      <rect x="132" y="30" width="16" height="110" class="body" />
      <path d="M 140 140 C 140 100 150 60 170 30" class="dim" stroke-dasharray="4 3" fill="none" />
      <line x1="140" x2="140" y1="2" y2="26" class="load" :marker-end="arrow" />
      <text x="148" y="16">P</text>
      <text x="190" y="80">L = {{ parameters.L }}</text>
      <text x="190" y="98">b × h = {{ parameters.b }} × {{ parameters.h }}</text>
    </template>
  </svg>
</template>

<style scoped>
.schematic {
  display: block;
  width: 100%;
  max-width: 420px;
  height: auto;
}
.body {
  fill: var(--filament-tint);
  stroke: var(--ink);
  stroke-width: 1.5;
}
.edge {
  stroke: var(--ink);
  stroke-width: 1.5;
}
.roller {
  fill: var(--panel);
  stroke: var(--ink);
}
.load {
  fill: none;
  stroke: var(--filament);
  stroke-width: 2;
}
.dim {
  stroke: var(--muted);
  fill: none;
}
text {
  fill: var(--ink);
  font-size: 12px;
}
</style>
