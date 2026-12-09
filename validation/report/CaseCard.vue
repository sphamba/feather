<script setup lang="ts">
import { computed } from 'vue'
import { fmt, group } from '@/stores/project'
import CaseSchematic from './CaseSchematic.vue'
import ReportChart, { type ReportSeries } from './ReportChart.vue'
import { CASES, label, parameterText } from './cases'
import {
  errorText,
  FAMILIES,
  math,
  power,
  rateText,
  slopeTriangle,
  valueText as value,
  type CaseResult,
} from './data'
import MathText from './MathText.vue'
import { plain } from './tex'

const props = defineProps<{ item: CaseResult; exact: number }>()
const text = computed(() => CASES[props.item.id])
const families = computed(() =>
  FAMILIES.flatMap(([id, name, color, dash]) => {
    const result = props.item.families.find((family) => family.family === id)
    return result ? [{ ...result, name, color, dash }] : []
  }),
)
const withLevels = computed(() => families.value.filter((family) => family.levels.length))
const notes = computed(() => families.value.filter((family) => family.note))

const convergence = computed(() =>
  props.item.quantities.map((quantity) => {
    const series: ReportSeries[] = withLevels.value.map((family) => ({
      label: family.name,
      color: family.color,
      dash: family.dash,
      points: family.levels
        .filter((level) => level.errors[quantity.name]! >= props.exact)
        .map((level) => ({
          x: level.h,
          y: level.errors[quantity.name]!,
          title: plain(
            `${family.name}, n = ${level.n}, h = ${value(level.h)}, error ${errorText(level.errors[quantity.name]!, props.exact)}`,
          ),
        })),
    }))
    const points = series.flatMap((entry) => entry.points)
    const rate = quantity.expected_rate
    const labels = []
    if (rate !== null && points.length) {
      const h = Math.min(...points.map((point) => point.x))
      const error = Math.min(...points.map((point) => point.y)) / 2 ** (rate + 1)
      const triangle = slopeTriangle(h, error, rate)
      series.push({
        label: `Rate ${rate}`,
        color: 'var(--muted)',
        points: triangle,
        markers: false,
      })
      labels.push({ x: 2 * h, y: error, radius: 0, label: String(rate) })
    }
    return { quantity, series, labels, exact: !points.length }
  }),
)

const response = computed(() => {
  const [load, ...columns] = props.item.curve.columns
  if (!load) return []
  return columns.map((column, index) => ({
    column,
    load,
    series: [
      {
        label: 'Reference',
        color: 'var(--muted)',
        dash: '4 3',
        markers: false,
        points: props.item.curve.reference.map((row) => ({ x: row[index + 1]!, y: row[0]! })),
      },
      ...withLevels.value.map((family) => {
        const level = family.levels[family.levels.length - 1]!
        return {
          label: `${family.name}, n = ${level.n}`,
          color: family.color,
          dash: family.dash,
          points: [[0, ...props.item.curve.reference[0]!.slice(1)], ...level.curve].map((row) => ({
            x: row[index + 1]!,
            y: row[0]!,
            title: plain(
              `${family.name}: ${label(load)} ${value(row[0]!)}, ${label(column)} ${value(row[index + 1]!)}`,
            ),
          })),
        }
      }),
    ] as ReportSeries[],
  }))
})
</script>

<template>
  <article :id="item.id">
    <h2>{{ item.id }} {{ item.title }}</h2>
    <p v-if="text"><MathText :text="text.description" /></p>
    <div class="setup">
      <CaseSchematic
        v-if="text"
        :shape="text.shape"
        :parameters="item.parameters"
        :title="item.title"
      />
      <div>
        <h3>Reference</h3>
        <MathText v-for="line in text?.formula" :key="line" :text="line" display />
        <dl class="kv">
          <template v-for="(number, name) in item.parameters" :key="name">
            <dt><MathText :text="parameterText(name)" /></dt>
            <dd><MathText :text="value(number)" /></dd>
          </template>
        </dl>
      </div>
    </div>
    <ul>
      <li v-for="note in text?.notes" :key="note"><MathText :text="note" /></li>
      <li v-for="family in notes" :key="family.family">
        <strong>{{ family.name }}:</strong> {{ family.note }}
      </li>
    </ul>

    <section v-for="entry in convergence" :key="entry.quantity.name">
      <h3><MathText :text="label(entry.quantity.name)" /></h3>
      <p>
        <MathText
          :text="`Reference ${value(entry.quantity.reference)}. ${
            entry.quantity.expected_rate === null
              ? 'No expected rate.'
              : `Expected rate $${entry.quantity.expected_rate}$.`
          } Error limit ${power(entry.quantity.limit, 0)} at the first level.`"
        />
      </p>
      <p v-if="entry.exact" class="exact">
        <MathText
          :text="`Exact for each mesh: the error is below ${power(exact, 0)} (round-off level).`"
        />
      </p>
      <ReportChart
        v-else
        log
        :series="entry.series"
        :labels="entry.labels"
        x="Mesh size h (mm, log scale)"
        y="Relative error (log scale)"
        :summary="plain(`Relative error of ${label(entry.quantity.name)} against the mesh size`)"
      />
      <details>
        <summary>Data table</summary>
        <div class="table">
          <table>
            <thead>
              <tr>
                <th>Family</th>
                <th><MathText text="$n$" /></th>
                <th><MathText text="$h$ (mm)" /></th>
                <th>Value</th>
                <th>Error</th>
                <th>Rate</th>
              </tr>
            </thead>
            <tbody>
              <template v-for="family in families" :key="family.family">
                <tr v-for="(level, index) in family.levels" :key="level.n">
                  <td>{{ family.name }}</td>
                  <td><MathText :text="math(String(level.n))" /></td>
                  <td><MathText :text="value(level.h)" /></td>
                  <td><MathText :text="value(level.values[entry.quantity.name]!)" /></td>
                  <td><MathText :text="errorText(level.errors[entry.quantity.name]!, exact)" /></td>
                  <td>
                    <MathText :text="rateText(family.rates[entry.quantity.name]?.[index - 1])" />
                  </td>
                </tr>
              </template>
            </tbody>
          </table>
        </div>
      </details>
    </section>

    <section v-for="entry in response" :key="entry.column">
      <h3><MathText :text="`Load response: ${label(entry.column)}`" /></h3>
      <p>The finest level of each family and the reference curve.</p>
      <ReportChart
        :series="entry.series"
        :x="plain(label(entry.column))"
        :y="plain(label(entry.load))"
        :summary="plain(`${label(entry.load)} against ${label(entry.column)}`)"
      />
      <details>
        <summary>Data table</summary>
        <div class="table">
          <table>
            <thead>
              <tr>
                <th>Series</th>
                <th><MathText :text="label(entry.load)" /></th>
                <th><MathText :text="label(entry.column)" /></th>
              </tr>
            </thead>
            <tbody>
              <template v-for="series in entry.series" :key="series.label">
                <tr v-for="(point, index) in series.points" :key="index">
                  <td>{{ series.label }}</td>
                  <td><MathText :text="value(point.y)" /></td>
                  <td><MathText :text="value(point.x)" /></td>
                </tr>
              </template>
            </tbody>
          </table>
        </div>
      </details>
    </section>

    <section>
      <h3>Cost</h3>
      <div class="table">
        <table>
          <thead>
            <tr>
              <th>Family</th>
              <th><MathText text="$n$" /></th>
              <th>DOF</th>
              <th>Cells</th>
              <th>Solve time (s)</th>
              <th>PCG iterations</th>
              <th>Newton iterations</th>
              <th>Load steps</th>
            </tr>
          </thead>
          <tbody>
            <template v-for="family in families" :key="family.family">
              <tr v-for="level in family.levels" :key="level.n">
                <td>{{ family.name }}</td>
                <td><MathText :text="math(String(level.n))" /></td>
                <td><MathText :text="math(fmt(level.dofs))" /></td>
                <td><MathText :text="math(fmt(level.cells))" /></td>
                <td><MathText :text="math(group(level.solve_time.toFixed(2)))" /></td>
                <td><MathText :text="math(fmt(level.pcg_iterations))" /></td>
                <td><MathText :text="math(fmt(level.newton_iterations))" /></td>
                <td><MathText :text="math(fmt(level.load_steps))" /></td>
              </tr>
              <tr v-if="!family.levels.length">
                <td>{{ family.name }}</td>
                <td colspan="7">Not run</td>
              </tr>
            </template>
          </tbody>
        </table>
      </div>
    </section>
  </article>
</template>

<style scoped>
.setup {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
  gap: 16px;
  align-items: start;
  margin-bottom: 12px;
}
.exact {
  color: var(--safe);
  font-weight: 600;
}
</style>
