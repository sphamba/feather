<script setup lang="ts">
import { fmt, useProjectStore } from '@/stores/project'
import SegmentedControl from '../SegmentedControl.vue'

const p = useProjectStore()
const fields = [
  ['weak', 'Weak points'],
  ['bend', 'Bend'],
] as const
</script>

<template>
  <template v-if="p.result">
    <div
      class="verdict"
      :class="
        p.verdict === 'Strong enough' ? 'safe' : p.verdict === 'Near the limit' ? 'warn' : 'fail'
      "
    >
      <div class="sf"><b>{{ fmt(p.result.safetyFactor) }}</b><span>safety factor</span></div>
      <h3>{{ p.verdict }}</h3>
    </div>
    <dl class="stats">
      <div>
        <dt>Maximum bend</dt>
        <dd>{{ fmt(p.result.maxBend) }} mm</dd>
      </div>
      <div>
        <dt>Maximum von Mises</dt>
        <dd>{{ fmt(p.result.maxVonMises) }} MPa</dd>
      </div>
      <div>
        <dt>Weakest point</dt>
        <dd>{{ p.result.weakest }}</dd>
      </div>
      <div>
        <dt>Cause</dt>
        <dd>{{ p.result.cause }}</dd>
      </div>
    </dl>
    <div class="field">
      <span class="label">Show</span>
      <SegmentedControl v-model="p.field" :options="fields" label="Show" />
      <div class="row">
        <label class="help" for="scale">Deformation scale</label>
        <input id="scale" v-model.number="p.scale" type="range" min="1" max="20" />
        <output for="scale">{{ p.scale }}×</output>
      </div>
    </div>
  </template>
</template>

<style scoped>
.verdict {
  border-radius: 14px;
  padding: 16px;
  display: grid;
  gap: 6px;
  border: 1px solid;
}
.verdict.safe {
  background: #e4f5ec;
  border-color: #9fd8bc;
}
.verdict.warn {
  background: #fff6e0;
  border-color: #f1d58a;
}
.verdict.fail {
  background: #fde8e6;
  border-color: #f0aaa2;
}
.sf {
  display: flex;
  align-items: baseline;
  gap: 10px;
}
.sf b {
  font-size: 44px;
  line-height: 1;
  letter-spacing: -0.03em;
}
h3 {
  font-size: 20px;
}
.stats {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 1px;
  margin: 18px 0 0;
  background: var(--line);
  border: 1px solid var(--line);
  border-radius: 10px;
  overflow: hidden;
}
.stats div {
  background: var(--panel);
  padding: 10px 12px;
}
.stats dt {
  color: var(--muted);
  font-size: 12px;
}
.stats dd {
  margin: 0;
  font-weight: 700;
  font-size: 17px;
}
</style>
