<script setup lang="ts">
import { fmt } from '@/stores/project'
import { FAMILIES, math, type CaseResult } from './data'
import MathText from './MathText.vue'

defineProps<{ cases: CaseResult[] }>()

type Point = [number, number, number]
const corner = (index: number): Point => [index & 1, (index >> 1) & 1, (index >> 2) & 1]
const center: Point = [0.5, 0.5, 0.5]

function kuhn(): Point[][][] {
  return [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
  ].map(([a, b]) => {
    const v = [0, 1 << a!, (1 << a!) | (1 << b!), 7].map(corner)
    return [0, 1, 2, 3].map((skip) => v.filter((_, index) => index !== skip))
  })
}

function prisms(): Point[][][] {
  return [
    [0, 1, 3],
    [0, 3, 2],
  ].map((triangle) => {
    const bottom = triangle.map(corner)
    const top = triangle.map((index) => corner(index | 4))
    return [
      bottom,
      top,
      ...[0, 1, 2].map((i) => [bottom[i]!, bottom[(i + 1) % 3]!, top[(i + 1) % 3]!, top[i]!]),
    ]
  })
}

function pyramids(): Point[][][] {
  return [
    [0, 2, 6, 4],
    [1, 3, 7, 5],
    [0, 1, 5, 4],
    [2, 3, 7, 6],
    [0, 1, 3, 2],
    [4, 5, 7, 6],
  ].map((quad) => {
    const base = quad.map(corner)
    return [base, ...[0, 1, 2, 3].map((i) => [base[i]!, base[(i + 1) % 4]!, center])]
  })
}

/** Exploded oblique view: each cell moves away from the hex center. Faces are drawn back to front. */
function draw(cells: Point[][][]) {
  return cells
    .flatMap((cell) => {
      const points = cell.flat()
      const shift = [0, 1, 2].map(
        (axis) =>
          (points.reduce((sum, point) => sum + point[axis]!, 0) / points.length - 0.5) * 0.9,
      )
      return cell.map((face) => {
        const moved = face.map((point) => point.map((value, axis) => value - 0.5 + shift[axis]!))
        return {
          depth: moved.reduce(
            (sum, [x, y, z]) => sum + (0.34 * x! + 0.94 * y!) * 0.91 + 0.42 * z!,
            0,
          ),
          points: moved
            .map(
              ([x, y, z]) =>
                `${((0.94 * x! - 0.34 * y!) * 64).toFixed(1)},${(((0.34 * x! + 0.94 * y!) * 0.42 - 0.91 * z!) * 64).toFixed(1)}`,
            )
            .join(' '),
        }
      })
    })
    .sort((a, b) => a.depth - b.depth)
}

const patterns = [
  {
    name: 'TET10',
    color: 'var(--filament)',
    count: 6,
    text: '6 tetrahedra along one main diagonal (Kuhn split)',
    faces: draw(kuhn()),
  },
  {
    name: 'PENTA15',
    color: 'var(--safe)',
    count: 2,
    text: '2 prisms, triangles on the faces normal to the prism axis',
    faces: draw(prisms()),
  },
  {
    name: 'PYRA13',
    color: 'var(--warn)',
    count: 6,
    text: '6 pyramids with a new node at the hex center',
    faces: draw(pyramids()),
  },
]
const mix = [
  ['TET10', 'var(--filament)'],
  ['PENTA15', 'var(--safe)'],
  ['PENTA15', 'var(--safe)'],
  ['PYRA13', 'var(--warn)'],
] as const
</script>

<template>
  <section>
    <h2>Cell patterns</h2>
    <p>
      Each family divides the hexahedra of a structured grid into quadratic cells. The drawings show
      1 hex with its cells moved apart.
    </p>
    <div class="patterns">
      <figure v-for="pattern in patterns" :key="pattern.name">
        <svg
          viewBox="-115 -120 230 240"
          role="img"
          :aria-label="`${pattern.name}: ${pattern.text}`"
        >
          <polygon
            v-for="(face, index) in pattern.faces"
            :key="index"
            :points="face.points"
            :fill="pattern.color"
            fill-opacity="0.25"
            stroke="var(--ink)"
            stroke-linejoin="round"
          />
        </svg>
        <figcaption>
          <strong>{{ pattern.name }}</strong>: {{ pattern.text }}. {{ pattern.count }} cells for
          each hex.
        </figcaption>
      </figure>
      <figure>
        <svg viewBox="-10 -10 220 220" role="img" aria-label="Mix: a 2 × 2 pattern of hex columns">
          <g v-for="(cell, index) in mix" :key="index">
            <rect
              :x="(index % 2) * 100"
              :y="(1 - Math.floor(index / 2)) * 100"
              width="100"
              height="100"
              :fill="cell[1]"
              fill-opacity="0.25"
              stroke="var(--ink)"
            />
            <text
              :x="(index % 2) * 100 + 50"
              :y="(1 - Math.floor(index / 2)) * 100 + 55"
              text-anchor="middle"
            >
              {{ cell[0] }}
            </text>
          </g>
        </svg>
        <figcaption>
          <strong>Mix</strong>: a 2 × 2 pattern of hex columns, seen along the column axis. Pyramid
          hexes touch prism hexes only through quadrilateral faces. Tetrahedron hexes touch prism
          hexes only through triangle faces with the same diagonal.
        </figcaption>
      </figure>
    </div>
    <p>
      The midside nodes are on the true geometry. Production uses the app mesher on an STL of the
      part, with the app default walls: a wall layer of PENTA15 cells and a TET10 core, with TET10
      and PYRA13 cells where the wall layer collapses.
    </p>
  </section>

  <section>
    <h2>Cell counts</h2>
    <p>The cell count of each level, from the coarsest to the finest.</p>
    <div class="table">
      <table>
        <thead>
          <tr>
            <th>Case</th>
            <th v-for="[id, name] in FAMILIES" :key="id">{{ name }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="item in cases" :key="item.id">
            <td>{{ item.id }}</td>
            <td v-for="[id] in FAMILIES" :key="id">
              <MathText
                :text="
                  item.families
                    .find((family) => family.family === id)
                    ?.levels.map((level) => math(fmt(level.cells)))
                    .join(', ') || 'Not run'
                "
              />
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>

<style scoped>
.patterns {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
  gap: 16px;
}
figure {
  display: grid;
  gap: 8px;
  align-content: start;
}
svg {
  width: 100%;
  max-width: 240px;
  justify-self: center;
}
text {
  font-size: 14px;
  fill: var(--ink);
}
</style>
