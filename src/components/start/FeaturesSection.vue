<script setup lang="ts">
const base = import.meta.env.BASE_URL

/** Mesh of an L-shaped part with cells of 8, cut `level` times at the inner corner (16, 16). */
function lMesh(level: number) {
  const cells: number[][] = []
  const split = (x: number, y: number, s: number, depth: number): void => {
    if (x >= 16 && y < 16) return
    const near = Math.hypot(
      Math.min(Math.max(16, x), x + s) - 16,
      Math.min(Math.max(16, y), y + s) - 16,
    )
    if (depth < level && near < [6, 3][depth]!) {
      for (const [a, b] of [
        [0, 0],
        [s / 2, 0],
        [0, s / 2],
        [s / 2, s / 2],
      ])
        split(x + a!, y + b!, s / 2, depth + 1)
    } else cells.push([x, y, s])
  }
  for (let x = 0; x < 32; x += 8) for (let y = 0; y < 32; y += 8) split(x, y, 8, 0)
  return cells.map(([x, y, s]) => `M${x},${y}h${s}v${s}h${-s!}zM${x},${y}l${s},${s}`).join('')
}
const points = [
  [102, 85],
  [196, 45],
  [289, 40],
]
const meshes = points.map(([x], i) => ({ x: x!, d: lMesh(i) }))
</script>

<template>
  <section id="features" class="feat" aria-labelledby="features-title">
    <h2 id="features-title">Features</h2>
    <p class="lede">
      FEAther is a finite element solver made for 3D printed parts. It runs in the browser and keeps
      your files on this computer.
    </p>
    <div class="grid">
      <article class="f" style="--c: #0d0887">
        <h3>From linear elasticity to buckling</h3>
        <p>
          Start with a fast linear elastic solve. Then, turn on additional physics when needed, like
          for compliant mechanisms, flexible materials, or bistable mechanisms.
        </p>
        <svg
          class="figure"
          viewBox="19 0 284 140"
          width="284"
          height="140"
          role="img"
          aria-label="Load and displacement of a linear elastic, a plastic and a snap-through part"
        >
          <path class="axis" d="M20,8V118H300" />
          <text x="26" y="12">Load</text>
          <text x="300" y="134" text-anchor="end">Displacement</text>
          <path d="M20,118L145.5,17.2" stroke="#8d99a6" />
          <text x="152" y="21">Linear elastic</text>
          <path d="M20,118L77.9,71.2C101.1,52.9 135.9,48.3 220.8,46.5" stroke="#2747d8" />
          <text x="227" y="50" fill="#2747d8">Plasticity</text>
          <path
            d="M20,118C49,96 77.9,86.8 101.1,86.8C124.3,86.8 135.9,107 159,107C184.1,107 199.6,90.5 218.9,75.8"
            stroke="#7c03a8"
          />
          <text x="225" y="80" fill="#7c03a8">Snap-through</text>
        </svg>
        <ul class="chips extra">
          <li>Linear elastic</li>
          <li>Plasticity</li>
          <li>Large rotations</li>
          <li>Large strain</li>
          <li>Buckling</li>
          <li>Snap-through</li>
          <li>Modal analysis</li>
        </ul>
      </article>
      <article class="f" style="--c: #4b03a1">
        <h3>Refine until the result converges</h3>
        <p>
          Automatically refine the simulation where needed and solve again. A chart shows when the
          predicted values converge.
        </p>
        <svg
          class="figure"
          viewBox="39 -4 283 172"
          width="283"
          height="172"
          role="img"
          aria-label="Stress at the weak point for 3 meshes, refined at the inner corner, comes near the converged value"
        >
          <path class="axis" d="M40,4V114H320" />
          <text x="46" y="8">Stress at the weak point</text>
          <path d="M40,37H320" stroke="#2747d8" stroke-dasharray="4 4" opacity="0.6" />
          <text x="46" y="32" fill="#2747d8">Converged value</text>
          <polyline :points="points.join(' ')" stroke="#2747d8" />
          <circle v-for="[x, y] in points" :key="x" :cx="x" :cy="y" r="3.5" fill="#2747d8" />
          <g v-for="m in meshes" :key="m.x">
            <path class="axis" :d="`M${m.x},114v6`" />
            <g :transform="`translate(${m.x - 20} 128) scale(1.25)`">
              <path d="M0,0h16v16h16v16h-32z" fill="#fff" />
              <path :d="m.d" class="mesh" />
              <path d="M0,0h16v16h16v16h-32z" class="outline" />
            </g>
          </g>
        </svg>
      </article>
      <article class="f" style="--c: #7c03a8">
        <h3>Made for 3D printed parts</h3>
        <p>
          FEAther meshes the walls and the weaker infill as two materials, and is aware of the
          printing orientation. The simulation finds if the material yields or if the print layers
          separate.
        </p>
        <svg
          class="figure"
          viewBox="19 0 251 150"
          width="251"
          height="150"
          role="img"
          aria-label="Section of a beam: 3 walls around a 20 % infill"
        >
          <defs>
            <clipPath id="features-infill">
              <rect x="32" y="22" width="126" height="106" rx="3" />
            </clipPath>
          </defs>
          <rect x="20" y="10" width="150" height="130" rx="8" fill="#fff" />
          <g fill="none" stroke="#157a52" stroke-width="3">
            <rect x="22" y="12" width="146" height="126" rx="7" />
            <rect x="26" y="16" width="138" height="118" rx="5" />
            <rect x="30" y="20" width="130" height="110" rx="4" />
          </g>
          <g clip-path="url(#features-infill)" stroke="#9fb3a8" stroke-width="1.2">
            <path
              v-for="i in 23"
              :key="i"
              :d="`M${16 * i - 136},0L${16 * i - 16},150M${16 * i - 16},0L${16 * i - 136},150`"
            />
          </g>
          <path class="leader" d="M169,26H196M140,75H196" />
          <text x="202" y="30">3 walls</text>
          <text x="202" y="79">20 % infill</text>
        </svg>
      </article>
      <article class="f" style="--c: #a62097">
        <h3>Light, and local to your computer</h3>
        <p>
          No install, no account, and no upload. FEAther runs in the browser and works offline after
          the first visit. The mesher and the solver run in parallel on your device.
        </p>
        <ul class="facts figure">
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
                d="M3 5h18v14H3zM3 9h18M6 7h.01M8.5 7h.01"
                fill="none"
                stroke="currentColor"
                stroke-width="1.8"
                stroke-linecap="round"
                stroke-linejoin="round"
              /></svg
            >Studies saved on your browser
          </li>
        </ul>
      </article>
      <article class="f" style="--c: #c8437b">
        <h3>Validated against analytical results</h3>
        <p>
          The solver is compared with analytical solutions for standard cases. The report gives each
          case, the expected value, the FEAther convergence analysis and the error.
        </p>
        <a class="more extra" :href="`${base}validation_report`">Read the validation report</a>
      </article>
      <article class="f" style="--c: #e3675f">
        <h3>Open data formats</h3>
        <p>
          FEAther exports the results as .vtu files that open in ParaView and other tools. The study
          file (.fea) is an open and documented format.
        </p>
        <a class="more extra" :href="`${base}fea_format_specification`"
          >Read the .fea format specification</a
        >
      </article>
    </div>
    <p class="lede request">
      Want more features? File a
      <a href="https://github.com/sphamba/feather/issues/new?template=feat.md">feature request</a>,
      or
      <a href="https://github.com/sphamba/feather/fork">fork the repository</a>
      and open a
      <a href="https://github.com/sphamba/feather/blob/main/CONTRIBUTING.md">pull request</a>.
    </p>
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
.request {
  max-width: none;
}
.request a {
  color: var(--filament);
  font-weight: 600;
  text-decoration: none;
}
.request a:hover {
  text-decoration: underline;
}
.grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  column-gap: 64px;
  margin-top: 40px;
}
.f {
  display: grid;
  grid-row: span 4;
  grid-template-rows: subgrid;
  align-content: start;
  padding: 24px 0 48px;
  border-top: 1px solid var(--line);
}
h3 {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 18px;
  font-weight: 700;
  letter-spacing: -0.01em;
  line-height: 28px;
}
h3::before {
  content: '';
  flex: none;
  width: 10px;
  height: 10px;
  border-radius: 50%;
  background: var(--c);
}
.f p {
  margin-top: 4px;
  color: var(--muted);
  line-height: 1.5;
  font-size: 15px;
  max-width: 52ch;
}
.figure {
  grid-row: 3;
  align-self: center;
  margin-top: 20px;
}
svg.figure {
  display: block;
  align-self: start;
  max-width: 100%;
  height: auto;
  overflow: visible;
  fill: none;
  stroke-width: 2;
}
.figure text {
  font-size: 12px;
  stroke: none;
}
.figure text:not([fill]) {
  fill: var(--muted);
}
.axis,
.leader {
  stroke: #8d99a6;
  stroke-width: 1;
}
.leader {
  stroke-width: 0.8;
}
.mesh {
  stroke: var(--filament);
  stroke-width: 0.5;
}
.outline {
  stroke: var(--ink);
  stroke-width: 0.8;
}
.extra {
  grid-row: 4;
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
.facts {
  display: grid;
  gap: 12px;
}
.facts li {
  display: grid;
  grid-template-columns: 22px 1fr;
  gap: 10px;
  align-items: center;
  font-size: 15px;
  line-height: 1.45;
}
.facts svg {
  width: 20px;
  height: 20px;
  color: var(--filament);
}
.more {
  justify-self: start;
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
  .grid {
    grid-template-columns: minmax(0, 1fr);
    margin-top: 24px;
  }
  svg.figure {
    justify-self: center;
  }
}
</style>
