# Material chart and custom material

Status: Done

## 1. Scope

Add a stress-strain chart to the Material step. The chart shows the solid filament model, not the infill core model. Add editable material values and one Custom filament slot. Use one shared SVG chart component for this chart and for the convergence chart.

Do not change the material law or the solve request layout. The plastic law and the hardening formula come from `docs/design/0017-nonlinear-material.md` section 3. Do not add a dependency or browser storage.

| Area            | Current behavior                                                                        | Required behavior                                                |
| --------------- | --------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| Presets         | Six fixed filament buttons                                                              | The same six buttons, then one Custom button                     |
| Active values   | The store reads `E`, `nu`, `density`, `yield`, and `hardening` from the selected preset | The store holds active values that the solve and the chart read  |
| Strength fields | Two fields below the filament buttons                                                   | The same two fields in a disclosure with the other five fields   |
| Strength edit   | Recalculate safety on the existing result                                               | Keep the result and study. The next solve uses the new strengths |
| Custom values   | No Custom slot                                                                          | One cached set of seven values                                   |
| Plastic branch  | No chart                                                                                | Always visible, also when Plasticity is off                      |
| Fields          | Only strengths are editable                                                             | All seven values are editable in a disclosure that starts closed |
| Chart code      | `ConvergenceChart.vue` draws its own SVG                                                | `LineChart.vue` draws both charts                                |

## 2. Material state and edit rules

### 2.1 Store data

Export a material value type from `src/stores/project.ts`. Keep display metadata such as `color`, `note`, and `source` outside this type.

```ts
export interface MaterialValues {
  E: number
  nu: number
  density: number
  yield: number
  hardening: number
  strengthXY: number
  strengthZ: number
}
export type MaterialKey = keyof MaterialValues

const valuesOf = (value: MaterialValues): MaterialValues => ({ ...value })
```

Inside the store, keep one active object and one Custom object. Start both from PLA. The active object is the single source for the chart, self-weight, the failure check, and the solve request.

```ts
const filament = ref('PLA')
const active = reactive<MaterialValues>(valuesOf(FILAMENTS[0]!))
const custom = reactive<MaterialValues>(valuesOf(FILAMENTS[0]!))
const material = computed<MaterialValues>(() => ({ ...active }))

function editMaterial(key: MaterialKey, value: number) {
  if (!Number.isFinite(value)) return
  if (filament.value !== 'Custom') {
    Object.assign(custom, active)
    filament.value = 'Custom'
  }
  active[key] = value
  custom[key] = value
}

watch(
  filament,
  (id) => {
    const preset = FILAMENTS.find((item) => item.id === id) ?? FILAMENTS[0]!
    Object.assign(active, id === 'Custom' ? custom : valuesOf(preset))
  },
  { flush: 'sync' },
)
```

Keep `strengthXY` and `strengthZ` as computed store fields with setters that call `editMaterial`. This keeps their current public store API. Expose the read-only computed `material` and the `editMaterial` action for the Material step.

Change `makeSolveInput` so that it accepts a `MaterialValues` argument instead of a filament id. Pass `material.value` from `runSolve`.

```ts
material: new Float64Array([
  values.E,
  values.nu,
  values.density * 1e-12,
  values.yield,
  values.hardening,
]),
```

Use `active.density` in `partWeight`. Continue to use active `strengthXY` and `strengthZ` in `updateSafety`. Keep `printDirection` in the safety-recalculation watch. Material edits keep the result, the convergence study and the buckling result.

### 2.2 Selection and Custom cache

| User action                             | Active values                                                  | Custom cache                                              | Selection         |
| --------------------------------------- | -------------------------------------------------------------- | --------------------------------------------------------- | ----------------- |
| Pick a preset                           | Reset all seven values from that preset                        | Do not change                                             | The picked preset |
| Pick Custom                             | Copy all seven cached values to active                         | Do not change                                             | Custom            |
| Edit a field while a preset is selected | Copy every active value to Custom, then apply the edit         | The copied values with the edit                           | Custom            |
| Edit a field while Custom is selected   | Apply only that edit                                           | Apply only that edit                                      | Custom            |
| Pick a preset, then edit a field        | Start from the newly picked preset, not from old Custom values | Replace the old cache with the preset values and the edit | Custom            |

An edit includes every field in `MaterialValues`. A pick of a filament never makes a partial update. A valid edit changes the active chart at once and has the result effect in section 6.

For the button metadata, append one local item. Do not add it to the fixed `FILAMENTS` preset array.

```ts
const FILAMENT_BUTTONS = [
  ...FILAMENTS,
  {
    id: 'Custom',
    color: '#5b6672',
    note: 'Material values edited for this project.',
    source: 'Custom values',
  },
]
```

The existing `selected` computed searches `FILAMENT_BUTTONS`. The button loop uses the same array and writes `p.filament = f.id`. Custom therefore uses the same button, pressed state, and selection watch as a preset.

## 3. Layout and fields

Keep the filament buttons and selected material help in the first Material field. Put the source, chart, solid filament notice and material fields in one disclosure after the selected material help. The disclosure starts closed. Do not use the Plasticity switch in a chart or field condition.

```vue
<template>
  <div class="field">
    <span class="label">Filament</span>
    <div class="chips" role="group" aria-label="Filament">
      <button
        v-for="f in FILAMENT_BUTTONS"
        :key="f.id"
        :aria-pressed="p.filament === f.id"
        @click="p.filament = f.id"
      >
        <span class="spool" :style="{ background: f.color }" />{{ f.id }}
      </button>
    </div>
    <p class="help">{{ selected?.note }}</p>

    <details class="material-fields">
      <summary>Material values</summary>
      <p class="help">Preset source: {{ selected?.source }}</p>
      <LineChart class="material-chart" v-bind="chart" />
      <p class="help">
        Solid filament model. Infill is not included. The plastic branch is used only when the
        Plasticity switch in the Solve step is on.
      </p>
      <div class="material-grid">
        <label v-for="field in MATERIAL_FIELDS" :key="field.key">
          <span>{{ field.label }}</span>
          <input
            :value="p.material[field.key]"
            type="number"
            required
            :min="field.min"
            :max="field.max"
            step="any"
            @change="changeMaterial(field.key, $event)"
          />
        </label>
      </div>
      <p class="help">
        The yield and hardening values apply when Plasticity is on. The other values always apply.
      </p>
    </details>
  </div>
</template>
```

The Infill slider is below the filament note and above the disclosure. The disclosure has an eighth field, "Infill strength exponent" `n` (default 1.89, from 0.1 to 5), and a ninth field, "Infill stiffness exponent" `m` (default 1.37, from 0.1 to 5). The infill modulus is `E * r^m`. Below the disclosure, also when it is closed, the line "Infill is weaker than solid walls **Fx**" shows `F = 1 / min(1, 1.32 * r^n)`. This line is not shown when the shown factor is 1x (about 86 % infill and more with the default `n`). Keep print direction and walls unchanged below this field. Use native `details` and `summary`. With no `open` attribute, all disclosure content starts closed each time the component mounts. The disclosure does not need store state.

### 3.1 Input limits

Validate at the input before a store edit. All inputs are required and finite. The ranges are inclusive unless the table shows otherwise.

| Key          | Visible label           | Allowed range  | Step |
| ------------ | ----------------------- | -------------- | ---- |
| `E`          | Elastic modulus (MPa)   | `[1, 100000]`  | Any  |
| `nu`         | Poisson ratio           | `[0, 0.5)`     | Any  |
| `density`    | Density (kg/m³)         | `[1, 25000]`   | Any  |
| `yield`      | Yield stress (MPa)      | `[0.1, 10000]` | Any  |
| `hardening`  | Hardening modulus (MPa) | `[0, 100000]`  | Any  |
| `strengthXY` | In-plane strength (MPa) | `[0.1, 10000]` | Any  |
| `strengthZ`  | Layer strength (MPa)    | `[0.1, 10000]` | Any  |

Define `MATERIAL_FIELDS` with `as const`, but give its `key` entries the `MaterialKey` type so that template indexing remains checked. Zero hardening is valid. It gives a horizontal plastic branch. A Poisson ratio of exactly 0.5 is not valid because the elastic law needs a finite bulk modulus.

Native `min`, `max`, and `required` handle all limits except the open upper limit of `nu`. Use `setCustomValidity` for that limit. Restore the displayed active value after an invalid edit. Do not change Custom, the selection, the chart, or the result for an invalid edit.

```ts
function changeMaterial(key: MaterialKey, event: Event) {
  const input = event.target as HTMLInputElement
  const value = input.valueAsNumber
  input.setCustomValidity(
    key === 'nu' && Number.isFinite(value) && value >= 0.5
      ? 'Poisson ratio must be less than 0.5.'
      : '',
  )
  if (!Number.isFinite(value) || !input.reportValidity()) {
    input.value = String(p.material[key])
    input.setCustomValidity('')
    return
  }
  p.editMaterial(key, value)
}
```

### 3.2 CSS

Use the existing color variables and number-input styles. Let the seven chips wrap. Use two columns for fields when space permits and one column in a narrow panel.

```css
.material-chart {
  width: 100%;
  margin-top: 6px;
}
.material-fields {
  border-top: 1px solid var(--soft);
  padding-top: 10px;
}
.material-fields summary {
  cursor: pointer;
  font-size: 14px;
  font-weight: 600;
}
.material-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
  gap: 10px;
  padding-top: 12px;
}
.material-grid label {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  color: var(--muted);
  font-size: 13px;
}
.material-fields .help {
  margin-top: 10px;
}
```

## 4. Material chart data

Add `src/material-chart.ts` for the pure curve and range calculations. Keep these calculations outside the Vue component so that tests do not need a canvas or a viewer.

### 4.1 Model

Let `E` be the elastic modulus, `σy` the yield stress, `H` the hardening modulus, and `ε` the uniaxial strain. Use the post-yield tangent

`Et = E H / (E + H)`.

Use the yield strain

`εy = σy / E`.

The solid model stress is

| Strain         | Model stress           |
| -------------- | ---------------------- |
| `0 <= ε <= εy` | `σ = E ε`              |
| `ε > εy`       | `σ = σy + Et (ε - εy)` |

The linear-only comparison is `σ = E ε` for the full strain range. Draw this comparison as a dashed line. Draw the model as a solid line through the origin, the yield point, and the endpoint. Draw the plastic branch for every material and every switch state. `H = 0` gives `Et = 0`, so the model stays at `σy` after yield.

Draw these fixed items:

| Item               | Form                                   | Label                         |
| ------------------ | -------------------------------------- | ----------------------------- |
| In-plane strength  | Dashed horizontal line at `strengthXY` | `Strength XY`                 |
| Layer strength     | Dashed horizontal line at `strengthZ`  | `Strength Z`                  |
| Yield              | Point at `(εy, σy)`                    | `Yield`                       |
| Solid model        | Solid polyline                         | `Solver model`                |
| Elastic comparison | Dashed polyline                        | `Linear only, Plasticity off` |

Do not multiply a modulus, a yield stress, or a strength by the infill scale. Do not subtract the core modulus for a wall. The chart title and help state that these are solid filament values.

### 4.2 Exact strain-range rule

Let `S = max(strengthXY, strengthZ)`. Find `εS`, the strain at which the model first reaches `S`.

| Condition            | `εS`                                                        |
| -------------------- | ----------------------------------------------------------- |
| `σy >= S`            | `S / E`, on the elastic branch at or before yield           |
| `σy < S` and `H > 0` | `εy + (S - σy) / Et`                                        |
| `σy < S` and `H = 0` | No intersection exists. Use `εy` only as the range fallback |

For the first two cases, set the target endpoint to

`εtarget = 1.5 max(εy, εS)`.

The maximum keeps the yield marker in range when the model reaches both strengths before yield. In the no-intersection case, use `εtarget = 1.5 εy`. Do not invent a strength intersection and do not divide by zero. The strength lines remain visible above the horizontal model curve.

Convert `εtarget` to percent and pass `chartTicks(0, 100 εtarget)` to the shared chart. The chart domain ends at the last tick, so the final range can be greater than 1.5 times the reference strain but not smaller. Use that rounded endpoint for the polylines.

The stress axis starts at zero. Its data maximum is the greatest of `S`, `σy`, and the model stress at the strain endpoint. Do not include the linear-only stress at the endpoint in this maximum. That line can be much larger and would compress the strength lines and the model curve. Clip the linear-only polyline at the top of the plot.

```ts
import { chartTicks } from '@/components/LineChart.vue'
import type { MaterialValues } from '@/stores/project'

export function materialCurves(m: MaterialValues) {
  const yieldStrain = m.yield / m.E
  const tangent = (m.E * m.hardening) / (m.E + m.hardening)
  const highestStrength = Math.max(m.strengthXY, m.strengthZ)
  let strengthStrain = yieldStrain
  if (m.yield >= highestStrength) strengthStrain = highestStrength / m.E
  else if (m.hardening > 0) strengthStrain = yieldStrain + (highestStrength - m.yield) / tangent

  const target = 1.5 * Math.max(yieldStrain, strengthStrain)
  const xTicks = chartTicks(0, 100 * target)
  const endStrain = xTicks[xTicks.length - 1]! / 100
  const stress = (strain: number) =>
    strain <= yieldStrain ? m.E * strain : m.yield + tangent * (strain - yieldStrain)
  const x = (strain: number) => 100 * strain

  return {
    target,
    strengthStrain,
    reachesStrength: m.yield >= highestStrength || m.hardening > 0,
    xTicks,
    yTicks: chartTicks(0, Math.max(highestStrength, m.yield, stress(endStrain))),
    model: [
      { x: 0, y: 0 },
      { x: x(yieldStrain), y: m.yield },
      { x: x(endStrain), y: stress(endStrain) },
    ],
    linear: [
      { x: 0, y: 0 },
      { x: x(endStrain), y: m.E * endStrain },
    ],
    yieldPoint: { x: x(yieldStrain), y: m.yield },
  }
}
```

Use axis titles `Strain (%)` and `Stress (MPa)`. Format tick labels with the existing `fmt` helper. Put `Strength XY` at the left inside edge and `Strength Z` at the right inside edge so that equal strength values still have two readable labels. Use a title on the yield marker with its strain percent and stress. Add a small line-style legend for the two series.

The SVG has `role="img"`. Include `ariaLabel` in the computed chart props. Its text includes the active filament name, elastic modulus, yield stress, and both strengths. The visible fields give the other values. The chart does not capture pointer, keyboard, or touch input.

## 5. Shared `LineChart.vue`

### 5.1 Interface

Move the SVG sizing, scales, ticks, grid lines, polylines, reference lines, markers, and labels into `src/components/LineChart.vue`. Use no chart dependency.

```ts
export interface ChartPoint {
  x: number
  y: number
  title?: string
}
export interface ChartSeries {
  label?: string
  color: string
  dash?: string
  points: ChartPoint[]
}
export interface ChartReference {
  value: number
  label: string
  color: string
  align?: 'start' | 'end'
}
export interface ChartMarker extends ChartPoint {
  label?: string
  radius?: number
  hollow?: boolean
  attributes?: Record<string, string | undefined>
}
export interface ChartAxis {
  min: number
  max: number
  ticks: number[]
  title: string
  scale?: 'linear' | 'log'
  format: (value: number) => string
}
```

The component props are `x`, `y`, `series`, optional `horizontalLines`, optional `markers`, optional `height`, and `ariaLabel`. Default both optional arrays to empty arrays. The height default is 160. The component owns its `ResizeObserver`, with the current 360 px fallback width. Disconnect the observer on unmount.

Use these existing margins for both charts:

| Margin | Value |
| ------ | ----: |
| Left   |    58 |
| Right  |    10 |
| Top    |     8 |
| Bottom |    38 |

Use linear interpolation for `linear` and base-10 logarithmic interpolation for `log`. Keep the current half-width position for a one-value logarithmic domain. Draw y grid lines before x grid lines, then tick labels, series, reference lines, markers, and labels. Use a local `clipPath` for series only. Keep markers outside this clip group so that their radius remains visible at an axis limit.

A series renders one `polyline` with `fill="none"` and `stroke-width="1.5"`. `dash` maps to `stroke-dasharray`. A horizontal reference uses `stroke-dasharray="3 3"`. A marker renders a circle, an optional `title`, and an optional label. Apply `attributes` with `v-bind`, which lets a caller keep domain-specific test attributes without adding them to the chart API.

```vue
<polyline
  :points="pointsOf(series)"
  fill="none"
  :stroke="series.color"
  :stroke-dasharray="series.dash"
  stroke-width="1.5"
/>
<circle
  v-for="marker in markers"
  :key="`${marker.x}:${marker.y}:${marker.label}`"
  v-bind="marker.attributes"
  :cx="sx(marker.x)"
  :cy="sy(marker.y)"
  :r="marker.radius ?? 3"
  :fill="marker.hollow ? 'var(--panel)' : 'var(--ink)'"
  stroke="var(--ink)"
  stroke-width="1.5"
>
  <title v-if="marker.title">{{ marker.title }}</title>
</circle>
```

Give `text` the current 9 px size and `var(--muted)` fill. Render a line-style key below the SVG only when a series has a label. The convergence series has no label, so no key appears there.

### 5.2 Convergence adapter

`ConvergenceChart.vue` keeps its public prop, summary, verdict, hidden table, and outer `.convergence` content. It converts entries to the shared props:

| Shared feature  | Convergence value                                                      |
| --------------- | ---------------------------------------------------------------------- |
| X axis          | First and last node counts, log scale, `Nodes (log scale)`             |
| Y axis          | Zero to the last rounded stress tick, `Stress at the weak point (MPa)` |
| Series          | One solid `var(--ink)` polyline with no label                          |
| Markers         | Radius 3, or 4 for the last entry                                      |
| Moved marker    | Hollow, with `attributes: { 'data-moved': 'true' }`                    |
| Marker title    | Nodes, stress, and safety factor in the current format                 |
| Reference lines | None                                                                   |

Move `niceStep`, `chartTicks`, and `logTicks` to `LineChart.vue`. Re-export `chartTicks` and `logTicks` from `ConvergenceChart.vue` so that its current spec imports stay valid. Keep `convergenceVerdict` in `ConvergenceChart.vue`.

The existing `src/components/ConvergenceChart.spec.ts` must pass without an expectation change. In particular, preserve the 160 px viewBox height, exact marker coordinates, tick grid lines, text, titles, `data-moved`, summary, verdict, and hidden table. A small wrapper element is permitted if the visible layout and the spec stay unchanged.

### 5.3 Material adapter

`MaterialStep.vue` computes the shared props from `p.material` through `materialCurves`. It adds two horizontal references and one yield marker. It labels the two series for the line-style key.

| Shared feature     | Material value                                       |
| ------------------ | ---------------------------------------------------- |
| X axis             | Linear percent strain, rounded ticks from section 4  |
| Y axis             | Linear stress from zero to the rounded model maximum |
| Model series       | Solid `var(--ink)`                                   |
| Linear-only series | `var(--muted)`, `dash: '6 4'`                        |
| Strength XY        | `var(--fail)`, left label                            |
| Strength Z         | `var(--warn)`, right label                           |
| Yield marker       | Radius 4, `Yield` label and numeric title            |

## 6. Result effects and persistence

A filament change resets the active values from the preset or the Custom cache. A valid material field edit applies the Custom rules in section 2. Both keep the result, the convergence study, the buckling result and the volume mesh. They do not cancel a running solve or buckling check. The next "Run simulation" uses the active values.

| Action                                                             | Result and study                            | Volume mesh | Confirmation dialog   |
| ------------------------------------------------------------------ | ------------------------------------------- | ----------- | --------------------- |
| Pick a preset or Custom                                            | Keep                                        | Keep        | None                  |
| Valid edit of any of the seven fields                              | Keep                                        | Keep        | None                  |
| Invalid field edit                                                 | Keep                                        | Keep        | None                  |
| Change print direction                                             | Recalculate safety on the displayed result  | Keep        | None                  |
| Leave Solve or Results for an earlier step with a started study    | Keep result, clear study after confirmation | Keep        | Existing study dialog |
| Leave Solve or Results for an earlier step without a started study | Keep result, clear study                    | Keep        | None                  |
| Move between Solve and Results                                     | Keep                                        | Keep        | None                  |

Do not call `confirmStudyDelete` from `editMaterial` or from the filament watch. Do not add a result-clearing action that duplicates `clearResultAndStudy`. The next solve sends the active values and uses the kept mesh.

The app keeps these settings in the Pinia store. The autosave of the current study and the `.fea` file save and restore them with the study. Store active and Custom values in that same store and add no other storage key, database record, or storage migration. Selecting presets and Custom restores their in-memory values as section 2 describes.

## 7. Tests

Use the existing Vitest, Vue `createApp`, and Pinia patterns. Add no test dependency.

| Spec                                        | Cases                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/material-chart.spec.ts`                | Check `εy` and `Et`. Check elastic and plastic stress on both sides of yield. Check the exact positive-hardening intersection formula. Check `σy >= S` includes the yield marker in range. Check `H = 0` below strength has no intersection, a horizontal branch, and a range of 1.5 times yield strain before tick rounding. Check percent conversion and rounded endpoints. Check that input infill is absent and that strengths are not scaled                                                                          |
| `src/components/LineChart.spec.ts`          | Mount with a mocked `ResizeObserver`. Check linear and log coordinates, the one-value log domain, grid and tick count, line dashes, horizontal labels, marker title and attributes, series key, accessible label, and observer disconnect. Check that the linear-only line is clipped without clipping markers                                                                                                                                                                                                             |
| `src/components/ConvergenceChart.spec.ts`   | Keep the current file and expectations. It must pass unchanged after the refactor                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `src/stores/project.spec.ts`                | Check preset reset of all seven fields. Check first edit copies every preset value into Custom and changes one value. Check later Custom edits do not copy again. Check a preset round trip retains Custom until an edit from that preset replaces the cache. Check solve input `[E, nu, density × 1e-12, yield, hardening]` and self-weight use active Custom values. Check every field keeps the result, study, and buckling with no `askConfirm`, while the mesh stays. Check print direction still recalculates safety |
| `src/components/steps/MaterialStep.spec.ts` | Stub the existing viewer and `LineChart` where geometry is not under test. Check seven filament buttons and Custom pressed state. Check that the source, chart and solid filament notice are in the disclosure. Check that the disclosure starts closed. Check all seven labels, units, ranges, and the Plasticity hint. Check valid edits call `editMaterial`. Check `nu = 0.5`, blank input, and out-of-range input restore the old value and do not call the action. Check preset selection restores fields             |
| Existing full suite                         | Check that strength edits keep the displayed result. Keep the `goTo` dialog tests and all other solve tests                                                                                                                                                                                                                                                                                                                                                                                                                |

For the chart helper, include one table-driven strength case for `strengthXY > strengthZ`, one for `strengthZ > strengthXY`, and one for equal strengths. Assert `1.5 max(εy, εS)` before tick rounding, not only the presence of SVG elements.

Do a manual browser check after the unit tests.

| View                                     | Check                                                                                                                                          |
| ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| Material step, disclosure closed         | The buttons, selected note, Infill slider, disclosure summary and infill factor line are visible. The source, chart and fields are not visible |
| Material step, disclosure open           | The source, full chart, line key, strength labels, yield label, solid filament hint and all nine fields are visible                            |
| PLA preset                               | The model has the initial slope 2900 MPa, yields at 45 MPa, and continues with slope `2900 × 20 / 2920` MPa                                    |
| Custom with `H = 0` below both strengths | The model is horizontal after yield and does not cross either strength line                                                                    |
| Custom with yield above both strengths   | Both strength lines and the yield marker are in the plot                                                                                       |
| 430 px sidebar and narrow mobile panel   | No horizontal chart or field overflow occurs. All disclosure controls remain available by keyboard                                             |
| Solve step with Plasticity off and on    | The Material chart does not change. Only the hint explains when the solver uses the plastic branch                                             |
| Convergence dialog                       | The chart, marker sizes, text, summary, verdict, and hidden table have no visible change                                                       |

## 8. Implementation waves

Each wave ends with its listed tests. The store work and the shared chart work are independent. Do not change the convergence spec to make a refactor pass.

| Wave                    | Files                                                                                                                                                | Result and checks                                                                                                                                      | Needs                                              |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------- |
| 1. Material state       | `src/stores/project.ts`, `src/stores/project.spec.ts`                                                                                                | Add active values, Custom cache, field edits, solve wiring, and result effects. Run the store spec                                                     | None                                               |
| 2. Shared SVG chart     | `src/components/LineChart.vue`, `src/components/LineChart.spec.ts`, `src/components/ConvergenceChart.vue`, `src/components/ConvergenceChart.spec.ts` | Extract the chart with no visible convergence change. Run the LineChart spec and the unchanged convergence spec                                        | None                                               |
| 3. Material curve model | `src/material-chart.ts`, `src/material-chart.spec.ts`                                                                                                | Add and test curve, intersection, fallback, range, percent, and clipping inputs                                                                        | Wave 1 for the value type, wave 2 for tick helpers |
| 4. Material step        | `src/components/steps/MaterialStep.vue`, `src/components/steps/MaterialStep.spec.ts`                                                                 | Add the chart, disclosure, validation, Custom button, and styles. Run the MaterialStep, store, LineChart, and convergence specs                        | Waves 1 to 3                                       |
| 5. Full verification    | All files changed by waves 1 to 4                                                                                                                    | Run `node_modules/.bin/oxfmt` on changed Vue, TypeScript, and Markdown files, then `pnpm typecheck` and `pnpm test`. Do the manual checks in section 7 | Wave 4                                             |
