<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import SegmentedControl from '@/components/controls/SegmentedControl.vue'
import json from '../results.json'
import CaseCard from './CaseCard.vue'
import { label } from './cases'
import {
  errorText,
  FAMILIES,
  hashTab,
  overviewRows,
  PHYSICS,
  physicsName,
  power,
  rateText,
  tabOf,
  type Results,
} from './data'
import MathText from './MathText.vue'
import MeshPatterns from './MeshPatterns.vue'

const results = json as unknown as Results
const exact = results.solver.exact_error
const overview = overviewRows(results.cases)
const tabs = [
  ['overview', 'Overview'],
  ...PHYSICS.map(([id, name]) => [tabOf(id), name] as const),
  ['meshes', 'Meshes'],
] as const
type Tab = (typeof tabs)[number][0]

const hash = () => decodeURIComponent(location.hash.slice(1))
const read = (): Tab =>
  tabs.find(([id]) => id === hashTab(hash(), results.cases))?.[0] ?? 'overview'
const tab = ref<Tab>(read())
const sync = async () => {
  tab.value = read()
  await nextTick()
  document.getElementById(hash())?.scrollIntoView()
}
onMounted(() => {
  addEventListener('hashchange', sync)
  void sync()
})
onUnmounted(() => removeEventListener('hashchange', sync))
watch(tab, (value) => {
  if (read() !== value) location.hash = value
})
const cases = computed(() => results.cases.filter((item) => tabOf(item.physics) === tab.value))
</script>

<template>
  <main class="spec">
    <h1>Validation report</h1>
    <SegmentedControl v-model="tab" :options="tabs" label="Report section" />
    <template v-if="tab === 'overview'">
      <h2>Method</h2>
      <p>
        Each case has an analytical reference solution. Each case runs a convergence study on
        hand-built meshes of 4 element families: TET10, PENTA15, PYRA13 and a conforming mix of the
        3. The levels have <MathText text="$n$, $2n$, $4n$ and $8n$" /> divisions. The Production
        series uses the app mesher and the app solve path on some of the cases. Each quantity has an
        error limit for the first level of each family. A higher error fails the validation run.
      </p>
      <ul>
        <li>
          <MathText
            text="Relative error: $e = |\text{value} - \text{reference}| / |\text{reference}|$."
          />
        </li>
        <li><MathText text="Mesh size: $h = (V / \text{cells})^{1/3}$." /></li>
        <li>
          <MathText text="Observed rate between 2 levels: $p = \ln(e_1/e_2) / \ln(h_1/h_2)$." />
        </li>
        <li>
          <MathText
            :text="`An error below ${power(exact, 0)} is at the round-off level. The report shows it as &quot;Exact&quot; and gives no rate.`"
          />
        </li>
      </ul>
      <p>
        <MathText
          :text="`Linear solve tolerance ${power(results.solver.tolerance, 0)} (relative residual). ${results.solver.threads} threads.`"
        />
      </p>
      <h2>Overview</h2>
      <p>
        The error of the finest level and the last observed rate (<MathText text="$p$" />) for each
        family. A number refers to a note below the table.
      </p>
      <div class="table wide">
        <table>
          <thead>
            <tr>
              <th>Case</th>
              <th>Value</th>
              <th v-for="[id, name] in FAMILIES" :key="id">{{ name }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="row in overview.rows" :key="`${row.id}-${row.quantity}`">
              <td>
                <a :href="`#${row.id}`">{{ row.id }}</a>
                <small>{{ physicsName(row.physics) }}</small>
              </td>
              <td><MathText :text="label(row.quantity)" /></td>
              <td v-for="(cell, index) in row.cells" :key="index">
                <MathText :text="errorText(cell.error, exact)" />
                <small v-if="rateText(cell.rate)"
                  ><MathText :text="rateText(cell.rate, 'p = ')"
                /></small>
                <sup v-if="cell.note">{{ cell.note }}</sup>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <ol>
        <li v-for="note in overview.notes" :key="note">{{ note }}</li>
      </ol>
    </template>
    <MeshPatterns v-else-if="tab === 'meshes'" :cases="results.cases" />
    <CaseCard v-for="item in cases" v-else :key="item.id" :item :exact />
  </main>
</template>

<style>
.spec .seg {
  margin-top: 16px;
}
.spec .wide {
  width: max-content;
  min-width: 100%;
  max-width: calc(100vw - 48px);
  margin-left: 50%;
  transform: translateX(-50%);
}
.spec td {
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.spec td small {
  display: block;
  color: var(--muted);
}
.spec summary {
  color: var(--muted);
  font-size: 14px;
  cursor: pointer;
}
</style>
