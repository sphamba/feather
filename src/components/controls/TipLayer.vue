<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, useId, useTemplateRef } from 'vue'

const id = useId()
const tip = useTemplateRef<HTMLElement>('tip')
const text = ref('')
const keys = ref(false)
const position = ref({ left: 0, top: 0 })
let anchor: HTMLElement | null = null

function hide() {
  if (anchor?.getAttribute('aria-describedby') === id) anchor.removeAttribute('aria-describedby')
  anchor = null
  text.value = ''
  tip.value?.hidePopover?.()
}

async function show(target: EventTarget | null) {
  const next = target instanceof Element ? target.closest<HTMLElement>('[data-tip]') : null
  if (next === anchor) return
  hide()
  if (!next?.dataset.tip) return
  anchor = next
  text.value = next.dataset.tip
  keys.value = next.dataset.tipKeys !== undefined
  if (!anchor.hasAttribute('aria-describedby')) anchor.setAttribute('aria-describedby', id)
  tip.value?.showPopover?.()
  await nextTick()
  const box = anchor.getBoundingClientRect()
  const { offsetWidth: width = 0, offsetHeight: height = 0 } = tip.value ?? {}
  position.value = {
    left: Math.max(8, Math.min(box.left + box.width / 2 - width / 2, innerWidth - width - 8)),
    top:
      box.bottom + 6 + height <= innerHeight ? box.bottom + 6 : Math.max(8, box.top - 6 - height),
  }
}

const listeners = new AbortController()
onMounted(() => {
  const { signal } = listeners
  document.addEventListener('pointerover', (event) => show(event.target), { signal })
  document.addEventListener('pointerout', (event) => !event.relatedTarget && hide(), { signal })
  document.addEventListener(
    'focusin',
    (event) => (event.target as Element).matches(':focus-visible') && show(event.target),
    { signal },
  )
  document.addEventListener('focusout', hide, { signal })
  document.addEventListener('pointerdown', hide, { signal })
  document.addEventListener('keydown', (event) => event.key === 'Escape' && hide(), { signal })
  addEventListener('scroll', hide, { capture: true, signal })
})
onBeforeUnmount(() => {
  listeners.abort()
  hide()
})
</script>

<template>
  <div
    :id="id"
    ref="tip"
    popover="manual"
    role="tooltip"
    class="tip"
    :style="{ left: `${position.left}px`, top: `${position.top}px` }"
  >
    <template v-for="(part, i) in keys ? text.split(/([^,:]+:)/) : [text]" :key="i">
      <span v-if="i % 2" class="tip-key">{{ part }}</span><template v-else>{{ part }}</template>
    </template>
  </div>
</template>
