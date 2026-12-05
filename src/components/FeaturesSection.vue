<script setup lang="ts">
import { ref } from 'vue'
import results from '@/assets/landing/bracket-results.webp'
import mesh from '@/assets/landing/bracket-mesh.webp'
import loads from '@/assets/landing/bracket-loads.webp'

const base = import.meta.env.BASE_URL
const STEPS = [
  ['Meshing', mesh, 0, 45],
  ['Solving', loads, 45, 100],
] as const
const view = ref<string>(results)
const stage = ref('')
const progress = ref(0)
const running = ref(false)

async function refine() {
  running.value = true
  for (const [text, image, from, to] of STEPS) {
    stage.value = text
    view.value = image
    for (let v = from; v <= to; v += 5) {
      progress.value = v
      await new Promise((resolve) => setTimeout(resolve, 140))
    }
  }
  view.value = results
  running.value = false
}

const grid = (step: number) =>
  Array.from({ length: 36 / step - 1 }, (_, i) => {
    const x = (i + 1) * step
    return `M${x},0V36M0,${x}H36`
  }).join('') +
  Array.from({ length: (36 / step) ** 2 }, (_, i) => {
    const x = Math.floor(i / (36 / step)) * step
    const y = (i % (36 / step)) * step
    return `M${x},${y}l${step},${step}`
  }).join('')
const meshes = [52, 142, 232].map((x, i) => ({ x, d: grid(18 / 2 ** i) }))
</script>

<template>
  <section id="features" class="feat" aria-labelledby="features-title">
    <h2 id="features-title">Features</h2>
    <p class="lede">
      FEAther is a finite element solver made for 3D printed parts. It runs in the browser and keeps
      your files on this computer.
    </p>
    <div class="grid">
      <figure class="scene" aria-label="Simple bracket in the FEAther results view">
        <div class="part">
          <img
            :src="view"
            alt="Bracket coloured by von Mises stress, deformed 5 times, with the weak point"
          />
        </div>
        <div class="legend">
          <b>Von Mises stress (MPa)</b>
          <div class="ramp" />
          <div class="ticks"><span>0</span><span>12.8</span><span>25.7</span></div>
        </div>
        <div class="refine">
          <div v-if="running" class="progress">
            <span>{{ stage }}</span>
            <div
              class="bar"
              role="progressbar"
              aria-label="Refinement progress"
              aria-valuemin="0"
              aria-valuemax="100"
              :aria-valuenow="progress"
            >
              <i :style="{ width: `${progress}%` }" />
            </div>
          </div>
          <button class="btn go" type="button" :disabled="running" @click="refine">
            Refine simulation
          </button>
        </div>
      </figure>
      <article class="f f2" style="--c: #2747d8">
        <span class="n" />
        <div>
          <h3>From linear elasticity to buckling</h3>
          <p>
            The default solve is linear elastic. Turn on only what the part needs: plasticity for
            permanent deformation, large rotations for parts that bend a lot (like compliant
            mechanisms), large strain for flexible materials, and buckling for thin walls in
            compression.
          </p>
          <ul class="chips">
            <li>Linear elastic</li>
            <li>Plasticity</li>
            <li>Large rotations</li>
            <li>Large strain</li>
            <li>Buckling</li>
          </ul>
        </div>
      </article>
      <article class="f f4" style="--c: #157a52">
        <span class="n" />
        <div>
          <h3>Made for 3D printed parts</h3>
          <p>
            FEAther meshes the walls and the weaker infill as two materials, and is aware of the
            printing orientation. The simulation finds if the material yields or if the layers
            separate.
          </p>
          <svg
            class="section"
            viewBox="0 0 220 120"
            role="img"
            aria-label="Section of a beam: 3 walls around a 20 % infill"
          >
            <defs>
              <clipPath id="features-infill">
                <rect x="27" y="17" width="126" height="86" rx="3" />
              </clipPath>
            </defs>
            <rect x="15" y="5" width="150" height="110" rx="8" fill="#fff" />
            <g fill="none" stroke="#157a52" stroke-width="3">
              <rect x="17" y="7" width="146" height="106" rx="7" />
              <rect x="21" y="11" width="138" height="98" rx="5" />
              <rect x="25" y="15" width="130" height="90" rx="4" />
            </g>
            <g clip-path="url(#features-infill)" stroke="#9fb3a8" stroke-width="1.2">
              <path
                v-for="i in 22"
                :key="i"
                :d="`M${16 * i - 136},0L${16 * i - 16},120M${16 * i - 16},0L${16 * i - 136},120`"
              />
            </g>
            <g font-size="11" fill="#5b6672">
              <text x="172" y="24">3 walls</text>
              <text x="172" y="66">Infill</text>
              <text x="172" y="80">20 %</text>
            </g>
            <g stroke="#5b6672" stroke-width=".8">
              <line x1="164" y1="20" x2="170" y2="20" />
              <line x1="140" y1="68" x2="170" y2="68" />
            </g>
          </svg>
        </div>
      </article>
      <article class="f f3" style="--c: #d33a2c">
        <span class="n" />
        <div class="split">
          <div>
            <h3>Refine until the result converges</h3>
            <p>
              Automatically refine the simulation at the essential locations with twice as many
              nodes, and solve again. The chart shows if the weak point value converges or if it is
              a peak at a sharp corner.
            </p>
          </div>
          <svg
            class="chart"
            viewBox="0 0 300 142"
            role="img"
            aria-label="Stress at the weak point for each refined mesh"
          >
            <g stroke="#e9edf1">
              <line x1="34" y1="12" x2="296" y2="12" />
              <line x1="34" y1="31.5" x2="296" y2="31.5" />
              <line x1="34" y1="51" x2="296" y2="51" />
              <line x1="34" y1="70.5" x2="296" y2="70.5" />
            </g>
            <line x1="34" y1="90" x2="296" y2="90" stroke="#d5dbe1" />
            <line x1="34" y1="8" x2="34" y2="90" stroke="#d5dbe1" />
            <polyline points="70,70 160,40 250,32" fill="none" stroke="#2747d8" stroke-width="2" />
            <g fill="#2747d8">
              <circle cx="70" cy="70" r="3.5" />
              <circle cx="160" cy="40" r="3.5" />
              <circle cx="250" cy="32" r="3.5" />
            </g>
            <text x="20" y="49" text-anchor="middle" transform="rotate(-90 20 49)">
              peak stress
            </text>
            <svg
              v-for="m in meshes"
              :key="m.x"
              :x="m.x"
              y="98"
              width="36"
              height="36"
              viewBox="-1 -1 38 38"
            >
              <rect width="36" height="36" fill="#fff" stroke="#18212b" stroke-width="1" />
              <path :d="m.d" stroke="#2747d8" stroke-width=".6" fill="none" />
            </svg>
          </svg>
        </div>
      </article>
      <article class="f f1" style="--c: #18212b">
        <span class="n" />
        <div>
          <h3>Light, and local to your computer</h3>
          <p>
            No install, no account and no upload. FEAther runs in the browser and works offline
            after the first visit. The mesher and the solver run in parallel on your device.
          </p>
          <ul class="facts">
            <li>
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path
                  d="M4 9a12 12 0 0 1 16 0M7 12.5a7.5 7.5 0 0 1 10 0M10 16a3 3 0 0 1 4 0M12 19.5h.01M4 4l16 16"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linecap="round"
                /></svg
              >Install as an app, use it offline
            </li>
            <li>
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <rect
                  x="7"
                  y="7"
                  width="10"
                  height="10"
                  rx="1.5"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.8"
                />
                <path
                  d="M10 3v3M14 3v3M10 18v3M14 18v3M3 10h3M3 14h3M18 10h3M18 14h3"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linecap="round"
                /></svg
              >Parallel mesher and solver in WebAssembly
            </li>
            <li>
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path
                  d="M6 3h8l4 4v14H6zM14 3v4h4"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linejoin="round"
                /></svg
              >Export .vtu, save the study as .fea
            </li>
          </ul>
        </div>
      </article>
      <article class="f f5" style="--c: #b46a00">
        <span class="n" />
        <div>
          <h3>Validated against analytical results</h3>
          <p>
            The solver is compared with analytical solutions for standard cases. The report gives
            each case, the expected value, the FEAther convergence analysis and the error.
          </p>
          <a class="more" :href="`${base}validation_report`">Read the validation report</a>
        </div>
      </article>
      <article class="f f6" style="--c: #5b6672">
        <span class="n" />
        <div>
          <h3>Open data formats</h3>
          <p>
            FEAther exports the results as .vtu files that open in ParaView and other tools. The
            study file (.fea) is an open and documented format.
          </p>
          <a class="more" :href="`${base}fea_format_specification`"
            >Read the .fea format specification</a
          >
        </div>
      </article>
    </div>
  </section>
</template>

<style scoped>
.feat {
  max-width: 1360px;
  margin: 0 auto;
  padding: 96px 24px 40px;
}
.feat > h2 {
  font-size: 34px;
  font-weight: 800;
  letter-spacing: -0.03em;
  line-height: 1.1;
}
.lede {
  margin-top: 12px;
  color: var(--muted);
  font-size: 17px;
  max-width: 60ch;
  line-height: 1.5;
}
ul {
  margin: 0;
  padding: 0;
  list-style: none;
}
.grid {
  display: grid;
  grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr);
  grid-template-areas: 'scene f2' 'scene f4' 'f3 f1' 'f5 f6';
  gap: 40px 56px;
  margin-top: 40px;
}
.f2 {
  grid-area: f2;
  align-self: end;
}
.f4 {
  grid-area: f4;
}
.f3 {
  grid-area: f3;
}
.f1 {
  grid-area: f1;
}
.f5 {
  grid-area: f5;
}
.f6 {
  grid-area: f6;
}
.f3,
.f1,
.f5,
.f6 {
  padding-top: 28px;
  border-top: 1px solid var(--line);
}
.scene {
  grid-area: scene;
  position: relative;
  display: grid;
  place-items: center;
  min-height: 420px;
  margin: 0;
  border-radius: 16px;
  border: 1px solid var(--line);
  background-color: var(--paper);
  background-image: radial-gradient(#cfd6dd 1px, transparent 1px);
  background-size: 18px 18px;
}
.part {
  position: absolute;
  top: 3%;
  bottom: 64px;
  left: 50%;
  transform: translateX(-50%);
  aspect-ratio: 0.8576;
}
.part img {
  display: block;
  width: 100%;
  height: 100%;
}
.legend {
  position: absolute;
  right: 18px;
  top: 16px;
  width: 170px;
  font-size: 12px;
}
.legend b {
  display: block;
  margin-bottom: 4px;
}
.ramp {
  height: 10px;
  border-radius: 3px;
  background: linear-gradient(
    90deg,
    #0d0887,
    #46039f,
    #7201a8,
    #9c179e,
    #bd3786,
    #d8576b,
    #ed7953,
    #fb9f3a,
    #fdca26,
    #f0f921
  );
}
.ticks {
  display: flex;
  justify-content: space-between;
  margin-top: 3px;
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}
.refine {
  position: absolute;
  left: 50%;
  bottom: 16px;
  transform: translateX(-50%);
  display: grid;
  justify-items: center;
  gap: 10px;
}
.refine .btn {
  font-size: 15px;
}
.progress {
  display: grid;
  gap: 4px;
  width: 220px;
  font-size: 12px;
  font-weight: 600;
  color: var(--muted);
  text-align: center;
}
.bar {
  height: 6px;
  border-radius: 3px;
  background: var(--soft);
  overflow: hidden;
}
.bar i {
  display: block;
  height: 100%;
  background: var(--filament);
}
.f {
  display: grid;
  grid-template-columns: 12px minmax(0, 1fr);
  gap: 12px;
  align-content: start;
}
.n {
  width: 12px;
  height: 12px;
  margin-top: 8px;
  border-radius: 50%;
  background: var(--c);
}
h3 {
  font-size: 18px;
  font-weight: 700;
  letter-spacing: -0.01em;
  line-height: 28px;
}
.f p {
  margin-top: 4px;
  color: var(--muted);
  line-height: 1.5;
  font-size: 15px;
  max-width: 52ch;
}
.f p + * {
  margin-top: 16px;
}
.chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.chips li {
  padding: 5px 11px;
  border-radius: 999px;
  border: 1px solid var(--line);
  background: var(--panel);
  font-size: 13px;
  font-weight: 600;
}
.section {
  display: block;
  width: 100%;
  max-width: 260px;
  height: auto;
}
.split {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 24px;
  align-items: center;
}
.chart {
  display: block;
  width: 100%;
  max-width: 340px;
  height: auto;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 8px;
}
.chart text {
  font-size: 11px;
  fill: var(--muted);
}
.facts {
  display: grid;
  gap: 8px;
}
.facts li {
  display: grid;
  grid-template-columns: 22px 1fr;
  gap: 10px;
  font-size: 14px;
  line-height: 1.45;
}
.facts svg {
  width: 20px;
  height: 20px;
  color: var(--filament);
}
.more {
  display: inline-block;
  color: var(--filament);
  font-size: 14px;
  font-weight: 600;
  text-decoration: none;
}
.more:hover {
  text-decoration: underline;
}
@media (max-width: 959.98px) {
  .feat {
    padding: 56px 16px 24px;
  }
  .feat > h2 {
    font-size: 26px;
  }
  .lede {
    font-size: 15px;
  }
  .legend {
    width: 110px;
    right: 10px;
    top: 10px;
    font-size: 10px;
  }
  .split {
    grid-template-columns: minmax(0, 1fr);
  }
  .scene {
    aspect-ratio: 4 / 3;
    min-height: 0;
  }
  .grid {
    grid-template-columns: minmax(0, 1fr);
    grid-template-areas: none;
    gap: 32px;
    margin-top: 24px;
  }
  .grid > * {
    grid-area: auto;
  }
  .f3,
  .f1,
  .f5,
  .f6 {
    padding-top: 0;
    border-top: 0;
  }
}
</style>
