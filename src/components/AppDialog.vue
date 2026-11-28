<script setup lang="ts">
import { nextTick, ref, watch } from 'vue'
import { answerConfirm, confirmRequest, nextConfirm } from '@/dialog'

const element = ref<HTMLDialogElement | null>(null)
const cancelButton = ref<HTMLButtonElement | null>(null)
let returnFocus: HTMLElement | null = null

watch(
  confirmRequest,
  async (request) => {
    if (request) {
      returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null
      await nextTick()
      if (!element.value?.open) element.value?.showModal()
      cancelButton.value?.focus()
    } else if (element.value?.open) {
      element.value.close()
    }
  },
  { immediate: true },
)

function closed() {
  returnFocus?.focus()
  returnFocus = null
  nextConfirm()
}
</script>

<template>
  <dialog
    ref="element"
    aria-labelledby="app-dialog-title"
    aria-describedby="app-dialog-text"
    @cancel.prevent="answerConfirm(false)"
    @close="closed"
  >
    <template v-if="confirmRequest">
      <h2 id="app-dialog-title">{{ confirmRequest.title }}</h2>
      <p id="app-dialog-text">{{ confirmRequest.text }}</p>
      <div class="actions">
        <button ref="cancelButton" class="btn ghost" @click="answerConfirm(false)">
          {{ confirmRequest.cancel ?? 'Cancel' }}
        </button>
        <button class="btn" :class="{ danger: confirmRequest.danger }" @click="answerConfirm(true)">
          {{ confirmRequest.confirm }}
        </button>
      </div>
    </template>
  </dialog>
</template>

<style scoped>
dialog {
  width: min(420px, 100vw - 32px);
  padding: 20px;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 12px;
  box-shadow: 0 12px 30px -18px rgba(24, 33, 43, 0.5);
}
dialog::backdrop {
  background: rgba(24, 33, 43, 0.35);
}
h2 {
  margin-bottom: 10px;
  font-size: 20px;
}
p {
  line-height: 1.45;
}
.actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 20px;
}
.btn.danger {
  background: var(--fail);
  border-color: var(--fail);
}
</style>
