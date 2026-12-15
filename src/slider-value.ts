import type { ObjectDirective } from 'vue'

type Output = HTMLOutputElement & { frozenWidth?: number; fitText?: string | null }

const textWidth = (el: Element) => {
  const range = document.createRange()
  range.selectNodeContents(el)
  return Math.ceil(range.getBoundingClientRect?.().width ?? 0)
}

const fit = (el: Output) => {
  if (el.fitText === el.textContent) return
  el.fitText = el.textContent
  const w = textWidth(el)
  if (!w) return el.style.removeProperty('--w')
  el.style.setProperty('--w', `${w}px`)
  if (el.frozenWidth !== undefined) el.style.setProperty('--x', `${el.frozenWidth - w}px`)
}

/** Sizes a slider value to its text. During a pointer drag on the slider of the row, the value keeps its start width and wider text covers the end of the slider. */
export const vSliderValue: ObjectDirective<Output> = {
  mounted(el) {
    fit(el)
    el.parentElement?.querySelector('input[type="range"]')?.addEventListener('pointerdown', () => {
      if (el.frozenWidth !== undefined) return
      el.frozenWidth = parseFloat(el.style.getPropertyValue('--w')) || textWidth(el)
      el.dataset.drag = ''
      const release = () => {
        removeEventListener('pointerup', release)
        removeEventListener('pointercancel', release)
        el.frozenWidth = undefined
        delete el.dataset.drag
        el.style.removeProperty('--x')
      }
      addEventListener('pointerup', release)
      addEventListener('pointercancel', release)
    })
  },
  updated: fit,
}
