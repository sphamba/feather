# UI layout plan

Status: Done

## 1. Scope

Use one Vue tree for the desktop sidebar and the mobile drawer. CSS changes the layout at 960 px. Do not render two step panels or two timelines.

The desktop has a 430 px sidebar and a 3D view that fills the remaining width. Both have a height of 100dvh. There is no app-wide header. The mobile 3D view also has a height of 100dvh. Its drawer has a closed height of 88 px and an open height of 85dvh.

Use `STEPS`, `step`, `canGo`, `goTo`, `summaries`, `pick`, `canSolve`, `runSolve`, `stopSolve`, `stopBuckling`, `solve`, and `bucklingCheck` from the project store. Keep the colors in `src/styles.css`. Do not add a color variable or a dependency.

The current `ResultsStep.vue` has no pick-mode control. This plan uses the `result-pick-mode` window event as the small layout contract for that later control. The event has a boolean `detail`. Actual result point selection still needs its own `ViewPort` callback. This plan does not add result probing or change result calculations.

## 2. Components and file changes

| File                                    | Change                         | Responsibility                                                                                                                                                                                      |
| --------------------------------------- | ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/App.vue`                           | Change                         | Own the shell, logo, drawer state, pointer gestures, focus, backdrop, and pick-mode collapse                                                                                                        |
| `src/components/StepIcon.vue`           | Add                            | Render one of the five inline SVG icons                                                                                                                                                             |
| `src/components/StepTimeline.vue`       | Change                         | Render only the horizontal five-step navigation                                                                                                                                                     |
| `src/components/StepSection.vue`        | Add                            | Render the numbered title, help, status, current step panel, and sticky actions                                                                                                                     |
| `src/components/StepActions.vue`        | Add                            | Render Back, Next, Run simulation, Stop, progress, or Done picking. In step 2, show the number of failed checks next to a disabled Next                                                             |
| `src/components/ViewPort.vue`           | Change                         | Apply `--viewer-bottom-inset` to the canvas and viewer overlays. Show the support and load labels with leader lines                                                                                 |
| `src/viewer/viewer.ts`                  | Change                         | Refit with the current camera rotation after a canvas resize                                                                                                                                        |
| `src/components/steps/SolveStep.vue`    | Change                         | Remove the run, stop, and active solve-progress controls that move to `StepActions`                                                                                                                 |
| `src/components/steps/ResultsStep.vue`  | Change when pick mode is added | Send `result-pick-mode` when its pick mode changes, and accept the same event to leave pick mode                                                                                                    |
| `src/components/steps/SupportsStep.vue` | Change                         | Show the support and load lists, the total, the weight switch and the checks. A list item opens the pick dialog and turns the camera to its target. Hover on a list item or on its label marks both |
| `src/stores/project.ts`                 | Change                         | Remove the unused popover data and its private helpers                                                                                                                                              |
| `src/styles.css`                        | No change                      | Continue to supply the shared palette and control styles                                                                                                                                            |

Remove `details`, `printSummary`, and the store-level `loadText` from `project.ts`. They only serve the old popover. Also remove `details` from the store return value. Keep `summaries` because the title status uses it. The separate `loadText` in `ViewPort.vue` stays.

Remove `PREVIEW`, `summary`, `pop`, `showPop`, the popover `<dl>`, popover events, and popover CSS from `StepTimeline.vue`. Move `PANELS` and `HELP` to `StepSection.vue`.

## 3. Action rules

| Current step              | Full sticky bar                                          | Closed mobile peek                                        |
| ------------------------- | -------------------------------------------------------- | --------------------------------------------------------- |
| Part                      | Back to studies (left) and Next (right)                  | Back to studies and Next                                  |
| Material and print        | Back and Next                                            | Back and Next                                             |
| Supports and loads        | Back and Next                                            | Back and Next                                             |
| Solve, idle               | Back and Run simulation (right)                          | Back and Run simulation                                   |
| Solve, running            | Back, Stop, Run simulation disabled, stage, and progress | Run simulation disabled, Stop, and a compact progress bar |
| Results                   | Back and Back to studies (right)                         | Back and Back to studies                                  |
| Support or result picking | Keep the desktop bar unchanged                           | Replace the other actions with Done picking               |

`Next` uses `canGo(step + 1)`. `Back` uses `goTo(step - 1)`, including the existing confirmation in `goTo`. `Run simulation` keeps the current disabled rule. During buckling, `StepActions` shows buckling progress and calls `stopBuckling`. Otherwise it shows solve progress and calls `stopSolve`. `Back to studies` shows the start page, as the brand does. The stage and the progress bar are on the full lines below the buttons.

## 4. Step icons

Each complete icon below has the same 24 x 24 viewBox, no fill, a 1.75 stroke, round caps, and round joins. The small-size check uses a rendered width and height of 20 px.

### 4.1 Part

```svg
<svg width="24" height="24" viewBox="0 0 24 24" fill="none"
  stroke="currentColor" stroke-width="1.75" stroke-linecap="round"
  stroke-linejoin="round" aria-hidden="true">
  <path d="M12 2l8 4.5v10L12 21l-8-4.5v-10Z"/>
  <path d="M4 6.5l8 4.5 8-4.5M12 11V2M12 11v10"/>
</svg>
```

The outer cube and its three faces remain clear at 20 px.

### 4.2 Material and print

```svg
<svg width="24" height="24" viewBox="0 0 24 24" fill="none"
  stroke="currentColor" stroke-width="1.75" stroke-linecap="round"
  stroke-linejoin="round" aria-hidden="true">
  <path d="M6 4h12v3H6zM6 17h12v3H6zM8 7h8v10H8z"/>
  <path d="M9 10h6M9 13h6"/>
</svg>
```

The two wide flanges and two inner lines read as a filament spool at 20 px.

### 4.3 Supports and loads

```svg
<svg width="24" height="24" viewBox="0 0 24 24" fill="none"
  stroke="currentColor" stroke-width="1.75" stroke-linecap="round"
  stroke-linejoin="round" aria-hidden="true">
  <path d="M5 3v18M5 9h14M2 7l3-4M2 13l3-4M2 19l3-4"/>
  <path d="M18 2v5m-3-3 3 3 3-3"/>
</svg>
```

The hatched vertical support and large force arrow remain separate at 20 px.

### 4.4 Solve

```svg
<svg width="24" height="24" viewBox="0 0 24 24" fill="none"
  stroke="currentColor" stroke-width="1.75" stroke-linecap="round"
  stroke-linejoin="round" aria-hidden="true">
  <path d="M12 3l9 15H3Z"/>
  <path d="M12 3v15M3 18l9-7 9 7M7.5 10.5h9"/>
</svg>
```

The large triangle and three internal edges read as a simple mesh at 20 px.

### 4.5 Results

```svg
<svg width="24" height="24" viewBox="0 0 24 24" fill="none"
  stroke="currentColor" stroke-width="1.75" stroke-linecap="round"
  stroke-linejoin="round" aria-hidden="true">
  <path d="M4 18a8 8 0 0 1 2.7-6.1M9.3 10.8a8 8 0 0 1 5.4 0M17.3 11.9a8 8 0 0 1 2.7 6.1"/>
  <path d="M4 21h16M12 18l4-6"/>
</svg>
```

The three arc bands and needle read as a result gauge at 20 px.

### 4.6 `StepIcon.vue`

Use the same paths in one component. The numeric prop matches the indexes in `STEPS`.

```vue
<script setup lang="ts">
type StepId = 0 | 1 | 2 | 3 | 4

const props = defineProps<{ step: StepId }>()

const paths: Record<StepId, string[]> = {
  0: ['M12 2l8 4.5v10L12 21l-8-4.5v-10Z', 'M4 6.5l8 4.5 8-4.5M12 11V2M12 11v10'],
  1: ['M6 4h12v3H6zM6 17h12v3H6zM8 7h8v10H8z', 'M9 10h6M9 13h6'],
  2: ['M5 3v18M5 9h14M2 7l3-4M2 13l3-4M2 19l3-4', 'M18 2v5m-3-3 3 3 3-3'],
  3: ['M12 3l9 15H3Z', 'M12 3v15M3 18l9-7 9 7M7.5 10.5h9'],
  4: [
    'M4 18a8 8 0 0 1 2.7-6.1M9.3 10.8a8 8 0 0 1 5.4 0M17.3 11.9a8 8 0 0 1 2.7 6.1',
    'M4 21h16M12 18l4-6',
  ],
}
</script>

<template>
  <svg
    width="24"
    height="24"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.75"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path v-for="d in paths[props.step]" :key="d" :d="d" />
  </svg>
</template>
```

In templates with a numeric loop index, use `<StepIcon :step="i as 0 | 1 | 2 | 3 | 4" />`.

## 5. Horizontal timeline

Keep this `stepState` function unchanged. `busy` means only a running static solve. Put `aria-current="step"` on the current button, not on the list item.

```vue
<script setup lang="ts">
import { STEPS, useProjectStore } from '@/stores/project'
import StepIcon from './StepIcon.vue'

const p = useProjectStore()
const SHORT = ['Part', 'Material', 'Loads', 'Solve', 'Results']
const STATE_TEXT = { done: 'Done', failed: 'Failed', 'not-done': 'Not done' }
type StepState = keyof typeof STATE_TEXT

function stepState(i: number): StepState {
  if (i < 2) return i < p.step ? 'done' : 'not-done'
  if (i === 2) {
    if (p.canGo(3)) return 'done'
    const [, , rigid, fixedFace, ...items] = p.supportChecks
    if (
      (p.supports.length > 0 && rigid?.ok === false) ||
      fixedFace?.ok === false ||
      items.some((check) => !check.ok)
    )
      return 'failed'
  }
  if (i === 3) {
    if (p.meshing || p.solve.running) return 'not-done'
    if (p.solve.error) return 'failed'
    return p.result ? 'done' : 'not-done'
  }
  if (i === 4) {
    if (p.solve.error || p.outdated) return 'failed'
    return p.result ? 'done' : 'not-done'
  }
  return 'not-done'
}

function disabledReason(i: number) {
  if (p.canGo(i)) return undefined
  if (!p.part) return 'Import a part first.'
  if (i >= 3) {
    const failed = p.supportChecks.find((check) => !check.ok)
    if (failed) return failed.text
  }
  if (i >= 4 && !p.result) return 'Run a simulation first.'
  return 'This step is not available yet.'
}

function stateText(i: number) {
  return i === 3 && p.solve.running ? 'In progress' : STATE_TEXT[stepState(i)]
}
</script>

<template>
  <ol class="timeline" aria-label="Simulation progress">
    <li
      v-for="(name, i) in STEPS"
      :key="name"
      :class="[stepState(i), { current: i === p.step }]"
      :title="disabledReason(i)"
    >
      <button
        type="button"
        :disabled="!p.canGo(i)"
        :aria-current="i === p.step ? 'step' : undefined"
        :aria-label="`${name}, step ${i + 1} of ${STEPS.length}, ${stateText(i)}${disabledReason(i) ? `. ${disabledReason(i)}` : ''}`"
        @click="p.goTo(i)"
      >
        <span class="step-icon">
          <StepIcon :step="i as 0 | 1 | 2 | 3 | 4" />
          <span v-if="i === 3 && p.solve.running" class="badge spinner" aria-hidden="true" />
          <span v-else-if="stepState(i) === 'done'" class="badge done" aria-hidden="true">✓</span>
          <span v-else-if="stepState(i) === 'failed'" class="badge failed" aria-hidden="true"
            >×</span
          >
        </span>
        <span class="short-label">{{ SHORT[i] }}</span>
      </button>
    </li>
  </ol>
</template>

<style scoped>
.timeline {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  list-style: none;
  margin: 0;
  padding: 12px 18px 16px;
}
li {
  position: relative;
  min-width: 0;
}
li:not(:last-child)::after {
  content: '';
  position: absolute;
  z-index: 0;
  top: 31px;
  left: calc(50% + 23px);
  width: calc(100% - 46px);
  height: 2px;
  background: var(--line);
}
li.done:not(:last-child)::after {
  background: var(--safe);
}
li.failed:not(:last-child)::after {
  background: var(--fail);
}
button {
  position: relative;
  z-index: 1;
  display: grid;
  justify-items: center;
  gap: 6px;
  width: 100%;
  min-width: 0;
  padding: 0 2px;
  border: 0;
  background: transparent;
  color: var(--muted);
}
button:disabled {
  opacity: 1;
  cursor: not-allowed;
}
button:hover:enabled .short-label {
  color: var(--ink);
}
.step-icon {
  position: relative;
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  border: 1px solid var(--line);
  border-radius: 10px;
  background: var(--panel);
  color: var(--muted);
}
.step-icon > svg {
  display: block;
  width: 20px;
  height: 20px;
}
.current .step-icon {
  border-color: var(--filament);
  background: var(--filament);
  color: var(--panel);
  box-shadow: 0 0 0 3px var(--filament-tint);
}
.current .short-label {
  color: var(--filament);
  font-weight: 700;
}
.short-label {
  max-width: 100%;
  font-size: 12px;
  line-height: 16px;
  white-space: nowrap;
}
.badge {
  position: absolute;
  top: -5px;
  right: -5px;
  display: grid;
  place-items: center;
  width: 16px;
  height: 16px;
  border: 2px solid var(--panel);
  border-radius: 50%;
  color: var(--panel);
  font-size: 11px;
  font-weight: 800;
  line-height: 1;
}
.badge.done {
  background: var(--safe);
}
.badge.failed {
  background: var(--fail);
}
.spinner {
  background: var(--panel);
  border: 2px solid var(--filament);
  border-right-color: transparent;
  animation: spin 0.8s linear infinite;
}
@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}
@media (prefers-reduced-motion: reduce) {
  .spinner {
    animation: none;
  }
}
</style>
```

The `title` on the list item supplies the tooltip even when the disabled button does not receive pointer events. The accessible button name includes the same reason.

## 6. Title, step content, and sticky actions

### 6.1 `StepSection.vue`

The numbered title uses the full name in `STEPS`. The help strings are the existing strings. The current panel has a key so that the transition runs at each step change.

```vue
<script setup lang="ts">
import { computed } from 'vue'
import { STEPS, useProjectStore } from '@/stores/project'
import PartStep from './steps/PartStep.vue'
import MaterialStep from './steps/MaterialStep.vue'
import SupportsStep from './steps/SupportsStep.vue'
import SolveStep from './steps/SolveStep.vue'
import ResultsStep from './steps/ResultsStep.vue'
import StepActions from './StepActions.vue'

defineProps<{ picking: boolean }>()
const emit = defineEmits<{ donePicking: [] }>()
const p = useProjectStore()
const PANELS = [PartStep, MaterialStep, SupportsStep, SolveStep, ResultsStep]
const HELP = [
  'Import an STL file, check the size, and set the orientation in use.',
  'Filament and slicer settings. Interfaces between layers are weak.',
  'Click the part to add a support or a load. Shift + click adds more.',
  'Generate a volume mesh and run the analysis.',
  'Shows the loaded state and potential failure points.',
]
const status = computed(() => {
  if (p.step === 3 && (p.meshing || p.solve.running)) return p.summaries[3]
  if (p.step === 4 && p.outdated)
    return p.solve.running
      ? 'Outdated: a new simulation is in progress.'
      : 'Outdated: run the simulation again in the Solve step.'
  return ''
})
</script>

<template>
  <section class="step-section" aria-labelledby="step-title">
    <header class="step-heading">
      <h2 id="step-title">{{ p.step + 1 }}. {{ STEPS[p.step] }}</h2>
      <p class="lead">{{ HELP[p.step] }}</p>
      <p v-if="status" class="step-status" role="status">{{ status }}</p>
    </header>
    <div class="step-scroll">
      <Transition name="step">
        <div class="step-panel" :key="p.step">
          <component :is="PANELS[p.step]" />
        </div>
      </Transition>
    </div>
    <StepActions :picking="picking" @done-picking="emit('donePicking')" />
  </section>
</template>

<style scoped>
.step-section {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr) auto;
  min-height: 0;
}
.step-heading {
  padding: 0 24px 14px;
}
h2 {
  font-size: 20px;
  line-height: 26px;
}
.lead,
.step-status {
  margin-top: 4px;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.45;
}
.step-status {
  color: var(--ink);
  font-weight: 600;
}
.step-scroll {
  position: relative;
  min-height: 0;
  padding: 0 24px 24px;
  overflow-y: auto;
  overscroll-behavior: contain;
}
.step-enter-active,
.step-leave-active {
  transition: opacity 120ms ease-out;
}
.step-leave-active {
  position: absolute;
  inset: 0 24px auto;
  pointer-events: none;
}
.step-enter-from,
.step-leave-to {
  opacity: 0;
}
@media (prefers-reduced-motion: reduce) {
  .step-enter-active,
  .step-leave-active {
    transition: none;
  }
}
</style>
```

### 6.2 `StepActions.vue`

Move the active solve and buckling progress out of the last field in `SolveStep.vue`. Keep `solve.error` and `bucklingCheck.error` in `SolveStep.vue` as alerts. Keep mesh generation and mesh progress there too.

```vue
<script setup lang="ts">
import { computed } from 'vue'
import { useProjectStore } from '@/stores/project'

withDefaults(defineProps<{ picking?: boolean; peek?: boolean }>(), {
  picking: false,
  peek: false,
})
const emit = defineEmits<{ donePicking: [] }>()
const p = useProjectStore()
const running = computed(() => p.solve.running || p.bucklingCheck.running)
const active = computed(() => (p.bucklingCheck.running ? p.bucklingCheck : p.solve))
const percent = computed(() => Math.round(active.value.progress * 100))
const runDisabled = computed(
  () => !p.canSolve || p.meshing || p.solve.running || p.bucklingCheck.running,
)

function stop() {
  if (p.bucklingCheck.running) p.stopBuckling()
  else p.stopSolve()
}
</script>

<template>
  <div class="step-actions">
    <button v-if="picking" class="btn go done-picking" @click="emit('donePicking')">
      Done picking
    </button>
    <template v-else>
      <button v-if="p.step > 0 && !(peek && running)" class="btn ghost" @click="p.goTo(p.step - 1)">
        Back
      </button>
      <button
        v-if="p.step < 3"
        class="btn next"
        :disabled="!p.canGo(p.step + 1)"
        @click="p.goTo(p.step + 1)"
      >
        Next
      </button>
      <template v-else-if="p.step === 3">
        <button class="btn go" :disabled="runDisabled" @click="p.runSolve()">Run simulation</button>
        <button v-if="running" class="btn ghost" @click="stop">Stop</button>
        <p v-if="running" class="run-status">{{ active.stage }}, {{ percent }} %</p>
        <div
          v-if="running"
          class="run-progress"
          role="progressbar"
          :aria-valuenow="percent"
          aria-valuemin="0"
          aria-valuemax="100"
          :aria-label="p.bucklingCheck.running ? 'Buckling progress' : 'Solve progress'"
        >
          <i :style="{ width: `${percent}%` }" />
        </div>
      </template>
    </template>
  </div>
</template>

<style scoped>
.step-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  padding: 12px 24px calc(12px + env(safe-area-inset-bottom));
  border-top: 1px solid var(--line);
  background: var(--panel);
}
.next,
.done-picking {
  margin-left: auto;
}
.run-status {
  flex-basis: 100%;
  order: 3;
  color: var(--muted);
  font-size: 13px;
}
.run-progress {
  flex-basis: 100%;
  order: 4;
  height: 6px;
  overflow: hidden;
  border-radius: 99px;
  background: var(--soft);
}
.run-progress i {
  display: block;
  height: 100%;
  background: var(--filament);
}
@media (prefers-reduced-motion: no-preference) {
  .run-progress i {
    transition: width 240ms ease-out;
  }
}
</style>
```

In `ResultsStep.vue`, remove the old paragraph that starts with `Outdated:`. `StepSection` now owns that status line.

## 7. App layout and drawer

### 7.1 Template

Use the existing FEAther SVG and `h1` without changing their markup. The single `.brand` is a sibling of the drawer. On desktop it appears over the top of the sidebar. On mobile it floats over the 3D view. It has no background or border in either layout.

```vue
<template>
  <main class="shell">
    <ViewPort class="view" :inert="modal" />
    <div class="brand" :inert="modal">
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M4 20 C8 12 13 6 21 3 C19 11 13 17 6 19 Z" fill="#2747d8" />
        <path d="M4 20 L15 9" stroke="#fff" stroke-width="1.4" />
      </svg>
      <h1>FEAther</h1>
    </div>
    <div v-if="modal" class="backdrop" aria-hidden="true" @click="setOpen(false)" />
    <aside
      v-show="!sheet"
      id="step-drawer"
      ref="drawer"
      class="drawer"
      :class="{ open, dragging }"
      :style="dragOffset === null ? undefined : { transform: `translateY(${dragOffset}px)` }"
      :role="modal ? 'dialog' : undefined"
      :aria-modal="modal ? 'true' : undefined"
      aria-label="Simulation steps"
      @keydown="onDrawerKeydown"
    >
      <div class="peek">
        <button
          ref="handle"
          class="drawer-handle"
          type="button"
          :aria-expanded="mobile && open"
          aria-controls="drawer-content"
          :aria-label="open ? 'Close simulation steps' : 'Open simulation steps'"
          @click="toggleDrawer"
          @pointerdown="dragStart"
          @pointermove="dragMove"
          @pointerup="dragEnd"
          @pointercancel="dragCancel"
        >
          <span aria-hidden="true" />
        </button>
        <div class="peek-current">
          <StepIcon :step="p.step as 0 | 1 | 2 | 3 | 4" />
          <span>{{ p.step + 1 }}. {{ STEPS[p.step] }}</span>
        </div>
        <StepActions class="peek-actions" :picking="picking" peek @done-picking="finishPicking" />
      </div>
      <div id="drawer-content" class="drawer-content" :inert="mobile && !open">
        <nav aria-label="Steps"><StepTimeline /></nav>
        <StepSection :picking="mobile && picking" @done-picking="finishPicking" />
      </div>
    </aside>
  </main>
  <AppDialog />
</template>
```

The open drawer still shows the handle above the timeline. CSS hides `.peek-current` and `.peek-actions` while it is open, so the open drawer has only one title and one action bar. An open drawer during picking is not modal. The uncovered viewer stays interactive. Other open mobile drawers are modal.

### 7.2 Local state and interaction

Keep the drawer state in `App.vue`. Do not add a composable or store fields for it. `resultsPicking` is the only adapter state for the later Results pick control.

```vue
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import { STEPS, useProjectStore } from '@/stores/project'
import AppDialog from './components/AppDialog.vue'
import StepIcon from './components/StepIcon.vue'
import StepTimeline from './components/StepTimeline.vue'
import StepSection from './components/StepSection.vue'
import StepActions from './components/StepActions.vue'
import ViewPort from './components/ViewPort.vue'

const p = useProjectStore()
const media = window.matchMedia('(max-width: 959.98px)')
const mobile = ref(media.matches)
const open = ref(false)
const dragging = ref(false)
const dragOffset = ref<number | null>(null)
const resultsPicking = ref(false)
const picking = computed(() => p.step === 4 && resultsPicking.value)
const sheet = computed(() => mobile.value && p.pick !== null)
const modal = computed(() => mobile.value && open.value && !picking.value && !sheet.value)
const drawer = useTemplateRef<HTMLElement>('drawer')
const handle = useTemplateRef<HTMLButtonElement>('handle')

let suppressClick = false
let drag: {
  id: number
  startY: number
  lastY: number
  lastTime: number
  travel: number
  velocity: number
  moved: boolean
} | null = null

async function setOpen(value: boolean) {
  if (!mobile.value) return
  open.value = value
  dragOffset.value = null
  dragging.value = false
  await nextTick()
  handle.value?.focus()
}

function finishPicking() {
  resultsPicking.value = false
  window.dispatchEvent(new CustomEvent('result-pick-mode', { detail: false }))
  void setOpen(true)
}

function toggleDrawer() {
  if (suppressClick) {
    suppressClick = false
    return
  }
  void setOpen(!open.value)
}

function dragStart(event: PointerEvent) {
  if (!mobile.value || !event.isPrimary || event.button !== 0) return
  const height = drawer.value?.offsetHeight ?? 0
  drag = {
    id: event.pointerId,
    startY: event.clientY,
    lastY: event.clientY,
    lastTime: performance.now(),
    travel: Math.max(1, height - 88),
    velocity: 0,
    moved: false,
  }
  dragging.value = true
  dragOffset.value = open.value ? 0 : Math.max(1, height - 88)
  handle.value?.setPointerCapture(event.pointerId)
}

function dragMove(event: PointerEvent) {
  if (!drag || event.pointerId !== drag.id) return
  const now = performance.now()
  const elapsed = Math.max(1, now - drag.lastTime)
  const currentVelocity = (event.clientY - drag.lastY) / elapsed
  drag.velocity = currentVelocity
  drag.lastY = event.clientY
  drag.lastTime = now
  const delta = event.clientY - drag.startY
  drag.moved ||= Math.abs(delta) > 4
  const base = open.value ? 0 : drag.travel
  dragOffset.value = Math.min(drag.travel, Math.max(0, base + delta))
}

function dragEnd(event: PointerEvent) {
  if (!drag || event.pointerId !== drag.id) return
  const current = drag
  const now = performance.now()
  const elapsed = Math.max(1, now - current.lastTime)
  current.velocity = (event.clientY - current.lastY) / elapsed
  const delta = event.clientY - current.startY
  current.moved ||= Math.abs(delta) > 4
  const base = open.value ? 0 : current.travel
  const offset = Math.min(current.travel, Math.max(0, base + delta))
  const shouldOpen =
    current.velocity < -0.5 ? true : current.velocity > 0.5 ? false : offset < current.travel / 2
  suppressClick = current.moved
  setTimeout(() => (suppressClick = false), 0)
  if (handle.value?.hasPointerCapture(event.pointerId))
    handle.value.releasePointerCapture(event.pointerId)
  drag = null
  void setOpen(shouldOpen)
}

function dragCancel() {
  drag = null
  dragging.value = false
  dragOffset.value = null
}

function onResultPickMode(event: Event) {
  resultsPicking.value = (event as CustomEvent<boolean>).detail
}

function onMediaChange(event: MediaQueryListEvent) {
  mobile.value = event.matches
  open.value = false
  dragCancel()
}

function focusable() {
  if (!drawer.value) return []
  return Array.from(
    drawer.value.querySelectorAll<HTMLElement>(
      'button:not([disabled]), a[href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    ),
  ).filter((element) => element.getClientRects().length > 0 && !element.closest('[inert]'))
}

function onDrawerKeydown(event: KeyboardEvent) {
  if (!mobile.value || !open.value) return
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    void setOpen(false)
    return
  }
  if (picking.value || event.key !== 'Tab') return
  const items = focusable()
  const first = items[0]
  const last = items.at(-1)
  if (!first || !last) return
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault()
    first.focus()
  }
}

watch(picking, async (active) => {
  if (!active || !mobile.value) return
  open.value = false
  dragCancel()
  await nextTick()
  drawer.value?.querySelector<HTMLButtonElement>('.peek .done-picking')?.focus()
})
watch(
  () => p.step,
  (step) => {
    if (step !== 4) resultsPicking.value = false
  },
)

onMounted(() => {
  media.addEventListener('change', onMediaChange)
  window.addEventListener('result-pick-mode', onResultPickMode)
})
onBeforeUnmount(() => {
  media.removeEventListener('change', onMediaChange)
  window.removeEventListener('result-pick-mode', onResultPickMode)
})
</script>
```

The gesture uses a 50 percent distance threshold. It also uses 0.5 px per ms as the velocity threshold. Positive velocity closes and negative velocity opens. Pointer capture keeps the drag on the handle when the finger leaves it. `suppressClick` prevents the click after a drag from reversing the result. A handle tap or swipe only changes drawer position. It does not leave pick mode. Only Done picking leaves pick mode.

For the later Results pick control, apply the requested pick state and send this event:

```ts
window.dispatchEvent(new CustomEvent('result-pick-mode', { detail: true }))
```

Send `false` when the control leaves pick mode. Listen for the same event in `ResultsStep.vue` to accept Done picking from the peek. Update its local pick state without sending another event from that listener. This matches the existing window-event integration pattern in `ViewPort.vue` and `SupportsStep.vue`.

### 7.3 CSS

```vue
<style scoped>
.shell {
  --viewer-bottom-inset: 0px;
  position: relative;
  display: grid;
  grid-template-columns: 430px minmax(0, 1fr);
  height: 100dvh;
  overflow: hidden;
}
.view {
  grid-column: 2;
  min-width: 0;
  min-height: 0;
}
.brand {
  position: absolute;
  z-index: 4;
  top: 20px;
  left: 24px;
  display: flex;
  align-items: center;
  gap: 8px;
  pointer-events: none;
}
.brand svg {
  width: 24px;
  height: 24px;
}
h1 {
  font-size: 20px;
  font-weight: 800;
  letter-spacing: -0.02em;
}
.drawer {
  grid-column: 1;
  grid-row: 1;
  min-height: 0;
  padding-top: 72px;
  border-right: 1px solid var(--line);
  background: var(--panel);
}
.drawer-content {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  height: 100%;
  min-height: 0;
}
.peek {
  display: none;
}
.backdrop {
  display: none;
}
@media (max-width: 959.98px) {
  .shell {
    --viewer-bottom-inset: 88px;
    grid-template-columns: 1fr;
  }
  .view {
    grid-column: 1;
    height: 100dvh;
  }
  .brand {
    top: max(14px, env(safe-area-inset-top));
    left: 16px;
    text-shadow:
      0 1px 3px var(--panel),
      0 0 10px var(--panel);
  }
  .brand svg {
    filter: drop-shadow(0 1px 2px var(--panel));
  }
  .backdrop {
    position: fixed;
    z-index: 20;
    inset: 0;
    display: block;
    background: rgb(24 33 43 / 45%);
  }
  .drawer {
    position: fixed;
    z-index: 30;
    right: 0;
    bottom: 0;
    left: 0;
    height: 85dvh;
    padding-top: 0;
    overflow: hidden;
    border: 0;
    border-radius: 16px 16px 0 0;
    box-shadow: 0 -12px 30px rgb(24 33 43 / 18%);
    transform: translateY(calc(100% - 88px));
    transition: transform 240ms ease-out;
  }
  .drawer.open {
    transform: translateY(0);
  }
  .drawer.dragging {
    transition: none;
  }
  .peek {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    grid-template-rows: 44px 44px;
    align-items: center;
    height: 88px;
    padding: 0 12px;
  }
  .drawer-handle {
    grid-column: 1 / -1;
    justify-self: center;
    width: 72px;
    height: 44px;
    padding: 0;
    border: 0;
    background: transparent;
    touch-action: none;
  }
  .drawer-handle span {
    display: block;
    width: 36px;
    height: 4px;
    margin: auto;
    border-radius: 99px;
    background: var(--line);
  }
  .peek-current {
    display: flex;
    align-items: center;
    min-width: 0;
    gap: 8px;
    font-size: 14px;
    font-weight: 700;
  }
  .peek-current svg {
    flex: none;
    width: 20px;
    height: 20px;
    color: var(--filament);
  }
  .peek-current span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .peek-actions {
    padding: 0;
    border: 0;
  }
  .peek-actions :deep(.run-status) {
    display: none;
  }
  .peek-actions :deep(.run-progress) {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    height: 3px;
    border-radius: 0;
  }
  .open .peek {
    grid-template-rows: 44px;
    height: 44px;
  }
  .open .peek-current,
  .open .peek-actions {
    display: none;
  }
  .drawer-content {
    height: calc(100% - 44px);
  }
}
@media (max-width: 959.98px) and (prefers-reduced-motion: reduce) {
  .drawer {
    transition: none;
  }
}
</style>
```

The scoped `:deep` rules are only for the progress elements inside `StepActions`. At exactly 960 px the desktop rules apply. The JavaScript media query and CSS media query use the same boundary.

## 8. Keep the camera fit above the peek

The `.view` section remains 100dvh high. Reduce only its canvas and screen-aligned drawing surfaces by `--viewer-bottom-inset`. This gives the camera the height of the visible area above the closed peek. On desktop the inset is zero.

In `ViewPort.vue`, change these existing rules:

```css
canvas,
.bbox {
  height: calc(100% - var(--viewer-bottom-inset, 0px));
}
.gizmo {
  bottom: calc(8px + var(--viewer-bottom-inset, 0px));
}
.legend {
  bottom: calc(16px + var(--viewer-bottom-inset, 0px));
}
@media (max-width: 959.98px) {
  .hint {
    top: 64px;
  }
}
```

Keep the existing `position`, `inset`, and width declarations. The more specific `height` on `canvas` and `.bbox` wins over the height in `inset: 0`. Put the `.bbox` height change in its own rule if needed for clarity. Also apply the inset to any later overlay that must stay above the peek.

A smaller canvas changes its aspect ratio. In the existing `ResizeObserver` in `Viewer`, refit after a real size change and preserve the current camera rotation:

```ts
this.observer = new ResizeObserver(([entry]) => {
  const { width, height } = entry!.contentRect
  const nextWidth = Math.max(1, Math.round(width * devicePixelRatio))
  const nextHeight = Math.max(1, Math.round(height * devicePixelRatio))
  const changed = canvas.width !== nextWidth || canvas.height !== nextHeight
  canvas.width = nextWidth
  canvas.height = nextHeight
  this.camera.aspect = canvas.width / canvas.height
  if (changed) this.fit(true)
  this.resize()
})
```

`fit(true)` is the existing private method. The `true` argument preserves rotation. The observer also handles the first layout after `setMesh`. No new viewer API is needed. Picking already uses the canvas bounding rectangle. Marker projection already uses its client width and height. The shorter canvas keeps drawing, picking, and markers aligned without a projection offset.

## 9. Accessibility and motion

| Area           | Required behavior                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| -------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Landmarks      | Keep one `main`. Use `aside` for desktop steps, `nav` with `aria-label="Steps"` for the timeline, and `section aria-label="3D view"` for the viewer                                                                                                                                                                                                                                                                                                                                                                          |
| Heading order  | Keep one `h1` for FEAther. Use the current numbered `h2`. Step controls keep their current heading structure                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Timeline       | Each step is a native button. Only the current reachable button has `aria-current="step"`. Unreachable steps are disabled and include a reason in the accessible name                                                                                                                                                                                                                                                                                                                                                        |
| Icon state     | SVG icons are decorative. The button name includes done, failed, not done, or in progress. The visible badge is `aria-hidden`                                                                                                                                                                                                                                                                                                                                                                                                |
| Drawer handle  | Keep it a button with a 44 px high target, `aria-expanded`, `aria-controls`, and a changing accessible name                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Drawer dialog  | While open on mobile outside picking, use `role="dialog"` and `aria-modal="true"`. Make the viewer and brand inert. Trap Tab and Shift+Tab inside the drawer. An open picking drawer has none of these modal behaviors.                                                                                                                                                                                                                                                                                                      |
| Pick sheet     | On mobile, the pick dialog of step 2 is a bottom sheet. The drawer is hidden while the sheet is open. The viewer is not inert and stays above the sheet                                                                                                                                                                                                                                                                                                                                                                      |
| View labels    | The support and load labels are buttons that open the pick dialog in step 2. In step 3 they are inert. They stay above the drawer peek and the pick sheet. Each label starts with the kind icon. The label of the hovered or open item is filled with its color                                                                                                                                                                                                                                                              |
| Status chip    | On mobile in step 2, a button above the drawer peek shows the check status. It opens the drawer and scrolls to the checks. The Next reason link does the same. The chip is hidden while the drawer or the pick sheet is open                                                                                                                                                                                                                                                                                                 |
| Closed drawer  | Make `.drawer-content` inert. The handle and peek actions remain available                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Focus          | After open or close, focus the handle. After automatic pick collapse, focus Done picking. Backdrop close and Escape use the same close function                                                                                                                                                                                                                                                                                                                                                                              |
| Keyboard       | Escape closes the open drawer and stops propagation so that the pick dialog stays open. Existing step controls still support Enter and Space. Do not add letter-key shortcuts                                                                                                                                                                                                                                                                                                                                                |
| Progress       | Keep `role="progressbar"`, the numeric ARIA values, and the specific accessible label. Status text uses `role="status"`                                                                                                                                                                                                                                                                                                                                                                                                      |
| Drawer motion  | Use 240 ms ease-out for transform. Do not animate height, width, or box-shadow                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Step motion    | Use opacity only, with 120 ms ease-out for enter and leave                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| View motion    | A turn button of the Part step turns the part to the new orientation in a 250 ms ease-in-out animation. The camera fit moves in the same animation. A double click or a double tap moves the camera to the new center, or back to the fit view, in a 250 ms ease-in-out animation, with the shortest yaw path. An orbit, a pan or a zoom stops the camera animation. The bounds, the slice and the picking use the final orientation at once. An opened study, a new part and a step change show the orientation immediately |
| Reduced motion | Remove drawer, step-content, progress-width, label, motion ghost, view, and spinner animation under `prefers-reduced-motion: reduce`. State changes still occur immediately                                                                                                                                                                                                                                                                                                                                                  |

## 10. Tests

Use the existing `createApp`, Pinia, and Vitest pattern. Do not add a test dependency. Mount `App.vue` with small stubs for `ViewPort` and the five step panels so that WebGL is not needed. Stub `matchMedia` with its listener methods. Stub pointer capture for gesture tests. Give the drawer a nonzero `offsetHeight` mock. Give focusable elements nonempty `getClientRects()` mocks. These mocks let jsdom exercise drag distance and Tab wrapping.

| Spec                                       | Add or change     | Cases                                                                                                                                                                                                                                                                                                                                                            |
| ------------------------------------------ | ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/components/StepIcon.spec.ts`          | Add               | Iterates steps 0 to 4. Checks `viewBox="0 0 24 24"`, `fill="none"`, `stroke="currentColor"`, stroke width 1.75, round caps and joins, and two paths per icon                                                                                                                                                                                                     |
| `src/components/StepTimeline.spec.ts`      | Change            | Renders five buttons and five short labels. Checks current accent class, `aria-current`, done check, failed cross, and running spinner. Checks disabled Material with no part, disabled Solve with failed support checks, disabled Results without a result, and each tooltip reason. Clicks a reachable step and checks `goTo`. Checks that no popover exists   |
| `src/components/StepSection.spec.ts`       | Add               | Checks title `2. Material & print`, the existing help line, solve percentage status, and the Results outdated status. Checks that only the current panel is rendered                                                                                                                                                                                             |
| `src/components/StepActions.spec.ts`       | Add               | Parameterizes steps 0 to 4 for Back, Next, Run simulation, and Results Back only. Checks Next against `canGo`. Checks the existing Run disabled rule. Clicks Back, Next, Run, Stop, and Done picking. Checks that the running Solve peek hides Back while the full bar keeps it. Moves the current solve-to-buckling progress handoff test here                  |
| `src/components/steps/SolveStep.spec.ts`   | Change            | Keep switch and mesh tests. Remove the progress-handoff test. Check that Run simulation and active solve progress are absent, while solve and buckling error alerts remain                                                                                                                                                                                       |
| `src/components/steps/ResultsStep.spec.ts` | Change            | Keep result behavior tests. Check that the old inline outdated paragraph is absent. When pick mode exists, check the boolean `result-pick-mode` event in both directions                                                                                                                                                                                         |
| `src/App.spec.ts`                          | Add               | Checks no app-wide header, one logo, one timeline, and one current panel. Opens by handle, updates `aria-expanded` and inert, and focuses the handle. Closes by handle, backdrop, and Escape. Checks Tab wrapping. Swipes up to open and down to close. Checks a short fast swipe and a long slow swipe. Checks that a drag does not cause a second click toggle |
| `src/App.spec.ts`                          | Add picking cases | An open pick dialog in step 2 hides the drawer, removes the backdrop and keeps the viewer usable. A `result-pick-mode` event with true collapses the drawer. Done picking sends false and reopens                                                                                                                                                                |
| `src/components/ViewPort.spec.ts`          | Change            | Uses a nonzero test inset and checks that it is applied to the canvas and overlays. Keeps the existing viewer mock contract                                                                                                                                                                                                                                      |
| `src/viewer/viewer.spec.ts`                | Change            | Triggers the mocked `ResizeObserver` with an amended height. Checks a refit with rotation preserved. Checks no refit when the rounded pixel size is unchanged                                                                                                                                                                                                    |
| `src/stores/project.spec.ts`               | Change            | Remove `details` assertions. In the print-direction test, assert `partToUsage(p.printDirection, p.rotation)` after turns. Keep summary tests                                                                                                                                                                                                                     |

Add manual checks for behavior that jsdom does not measure.

| View                    | Check                                                                                                                  |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| 1440 x 900              | Sidebar is 430 px. Viewer is 100dvh. Only step content scrolls. Sticky actions stay visible with a long Supports panel |
| 960 x 720               | Desktop layout still applies                                                                                           |
| 959 x 720               | Full-height viewer, floating logo, and closed peek apply                                                               |
| 390 x 844               | Drawer follows a touch drag. Open height is about 85 percent. Model fit stays above the 88 px peek                     |
| All five icons at 20 px | Cube, spool, support and arrow, mesh, and gauge remain distinct                                                        |
| Reduced motion          | Drawer and cross-fade have no animation, and all controls still work                                                   |
| Keyboard only           | Reachable steps, sticky actions, handle, Escape, and focus return work without a pointer                               |

## 11. Implementation waves

Keep the current application usable after each wave. Do not remove the old panel rendering before `App.vue` renders `StepSection`.

| Wave                         | Files                                                                                                                   | Result and check                                                                                                                                                  |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1. Icons                     | `StepIcon.vue`, `StepIcon.spec.ts`                                                                                      | Add and test the five icons. Do not change existing navigation yet                                                                                                |
| 2. New section components    | `StepSection.vue`, `StepActions.vue`, their specs                                                                       | Add and test the shared title, content, and action components before they replace the old rendering                                                               |
| 3. Navigation integration    | `StepTimeline.vue` and its spec, `App.vue`, `App.spec.ts`, `SolveStep.vue` and its spec, `ResultsStep.vue` and its spec | Render `StepSection` from `App.vue` in the same wave that makes `StepTimeline` navigation-only. Move solve actions and the outdated status. Run all changed specs |
| 4. Desktop shell             | `App.vue`, `App.spec.ts`                                                                                                | Remove the app header. Add the 430 px sidebar, visual brand position, and full-height viewer. Run App and timeline specs                                          |
| 5. Remove popover data       | `project.ts`, `project.spec.ts`                                                                                         | Remove `details` and its two private helpers. Convert direction assertions. Run the store spec                                                                    |
| 6. Mobile drawer and picking | `App.vue`, `App.spec.ts`, `ResultsStep.vue` and its spec only when pick mode is present                                 | Add gestures, focus, modal and nonmodal states, keyboard, and pick collapse. Run App and Supports specs                                                           |
| 7. Viewer inset              | `ViewPort.vue`, `viewer.ts`, `ViewPort.spec.ts`, `viewer.spec.ts`                                                       | Add the CSS inset and refit on resize. Run both viewer-related specs and the manual mobile fit check                                                              |
| 8. Full check                | All changed files                                                                                                       | Run `node_modules/.bin/oxfmt` on changed Vue, TypeScript, and Markdown files, then `pnpm typecheck` and `pnpm test`                                               |

## 12. Timeline circles, scroll reset and mobile peek

Keep one `StepTimeline` in `App.vue`. Move it out of `.drawer-content`, so that the folded mobile drawer can use the same timeline as the desktop and the open drawer. Do not add a second action bar or a second timeline. `StepIcon.vue` and the current state logic stay unchanged.

### 12.1 Circles and connector alignment

The current connector is 12 px too low. Its `top: 31px` and its height of 2 px put its centre at 32 px from the list item. The centre of the 40 px icon is at 20 px. Change the connector to `top: 19px`. This puts the centre of the 2 px connector at the centre of the circle.

In `StepTimeline.vue`, add the progress state to the existing script. Keep `stepState`, `disabledReason`, and `stateText` unchanged.

```ts
import { computed } from 'vue'

const props = withDefaults(defineProps<{ peek?: boolean }>(), { peek: false })
const running = computed(() => p.solve.running || p.bucklingCheck.running)
const active = computed(() => (p.bucklingCheck.running ? p.bucklingCheck : p.solve))
const percent = computed(() => Math.round(active.value.progress * 100))
```

Put the progress bar directly after the existing `ol`. It exists only in the folded mobile drawer while a solve or a buckling check runs. The open drawer continues to use the full progress display in `StepActions`.

```vue
<div
  v-if="props.peek && running"
  class="peek-progress"
  role="progressbar"
  :aria-valuenow="percent"
  aria-valuemin="0"
  aria-valuemax="100"
  :aria-label="p.bucklingCheck.running ? 'Buckling progress' : 'Solve progress'"
>
  <i :style="{ width: `${percent}%` }" />
</div>
```

Use these exact changes in the scoped CSS. Keep the badges, labels, state colors, and disabled behavior. A done current step has a safe fill and an accent ring. Other current steps have a panel fill and an accent ring.

```css
li:not(:last-child)::after {
  content: '';
  position: absolute;
  z-index: 0;
  top: 19px;
  left: calc(50% + 23px);
  width: calc(100% - 46px);
  height: 2px;
  background: var(--line);
}
.step-icon {
  position: relative;
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  border: 1px solid var(--line);
  border-radius: 50%;
  background: var(--panel);
  color: var(--muted);
}
.done .step-icon {
  border-color: var(--safe);
  background: var(--safe);
  color: var(--panel);
}
.current .step-icon {
  border-color: var(--filament);
  color: var(--filament);
  box-shadow: 0 0 0 3px var(--filament-tint);
}
.current.done .step-icon {
  color: var(--panel);
}
.peek-progress {
  position: absolute;
  right: 0;
  bottom: 0;
  left: 0;
  height: 3px;
  overflow: hidden;
  background: var(--soft);
}
.peek-progress i {
  display: block;
  height: 100%;
  background: var(--filament);
}
@media (prefers-reduced-motion: no-preference) {
  .peek-progress i {
    transition: width 240ms ease-out;
  }
}
```

Remove the old `.current .step-icon` rule. Keep the existing reduced-motion rule for the spinner.

### 12.2 Scroll reset and separator

In `StepSection.vue`, import `ref`, `useTemplateRef`, and `watch` with `computed`. Add this state after the store.

```ts
const stepScroll = useTemplateRef<HTMLDivElement>('stepScroll')
const scrolled = ref(false)

function updateScrolled() {
  scrolled.value = (stepScroll.value?.scrollTop ?? 0) > 0
}

watch(
  () => p.step,
  () => {
    if (stepScroll.value) stepScroll.value.scrollTop = 0
    scrolled.value = false
  },
  { flush: 'post' },
)
```

Use the same scroll element for the reset, the separator, and the scroll listener.

```vue
<div
  ref="stepScroll"
  class="step-scroll"
  :class="{ scrolled }"
  @scroll.passive="updateScrolled"
>
  <Transition name="step">
    <div class="step-panel" :key="p.step">
      <component :is="PANELS[p.step]" />
    </div>
  </Transition>
</div>
```

Keep the border transparent at the top. This prevents a layout change when the separator appears. Add the border declaration to `.step-scroll`, then add the visible state.

```css
.step-scroll {
  position: relative;
  min-height: 0;
  padding: 0 24px 24px;
  overflow-y: auto;
  overscroll-behavior: contain;
  border-top: 1px solid transparent;
}
.step-scroll.scrolled {
  border-top-color: var(--line);
}
```

The step watcher runs after the new panel renders. It resets an overflowing panel to the top. A later user scroll shows the separator only while `scrollTop > 0`.

### 12.3 Timeline-only mobile peek

In `App.vue`, remove `STEPS`, `StepIcon`, and `StepActions` from the imports. Add one constant for the JavaScript drawer gesture.

```ts
const PEEK_HEIGHT = 134
```

Replace `88` with `PEEK_HEIGHT` in the two `dragStart` calculations. Keep all velocity and distance thresholds unchanged.

```ts
travel: Math.max(1, height - PEEK_HEIGHT),
```

```ts
dragOffset.value = open.value ? 0 : Math.max(1, height - PEEK_HEIGHT)
```

Use this drawer template. The handle remains available in the peek. The timeline is its sibling, not part of the inert content. `StepSection` keeps the full actions. A timeline click calls only `goTo`, so it does not open the drawer.

```vue
<aside
  id="step-drawer"
  ref="drawer"
  class="drawer"
  :class="{ open, dragging }"
  :style="dragOffset === null ? undefined : { transform: `translateY(${dragOffset}px)` }"
  :role="mobile && open && !picking ? 'dialog' : undefined"
  :aria-modal="mobile && open && !picking ? 'true' : undefined"
  aria-label="Simulation steps"
  @keydown="onDrawerKeydown"
>
  <div class="peek">
    <button
      ref="handle"
      class="drawer-handle"
      type="button"
      :aria-expanded="mobile && open"
      aria-controls="drawer-content"
      :aria-label="open ? 'Close simulation steps' : 'Open simulation steps'"
      @click="toggleDrawer"
      @pointerdown="dragStart"
      @pointermove="dragMove"
      @pointerup="dragEnd"
      @pointercancel="dragCancel"
    >
      <span aria-hidden="true" />
    </button>
  </div>
  <nav class="timeline-nav" aria-label="Steps">
    <StepTimeline :peek="mobile && !open" />
  </nav>
  <div id="drawer-content" class="drawer-content" :inert="mobile && !open ? true : undefined">
    <StepSection :picking="mobile && picking" @done-picking="finishPicking" />
  </div>
</aside>
```

Automatic pick collapse can no longer focus a peek action. Focus the handle instead. Done picking remains in the full drawer.

```ts
watch(picking, async (active) => {
  if (!active || !mobile.value) return
  open.value = false
  dragCancel()
  await nextTick()
  handle.value?.focus()
})
```

Use these base layout rules. The desktop has two visible grid rows because `.peek` is not displayed.

```css
.drawer {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  grid-column: 1;
  grid-row: 1;
  min-height: 0;
  padding-top: 72px;
  border-right: 1px solid var(--line);
  background: var(--panel);
}
.drawer-content {
  display: grid;
  min-height: 0;
}
.peek {
  display: none;
}
.timeline-nav {
  position: relative;
  min-width: 0;
}
```

In the existing mobile media query, use these rules. Keep the other shell, brand, backdrop, handle, and drawer rules that do not conflict with them.

```css
.shell {
  --peek-height: 134px;
  --viewer-bottom-inset: var(--peek-height);
  grid-template-columns: 1fr;
}
.drawer {
  position: fixed;
  z-index: 30;
  right: 0;
  bottom: 0;
  left: 0;
  grid-template-rows: 44px auto minmax(0, 1fr);
  height: 85dvh;
  padding-top: 0;
  overflow: hidden;
  border: 0;
  border-radius: 16px 16px 0 0;
  box-shadow: 0 -12px 30px rgb(24 33 43 / 18%);
  transform: translateY(calc(100% - var(--peek-height)));
  transition: transform 240ms ease-out;
}
.peek {
  display: block;
  height: 44px;
}
```

Remove the old mobile `.peek` grid rule, `.peek-current`, `.peek-actions`, `.open .peek`, and the mobile `.drawer-content` height rule. The visible folded height is `44px + 90px = 134px`. The absolute 3 px progress bar stays inside the timeline row and does not increase this height. Keep `.drawer.open`, `.drawer.dragging`, and the reduced-motion drawer rule.

In `StepActions.vue`, remove the `peek` prop and its default. Change the Back condition to `v-if="p.step > 0"`. The full action bar keeps Back, Stop, status, and progress during a run. Remove all peek action CSS from `App.vue`.

### 12.4 Tests

Use the current Vitest, Vue, and Pinia test setup. Do not add a dependency. Keep explicit type parameters on all `vi.fn` calls.

| Spec                                  | Add or change        | Cases                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| ------------------------------------- | -------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/components/StepTimeline.spec.ts` | Change               | Check `border-radius: 50%` in the component source only through the browser check, not jsdom layout. Check done, current, failed, locked, and running states through the existing classes and badges. Mount with `peek: true` and both run states. Check one progress bar, its label, value, and width. Mount with the default peek value and check that the peek progress bar is absent. Keep all navigation, tooltip, and ARIA tests |
| `src/components/StepSection.spec.ts`  | Change               | Set `scrollTop` above zero, send `scroll`, and check the `scrolled` class. Set `scrollTop` to zero, send `scroll`, and check that the class is absent. Scroll down, change `p.step`, wait for the post watcher, and check `scrollTop === 0` and no `scrolled` class                                                                                                                                                                    |
| `src/components/StepActions.spec.ts`  | Change               | Remove the running peek case. Keep the full running bar checks and check that Back remains present                                                                                                                                                                                                                                                                                                                                     |
| `src/App.spec.ts`                     | Add cases            | In a folded mobile drawer, check one timeline, no `.step-actions`, and no Back, Next, Run simulation, Stop, or Done picking button. Click a reachable timeline step, check `goTo`, and check that the drawer stays folded and `.drawer-content` stays inert. Open the drawer and check that the full actions remain. Check the 134 px inset through the browser check below                                                            |
| `src/App.spec.ts`                     | Change picking cases | After automatic collapse, check focus on the handle and a visible timeline with no Done picking button. Open the drawer, then click Done picking in `.drawer-content`. Keep the existing modal, nonmodal, viewer, and event assertions                                                                                                                                                                                                 |

Use this scroll test pattern in `StepSection.spec.ts`. Import `nextTick` from Vue.

```ts
it('resets scroll on a step change and shows the separator only below the top', async () => {
  const host = mountSection((p) => {
    p.step = 0
  })
  const scroll = host.querySelector<HTMLDivElement>('.step-scroll')!

  scroll.scrollTop = 20
  scroll.dispatchEvent(new Event('scroll'))
  await nextTick()
  expect(scroll.classList).toContain('scrolled')

  p.step = 1
  await nextTick()
  expect(scroll.scrollTop).toBe(0)
  expect(scroll.classList).not.toContain('scrolled')

  scroll.scrollTop = 10
  scroll.dispatchEvent(new Event('scroll'))
  await nextTick()
  expect(scroll.classList).toContain('scrolled')

  scroll.scrollTop = 0
  scroll.dispatchEvent(new Event('scroll'))
  await nextTick()
  expect(scroll.classList).not.toContain('scrolled')
})
```

Use a real Chromium browser for visual checks. Stub `ViewPort.vue` in the browser response if WebGL2 is missing. Do not change the application source for the stub. Measure the centres of `.step-icon` and `li:not(:last-child)::after`. Their difference must be less than 1 px on desktop and mobile. Save the images as `/tmp/feather-tl-after-desktop.png` and `/tmp/feather-tl-after-mobile.png`.

| View                    | Check                                                                                                                                                        |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1440 x 900 desktop      | The sidebar is 430 px. Every connector passes through its adjacent circle centres. Done circles are filled, and the current circle has an accent ring        |
| 390 x 844 folded mobile | The handle and one timeline are visible. No action button is visible. The peek and `--viewer-bottom-inset` are 134 px. The connector is aligned              |
| 390 x 844 open mobile   | The same timeline and full actions are visible. Only one timeline exists. A reachable step can be used with Enter and Space, and keeps `aria-current="step"` |
| Running folded mobile   | A 3 px progress bar is below the timeline. Solve and buckling use their correct accessible labels. There are no action buttons                               |
| Reduced motion          | The progress width has no transition. The existing drawer, step, and spinner motion remains disabled                                                         |

### 12.5 Checks

Run the requested checks after implementation.

```sh
pnpm -s vitest run --dir src
node_modules/.bin/vue-tsc --build
node_modules/.bin/oxlint src/App.vue src/App.spec.ts src/components/StepTimeline.vue src/components/StepTimeline.spec.ts src/components/StepSection.vue src/components/StepSection.spec.ts src/components/StepActions.vue src/components/StepActions.spec.ts
node_modules/.bin/oxfmt src/App.vue src/App.spec.ts src/components/StepTimeline.vue src/components/StepTimeline.spec.ts src/components/StepSection.vue src/components/StepSection.spec.ts src/components/StepActions.vue src/components/StepActions.spec.ts
```

## 13. UI polish

Keep one timeline, one step panel, and one action bar. Reuse the current global control styles and the project store. Do not add a dependency.

| File                                    | Change | Purpose                                                 |
| --------------------------------------- | ------ | ------------------------------------------------------- |
| `src/App.vue`                           | Change | Reduce the space above the timeline and polish handle   |
| `src/components/StepTimeline.vue`       | Change | Reduce the top padding                                  |
| `src/components/StepActions.vue`        | Change | Make mobile actions smaller with a 40 px minimum target |
| `src/components/StepSection.vue`        | Change | Keep only the title fixed                               |
| `src/components/TurnControls.vue`       | Add    | Share the angle input and three turn buttons            |
| `src/components/steps/PartStep.vue`     | Change | Reuse the turn control and share its slider value rule  |
| `src/components/steps/MaterialStep.vue` | Change | Add print direction turns below the plate view          |
| `src/components/steps/SupportsStep.vue` | Change | Put the radius value in a fixed-width output            |
| `src/components/steps/ResultsStep.vue`  | Change | Put the band count in a fixed-width output              |
| `src/stores/project.ts`                 | Change | Turn only the print direction in the Material step      |
| `src/styles.css`                        | Change | Use one fixed-width numeric output rule                 |

### 13.1 Timeline and mobile handle

In `StepTimeline.vue`, change only the top padding. This applies to desktop and mobile.

```css
.timeline {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  list-style: none;
  margin: 0;
  padding: 4px 18px 16px;
}
```

In `App.vue`, reduce the desktop top padding from 72 px to 64 px.

```css
.drawer {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  grid-column: 1;
  grid-row: 1;
  min-height: 0;
  padding-top: 64px;
  border-right: 1px solid var(--line);
  background: var(--panel);
}
```

Use a 32 px handle row. Center the button with its own display and margin rules. The current `grid-column` and `justify-self` declarations have no effect because `.peek` is a block. Remove the tap highlight. Suppress the outline for pointer focus only. The existing global `:focus-visible` rule continues to show the keyboard focus ring.

```css
@media (max-width: 959.98px) {
  .shell {
    --peek-height: 114px;
    --viewer-bottom-inset: var(--peek-height);
    grid-template-columns: 1fr;
  }
  .drawer {
    grid-template-rows: 32px auto minmax(0, 1fr);
  }
  .peek {
    display: block;
    height: 32px;
  }
  .drawer-handle {
    display: grid;
    place-items: center;
    width: 72px;
    height: 32px;
    margin: 0 auto;
    padding: 0;
    border: 0;
    background: transparent;
    touch-action: none;
    -webkit-tap-highlight-color: transparent;
  }
  .drawer-handle:focus:not(:focus-visible) {
    outline: none;
  }
  .drawer-handle span {
    display: block;
    width: 36px;
    height: 4px;
    border-radius: 99px;
    background: var(--line);
  }
}
```

Keep the other mobile drawer declarations. The new timeline row is 82 px high, so the folded drawer is `32px + 82px = 114px`. Update the JavaScript constant to keep drag distances equal to the CSS height.

```ts
const PEEK_HEIGHT = 114
```

### 13.2 Compact mobile actions

Keep the desktop action sizes. Add this media query to the scoped style in `StepActions.vue`. The `min-height` keeps every action target at 40 px or more.

```css
@media (max-width: 959.98px) {
  .step-actions {
    padding: 8px 16px calc(8px + env(safe-area-inset-bottom));
  }
  .step-actions .btn {
    min-height: 40px;
    padding: 6px 12px;
    font-size: 14px;
    line-height: 20px;
  }
}
```

### 13.3 Fixed title and scrolling introduction

The timeline is outside `.drawer-content` and stays fixed. Keep the `h2` outside the scroll element. Move the help and status into the keyed panel, so both scroll with the step content and take part in the existing step transition. Keep `StepActions` outside the scroll element.

Use this template in `StepSection.vue`. The script and scroll watcher do not change.

```vue
<template>
  <section class="step-section" aria-labelledby="step-title">
    <header class="step-heading">
      <h2 id="step-title">{{ p.step + 1 }}. {{ STEPS[p.step] }}</h2>
    </header>
    <div
      ref="stepScroll"
      class="step-scroll"
      :class="{ scrolled }"
      @scroll.passive="updateScrolled"
    >
      <Transition name="step">
        <div class="step-panel" :key="p.step">
          <p class="lead">{{ HELP[p.step] }}</p>
          <p v-if="status" class="step-status" role="status">{{ status }}</p>
          <component :is="PANELS[p.step]" />
        </div>
      </Transition>
    </div>
    <StepActions :picking="picking" @done-picking="emit('donePicking')" />
  </section>
</template>
```

Keep the transparent top border on `.step-scroll` and the `.scrolled` color change from section 12. The border is directly below the fixed title. Use these related style changes.

```css
.step-heading {
  padding: 0 24px 12px;
}
.lead,
.step-status {
  color: var(--muted);
  font-size: 13px;
  line-height: 1.45;
}
.lead {
  margin-bottom: 4px;
}
.step-status {
  margin: 4px 0 8px;
  color: var(--ink);
  font-weight: 600;
}
.step-panel > .field:first-of-type {
  border-top: 0;
  padding-top: 4px;
}
```

The existing scroll reset still sets `scrollTop = 0` after a step change. The separator still occurs only while `scrollTop > 0`.

### 13.4 Shared turn control

Add `src/components/TurnControls.vue`. It owns the local angle, uses the existing clamp, and emits the axis and angle. It does not own project state.

```vue
<script setup lang="ts">
import { ref } from 'vue'
import { clampDegrees } from '@/orientation'

const emit = defineEmits<{ turn: [axis: 0 | 1 | 2, degrees: number] }>()
const angle = ref(90)

function clampAngle() {
  angle.value = clampDegrees(angle.value)
}

function turn(axis: 0 | 1 | 2) {
  clampAngle()
  emit('turn', axis, angle.value)
}
</script>

<template>
  <label class="row">
    <span class="help">Angle</span>
    <input
      v-model.number="angle"
      type="number"
      aria-label="Turn angle in degrees"
      min="-180"
      max="180"
      step="1"
      class="angle"
      @change="clampAngle"
    />
    <span class="help">degrees</span>
  </label>
  <div class="row">
    <button
      v-for="(axis, i) in ['X', 'Y', 'Z']"
      :key="axis"
      type="button"
      class="btn ghost small"
      @click="turn(i as 0 | 1 | 2)"
    >
      Turn around {{ axis }}
    </button>
  </div>
</template>

<style scoped>
.angle {
  width: 7ch;
}
</style>
```

In `PartStep.vue`, import the shared control. Remove the local `angle`, `clampAngle`, `turn`, and the `clampDegrees` import. Replace the angle label and turn-button rows with this line.

```vue
<TurnControls @turn="p.turn" />
```

The Part behavior stays unchanged. `p.turn` changes only `p.rotation`, which is the orientation in use.

In `MaterialStep.vue`, import the same control. Put it inside the Print direction field, directly after `.plate-scene`.

```vue
<div class="field">
  <span class="label">Print direction</span>
  <p class="help">Click a face to put it on the plate. Drag to turn the view.</p>
  <div class="plate-scene">
    <canvas ref="canvas" aria-hidden="true" />
    <p v-if="hoverText" class="plate-hover">{{ hoverText }}</p>
  </div>
  <TurnControls @turn="p.turnPrint" />
</div>
```

Add `axisRotation` to the existing orientation imports in `project.ts`. Add this action next to `turn`, and return it next to `turn`.

```ts
function turnPrint(axis: 0 | 1 | 2, degrees: number) {
  printDirection.value = partToUsage(printDirection.value, axisRotation(axis, degrees))
}
```

The Material buttons change only `p.printDirection`, the unit vector in the part frame. They do not change `p.rotation`. The action pre-multiplies the vector by the same `axisRotation` used for the Part turns. The axes belong to the print preview. `placeOnPlate` then maps the new print direction to plate +Z. Thus Z turns the part about the plate up axis. This follows the Part control behavior, but keeps usage orientation, load directions, and gravity unchanged. The existing `printDirection` watcher updates result safety as before.

### 13.5 Stable slider values

Use an `output` element for every numeric value next to a range input. In `src/styles.css`, keep the existing `font-variant-numeric: tabular-nums` declaration and replace the output size rule with this rule. Ten characters cover the largest radius value with the inch unit. A fixed flex basis prevents the range input from moving when the value changes width.

```css
output {
  flex: 0 0 10ch;
  font-weight: 700;
  text-align: right;
}
```

The Infill, deformation scale, and slice offset already use outputs. Change the three remaining value labels as follows.

In `PartStep.vue`, keep the simplify label static and put its value after the range input.

```vue
<div class="row">
  <label class="help" for="simplify-size">Remove features smaller than</label>
  <input
    id="simplify-size"
    v-model.number="p.simplifyT"
    type="range"
    min="0"
    max="1"
    step="0.01"
    @change="p.applySimplify"
  />
  <output for="simplify-size"
    >{{ fmt(p.simplifyT ** 2 * Math.hypot(...p.part.size) * UNITS[p.unit]) }} mm</output
  >
</div>
```

In `SupportsStep.vue`, keep the radius label static and add an output after the existing range input.

```vue
<label class="help" :for="`load-radius-${l.id}`">Radius</label>
<input
  :id="`load-radius-${l.id}`"
  :value="radiusT(l)"
  type="range"
  min="0.01"
  max="1"
  step="0.01"
  aria-label="Load radius"
  @input="updateRadius(l, $event)"
/>
<output :for="`load-radius-${l.id}`">{{ fmt(l.radius ?? 0) }} {{ p.unit }}</output>
```

In `ResultsStep.vue`, use the same rule for the band count. The slice offset markup and its `fmt(... * UNITS[p.unit])` conversion stay unchanged.

```vue
<div v-if="p.bands" class="row">
  <label class="help" for="bands">Number of bands</label>
  <input id="bands" v-model.number="p.bands" type="range" min="2" max="20" step="1" />
  <output for="bands">{{ p.bands }}</output>
</div>
```

### 13.6 Tests

Keep explicit type parameters on all `vi.fn` calls. Add `TurnControls.spec.ts` with the existing app cleanup pattern. This is the main shared-control test.

```ts
const turn = vi.fn<(axis: 0 | 1 | 2, degrees: number) => void>()
const host = document.body.appendChild(document.createElement('div'))
const app = createApp(TurnControls, { onTurn: turn })
app.mount(host)

const input = host.querySelector<HTMLInputElement>('input[type="number"]')!
input.value = '200'
input.dispatchEvent(new Event('input'))
input.dispatchEvent(new Event('change'))
await nextTick()
expect(input.value).toBe('180')

const z = Array.from(host.querySelectorAll('button')).find(
  (button) => button.textContent?.trim() === 'Turn around Z',
)!
z.click()
expect(turn).toHaveBeenCalledWith(2, 180)
```

In `MaterialStep.spec.ts`, use the existing Viewer stub and `render()` helper. Click `Turn around Z` and check this call.

```ts
expect(turnPrint).toHaveBeenCalledWith(2, 90)
```

Add this store test beside the current print-direction test. It also shows that the two orientation states stay separate.

```ts
it('turns the print direction without changing the orientation in use', async () => {
  const p = useProjectStore()
  await p.importBytes('cube.stl', cube())
  const rotation = [...p.rotation]

  p.turnPrint(0, 90)
  p.printDirection.forEach((value, axis) => expect(value).toBeCloseTo([0, -1, 0][axis]!))
  expect(p.rotation).toEqual(rotation)

  p.turnPrint(2, 90)
  p.printDirection.forEach((value, axis) => expect(value).toBeCloseTo([1, 0, 0][axis]!))
  expect(p.rotation).toEqual(rotation)
})
```

Extend the existing `StepSection` tests to check that `h2` is outside `.step-scroll`, while `.lead` and `[role="status"]` are inside it. Keep the current separator and scroll-reset test unchanged. In `SupportsStep.spec.ts`, query the radius output instead of expecting its value in the label.

```ts
const output = host.querySelector(`output[for="load-radius-${load.id}"]`)!
expect(output.textContent).toContain('cm')
expect(output.textContent?.trim()).toBe('13 cm')
```

Add a Results test that enables Slice with a positioned result mesh and checks the existing formatted output at a small and a large offset. Layout assertions belong in Chromium, not jsdom.

| Browser check               | Required result                                                                                                                                              |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Desktop timeline            | The top space is 16 px smaller than before. One timeline is visible                                                                                          |
| Mobile folded drawer        | The handle is horizontally centered. The folded height and viewer inset are 114 px                                                                           |
| Handle pointer and keyboard | A pointer tap has no highlight or focus outline. Tab to the handle shows the `:focus-visible` ring                                                           |
| Mobile actions              | Each action button has a computed height of at least 40 px. The font and padding are smaller than desktop                                                    |
| Fixed regions               | Scroll a long panel. The timeline and `h2` stay fixed. The help and status leave the view. The separator occurs only below the top                           |
| Material turns              | X, Y, and Z change the preview. The store checks show that only `printDirection` changes                                                                     |
| Slider stability            | Record the slice range input `getBoundingClientRect().x` before and after dragging from a short value to a long value. The difference must be less than 1 px |
| Other range outputs         | Infill, simplify, bands, scale, and radius use the same fixed-width, right-aligned, tabular-number output rule                                               |

### 13.7 Checks and screenshots

Run the required checks after implementation.

```sh
pnpm -s vitest run --dir src
node_modules/.bin/vue-tsc --build
node_modules/.bin/oxlint src/App.vue src/components/StepTimeline.vue src/components/StepActions.vue src/components/StepSection.vue src/components/TurnControls.vue src/components/TurnControls.spec.ts src/components/StepSection.spec.ts src/components/steps/PartStep.vue src/components/steps/MaterialStep.vue src/components/steps/MaterialStep.spec.ts src/components/steps/SupportsStep.vue src/components/steps/SupportsStep.spec.ts src/components/steps/ResultsStep.vue src/components/steps/ResultsStep.spec.ts src/stores/project.ts src/stores/project.spec.ts src/styles.css
node_modules/.bin/oxfmt docs/design/0019-ui-layout.md src/App.vue src/components/StepTimeline.vue src/components/StepActions.vue src/components/StepSection.vue src/components/TurnControls.vue src/components/TurnControls.spec.ts src/components/StepSection.spec.ts src/components/steps/PartStep.vue src/components/steps/MaterialStep.vue src/components/steps/MaterialStep.spec.ts src/components/steps/SupportsStep.vue src/components/steps/SupportsStep.spec.ts src/components/steps/ResultsStep.vue src/components/steps/ResultsStep.spec.ts src/stores/project.ts src/stores/project.spec.ts src/styles.css
```

Use headless Chromium. Stub the main viewer and the `Viewer` class imported by `MaterialStep.vue`. Do not add a development-only stub to application source. Save these images, then stop the temporary server and browser.

| File                              | View                                                       |
| --------------------------------- | ---------------------------------------------------------- |
| `/tmp/feather-up-desktop.png`     | 1440 x 900 desktop                                         |
| `/tmp/feather-up-mobile-peek.png` | 390 x 844 folded drawer                                    |
| `/tmp/feather-up-mobile-full.png` | 390 x 844 open drawer                                      |
| `/tmp/feather-up-material.png`    | Material step with the plate view and the new turn control |
