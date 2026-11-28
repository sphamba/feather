import { shallowRef } from 'vue'

export interface ConfirmOptions {
  title: string
  text: string
  confirm: string
  cancel?: string
  danger?: boolean
}

export interface ConfirmRequest extends ConfirmOptions {
  resolve: (answer: boolean) => void
}

export const confirmRequest = shallowRef<ConfirmRequest | null>(null)
const queue: ConfirmRequest[] = []
let open = false

function showNext() {
  const next = queue.shift()
  open = next !== undefined
  confirmRequest.value = next ?? null
}

export function askConfirm(options: ConfirmOptions): Promise<boolean> {
  return new Promise((resolve) => {
    queue.push({ ...options, resolve })
    if (!open) showNext()
  })
}

export function answerConfirm(answer: boolean) {
  const request = confirmRequest.value
  if (!request) return
  confirmRequest.value = null
  request.resolve(answer)
}

export function nextConfirm() {
  showNext()
}
