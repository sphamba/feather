import { afterEach, expect, it, vi } from 'vitest'
import { createApp, h, nextTick, ref, withDirectives } from 'vue'
import { vSliderValue } from './slider-value'

afterEach(() => vi.restoreAllMocks())

function mount() {
  Range.prototype.getBoundingClientRect = function (this: Range) {
    return { width: 8 * this.startContainer.textContent!.length } as DOMRect
  }
  const text = ref('5 mm')
  const host = document.createElement('div')
  createApp({
    render: () =>
      h('div', { class: 'row' }, [
        h('input', { type: 'range' }),
        withDirectives(h('output', text.value), [[vSliderValue]]),
      ]),
  }).mount(host)
  const output = host.querySelector('output')!
  const width = (name: string) => output.style.getPropertyValue(name)
  return { text, input: host.querySelector('input')!, output, width }
}

it('keeps the start width during a pointer drag and sizes the value to its text after', async () => {
  const { text, input, output, width } = mount()
  expect(width('--w')).toBe('32px')

  input.dispatchEvent(new Event('pointerdown'))
  text.value = '-123.6 mm'
  await nextTick()
  expect([width('--w'), width('--x'), 'drag' in output.dataset]).toEqual(['72px', '-40px', true])
  text.value = '1 mm'
  await nextTick()
  expect(width('--x')).toBe('0px')

  window.dispatchEvent(new Event('pointerup'))
  expect([width('--w'), width('--x'), 'drag' in output.dataset]).toEqual(['32px', '', false])
})

it('sizes the value at once after a keyboard change', async () => {
  const { text, input, width } = mount()
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight' }))
  text.value = '12.0 mm'
  await nextTick()
  expect([width('--w'), width('--x')]).toEqual(['56px', ''])
})
