<script setup lang="ts">
import { createPinia, getActivePinia, setActivePinia } from 'pinia'
import {
  computed,
  createApp,
  onBeforeUnmount,
  onMounted,
  reactive,
  ref,
  useTemplateRef,
  watch,
  type App,
} from 'vue'
import { askConfirm } from '@/ui/dialog'
import { download, openBracket, pickFile, storageUse, useOnline } from '@/study/files'
import type { StudyRecord } from '@/study/storage'
import { useProjectStore } from '@/stores/project'
import logo from '@/assets/logo.svg'
import part from '@/assets/landing/bracket-grey.svg'
import FeaturesSection from './FeaturesSection.vue'
import StudyRow from '@/components/app/StudyRow.vue'

const emit = defineEmits<{ open: [] }>()
const p = useProjectStore()
const storage = ref('')
watch(
  () => p.studies,
  async () => (storage.value = await storageUse()),
  { immediate: true },
)
const online = useOnline()
const over = ref(false)
const opening = ref('')
const sort = ref<'date' | 'safety' | 'name'>('date')
const year = new Date().getFullYear()
const years = year > 2026 ? `2026-${year}` : '2026'
let depth = 0

const STEPS = [
  'Test your part before you print it',
  'Import an STL file',
  'Choose the material and the print settings',
  'Set the supports and the loads',
  'Simulate',
  'Find the weak points and improve the print settings',
]
const hero = reactive({ index: 0, paused: false, ready: false, progress: 0 })
const scene = useTemplateRef('scene')
const dots = useTemplateRef('dots')
watch(
  () => hero.progress,
  (k) => dots.value?.style.setProperty('--progress', `${k * 100}%`),
)
let example: App | undefined
let gone = false
onMounted(async () => {
  if (!('WebGL2RenderingContext' in window)) return
  const { default: LiveExample } = await import('./LiveExample.vue')
  if (gone) return
  const main = getActivePinia()
  example = createApp(LiveExample, { hero }).use(createPinia())
  if (main) setActivePinia(main)
  example.mount(scene.value!)
})
onBeforeUnmount(() => {
  gone = true
  example?.unmount()
})
const go = (delta: number) => (hero.index = (hero.index + delta + STEPS.length) % STEPS.length)

const sorted = computed(() =>
  [...p.studies].sort((a, b) =>
    sort.value === 'name'
      ? a.name.localeCompare(b.name)
      : sort.value === 'safety'
        ? (a.summary.safety ?? Infinity) - (b.summary.safety ?? Infinity)
        : b.date - a.date,
  ),
)

function dragEnter() {
  depth++
  over.value = true
}
function dragLeave() {
  if (--depth <= 0) {
    depth = 0
    over.value = false
  }
}
function drop(e: DragEvent) {
  depth = 0
  over.value = false
  const file = e.dataTransfer?.files[0]
  if (file) void p.importFile(file)
}

async function open(id: string) {
  opening.value = id
  await p.openStudy(id)
  opening.value = ''
  if (p.studyId === id) emit('open')
}

async function save(study: StudyRecord) {
  const bytes = await p.studyFile(study.id)
  if (bytes) download(study.name, bytes as Uint8Array<ArrayBuffer>, 'application/zip', 'fea')
}

async function remove(study: StudyRecord) {
  if (
    await askConfirm({
      title: `Delete ${study.name}?`,
      text: 'FEAther removes the study from this browser. To keep a copy, download the .fea file first.',
      confirm: 'Delete',
      danger: true,
    })
  )
    await p.deleteStudy(study.id)
}
</script>

<template>
  <div
    class="page"
    @dragenter.prevent="dragEnter"
    @dragleave="dragLeave"
    @dragover.prevent
    @drop.prevent="drop"
  >
    <div class="hero">
      <header class="top">
        <span class="brand"><img :src="logo" alt="" />FEAther</span>
        <nav>
          <a href="#features">Features</a>
          <a href="https://github.com/sphamba/feather"
            ><svg viewBox="0 0 16 16" aria-hidden="true">
              <path
                fill="currentColor"
                d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8z"
              /></svg
            >Source code</a
          >
        </nav>
      </header>
      <h1>Finite element analysis <br />in your browser</h1>
      <p class="sub">Lightweight and free.</p>
      <div ref="scene" class="scene" :class="{ ready: hero.ready }" />
      <div class="steps">
        <p :key="hero.index" class="caption">{{ STEPS[hero.index] }}</p>
        <div ref="dots" class="dots">
          <button type="button" class="arrow" aria-label="Previous step" @click="go(-1)">
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M10 3 5 8l5 5" /></svg>
          </button>
          <button
            v-for="(step, i) in STEPS"
            :key="step"
            type="button"
            class="dot"
            :aria-label="step"
            :aria-current="i === hero.index ? 'step' : undefined"
            @click="hero.index = i"
          />
          <button type="button" class="arrow" aria-label="Next step" @click="go(1)">
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m6 3 5 5-5 5" /></svg>
          </button>
          <button
            type="button"
            class="arrow"
            :aria-label="hero.paused ? 'Play the animation' : 'Pause the animation'"
            @click="hero.paused = !hero.paused"
          >
            <svg v-if="hero.paused" viewBox="0 0 16 16" aria-hidden="true">
              <path d="M5 3v10l8-5z" class="fill" />
            </svg>
            <svg v-else viewBox="0 0 16 16" aria-hidden="true"><path d="M6 3v10M10 3v10" /></svg>
          </button>
        </div>
      </div>
    </div>

    <main class="start">
      <section class="drop" :class="{ over }" aria-labelledby="drop-title">
        <div class="drop-inner">
          <img class="ghost-part" :src="part" alt="" />
          <h2 id="drop-title">
            <span v-if="over">Release to open the part</span>
            <template v-else
              ><span class="idle">Drop an STL file here</span
              ><span class="mobile">Start a new study</span></template
            >
          </h2>
          <p class="idle">Or select a file on this computer.</p>
          <div class="actions">
            <label class="btn go">
              Select STL file
              <input type="file" accept=".stl,.fea" class="sr-only" @change="pickFile(p, $event)" />
            </label>
            <button v-if="online" class="btn ghost" type="button" @click="openBracket(p)">
              Try an example
            </button>
          </div>
          <p v-if="p.error" class="error" role="alert">{{ p.error }}</p>
        </div>
        <span class="hint">STL in mm, cm, m or inches</span>
        <div v-if="p.loading && !opening" class="busy" role="status">
          <span class="spinner" /><span class="sr-only">Loading the file</span>
        </div>
      </section>

      <section class="studies" aria-labelledby="studies-title">
        <header>
          <h2 id="studies-title">
            Your studies<small v-if="p.studies.length">{{ p.studies.length }}</small>
          </h2>
          <select v-if="p.studies.length" v-model="sort" aria-label="Sort studies">
            <option value="date">Newest first</option>
            <option value="safety">Lowest safety factor</option>
            <option value="name">Name</option>
          </select>
        </header>
        <p v-if="p.studiesLoading" class="empty" role="status">Loading studies…</p>
        <ul v-else-if="p.studies.length" class="list">
          <StudyRow
            v-for="study in sorted"
            :key="study.id"
            :study="study"
            :loading="p.loading && opening === study.id"
            @open="open(study.id)"
            @download="save(study)"
            @duplicate="p.duplicateStudy(study.id)"
            @rename="p.renameStudy(study.id, $event)"
            @delete="remove(study)"
          />
        </ul>
        <div v-else class="empty">
          <strong>No studies yet</strong>
          <p>Drop an STL file to start a study, or try with an example part.</p>
        </div>
        <footer>
          <span
            >Saved in this browser only<template v-if="storage"> · {{ storage }}</template></span
          >
          <label class="btn ghost small">
            Open .fea file
            <input type="file" accept=".fea" class="sr-only" @change="pickFile(p, $event)" />
          </label>
        </footer>
      </section>
    </main>

    <FeaturesSection />

    <footer class="foot">
      © {{ years }} Son Pham-Ba and contributors ·
      <a href="https://github.com/sphamba/feather/blob/main/LICENSE">GPL-3.0</a> · Provided without
      warranty ·
      <a href="https://github.com/sphamba/feather">Source code</a>
    </footer>
  </div>
</template>

<style scoped>
.page {
  min-height: 100dvh;
}
.top {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  justify-self: stretch;
  padding: 18px 0;
}
.top nav {
  display: flex;
  gap: 20px;
  align-items: baseline;
  font-size: 14px;
}
.top nav a {
  color: var(--muted);
  text-decoration: none;
}
.top nav a:hover {
  color: var(--ink);
}
.top nav svg {
  width: 16px;
  height: 16px;
  margin-right: 6px;
  vertical-align: middle;
}
.hero {
  display: grid;
  justify-items: center;
  gap: 14px;
  margin-bottom: 40px;
  padding: 0 max(24px, (100% - 1360px) / 2) 32px;
  text-align: center;
  background-image:
    linear-gradient(transparent calc(100% - 36px), var(--paper)),
    radial-gradient(#cfd6dd 1px, transparent 1px);
  background-size:
    100% 100%,
    18px 18px;
}
.scene {
  position: relative;
  justify-self: stretch;
  height: 440px;
  opacity: 0;
  transition: opacity 600ms ease-out;
}
.scene.ready {
  opacity: 1;
}
.steps {
  display: grid;
  justify-items: center;
  gap: 14px;
}
.caption {
  font-size: 22px;
  font-weight: 700;
  letter-spacing: -0.015em;
  animation: caption 270ms ease-out;
}
@keyframes caption {
  from {
    opacity: 0;
    transform: translateY(6px);
  }
}
.dots {
  display: flex;
  align-items: center;
  gap: 2px;
}
.dot {
  display: grid;
  place-items: center;
  width: 24px;
  height: 32px;
  padding: 0;
  border: 0;
  background: none;
  cursor: pointer;
}
.dot::before {
  content: '';
  width: 8px;
  height: 8px;
  border-radius: 4px;
  background: #b9c2cc;
  transition:
    width 200ms,
    background-color 200ms;
}
.dot[aria-current] {
  width: 48px;
}
.dot[aria-current]::before {
  width: 40px;
  background: linear-gradient(90deg, var(--filament) var(--progress, 0%), #b9c2cc 0);
}
.arrow {
  display: grid;
  place-items: center;
  width: 32px;
  height: 32px;
  margin: 0 6px;
  padding: 0;
  border: 1px solid var(--line);
  border-radius: 50%;
  background: var(--panel);
  color: var(--ink);
  cursor: pointer;
}
.arrow:hover {
  border-color: var(--muted);
}
.arrow svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.arrow .fill {
  fill: currentColor;
  stroke: none;
}
.brand {
  font-size: 26px;
  font-weight: 800;
  letter-spacing: -0.03em;
}
.brand img {
  width: 32px;
  height: 32px;
  margin-right: 8px;
  vertical-align: middle;
}
.hero h1 {
  margin-top: 10px;
  font-size: 66px;
  font-weight: 800;
  line-height: 1;
  letter-spacing: -0.04em;
}
.sub {
  font-size: 21px;
  color: var(--muted);
}
.start {
  display: grid;
  grid-template-columns: 360px minmax(0, 1fr);
  gap: 20px;
  max-width: 1360px;
  margin: 0 auto;
  padding: 0 24px;
}
.drop {
  position: relative;
  display: grid;
  place-items: center;
  padding: 32px 28px 72px;
  text-align: center;
  border: 1.5px dashed #b9c2cc;
  border-radius: 16px;
  background-color: var(--paper);
  background-image: radial-gradient(#cfd6dd 1px, transparent 1px);
  background-size: 18px 18px;
  transition:
    transform 160ms ease-out,
    background-color 160ms,
    border-color 160ms;
}
.drop.over {
  border-style: solid;
  border-color: var(--filament);
  background-color: var(--filament-tint);
  background-image: radial-gradient(#b7c3f5 1px, transparent 1px);
  transform: scale(1.015);
  outline: 4px solid var(--filament-tint);
}
.drop.over h2 {
  color: var(--filament-dark);
}
.drop.over p.idle,
.mobile {
  display: none;
}
@media (prefers-reduced-motion: reduce) {
  .drop,
  .scene {
    transition: none;
  }
  .caption {
    animation: none;
  }
  .drop.over {
    transform: none;
  }
}
.drop-inner {
  display: grid;
  justify-items: center;
  gap: 14px;
  width: 100%;
}
.drop h2 {
  font-size: 21px;
  font-weight: 700;
  letter-spacing: -0.015em;
}
.drop p {
  color: var(--muted);
  font-size: 14px;
  line-height: 1.5;
  max-width: 30ch;
}
.drop .error {
  color: var(--fail);
}
.actions {
  display: grid;
  gap: 8px;
  width: 100%;
  margin-top: 6px;
}
.actions .btn {
  display: flex;
  justify-content: center;
  font-size: 15px;
}
label.btn {
  cursor: pointer;
}
label.btn:focus-within {
  outline: 2px solid var(--filament);
  outline-offset: 2px;
}
.ghost-part {
  width: 104px;
  height: 120px;
}
.hint {
  position: absolute;
  right: 18px;
  bottom: 18px;
  font-size: 12px;
  color: var(--muted);
}
.studies {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr) auto;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 16px;
  overflow: hidden;
  container-type: inline-size;
}
.studies header {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  padding: 20px 20px 12px;
}
.studies h2 {
  font-size: 20px;
  font-weight: 700;
  letter-spacing: -0.01em;
}
.studies select {
  border: 1px solid var(--line);
  border-radius: 8px;
  padding: 5px 8px;
  background: var(--panel);
  font: inherit;
  font-size: 13px;
}
.studies h2 small {
  color: var(--muted);
  font-weight: 500;
  font-size: 15px;
  margin-left: 6px;
}
.list {
  container: studies / inline-size;
  --row: 77px;
  max-height: calc(8 * var(--row));
  margin: 0;
  padding: 0;
  list-style: none;
  overflow: auto;
}
.empty {
  display: grid;
  align-content: center;
  justify-items: center;
  gap: 12px;
  padding: 40px;
  text-align: center;
  color: var(--muted);
}
.empty p {
  max-width: 34ch;
  line-height: 1.5;
}
.empty strong {
  color: var(--ink);
  font-size: 17px;
}
.studies footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 14px 20px;
  border-top: 1px solid var(--soft);
  background: #fafbfc;
  font-size: 13px;
  color: var(--muted);
}
.studies footer .btn {
  color: var(--ink);
}
.foot {
  max-width: 1360px;
  margin: 64px auto 0;
  padding: 24px;
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: 13px;
}
.foot a {
  color: inherit;
}
.foot a:hover {
  color: var(--filament);
}
@container (width < 720px) {
  .list {
    --row: 100px;
  }
}
@media (max-width: 959.98px) {
  .top {
    padding: 14px 0;
  }
  .hero {
    margin: 0 0 24px;
    padding: 0 16px 20px;
    gap: 10px;
  }
  .scene {
    height: 300px;
  }
  .caption {
    font-size: 18px;
    min-height: 2.6em;
  }
  .brand {
    font-size: 22px;
  }
  .brand img {
    width: 26px;
    height: 26px;
    margin-right: 6px;
  }
  .hero h1 {
    margin-top: 6px;
    font-size: min(40px, 8.4vw);
  }
  .sub {
    font-size: 17px;
  }
  .idle {
    display: none;
  }
  .mobile {
    display: inline;
  }
  .start {
    grid-template-columns: 1fr;
    padding: 0 12px;
    gap: 14px;
  }
  .drop {
    padding: 24px 20px;
  }
  .ghost-part,
  .hint {
    display: none;
  }
  .actions .btn {
    padding: 13px 16px;
  }
  .studies header {
    padding: 16px 14px 10px;
  }
  .list {
    --compact: 1;
    --row: 100px;
  }
  .studies footer {
    padding: 12px 14px;
    flex-wrap: wrap;
  }
  .foot {
    margin-top: 24px;
    padding: 20px 16px;
  }
}
</style>
