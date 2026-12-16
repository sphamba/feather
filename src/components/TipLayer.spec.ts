import { expect, it } from 'vitest'
import { createApp, h, nextTick } from 'vue'
import TipLayer from './TipLayer.vue'

it('shows the data-tip text of the hovered element and hides it after a press', async () => {
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp({
    render: () => [h('button', { 'data-tip': 'A reason.' }, [h('span', 'Go')]), h(TipLayer)],
  })
  app.mount(host)
  const tip = host.querySelector<HTMLElement>('[role="tooltip"]')!
  const button = host.querySelector('button')!

  host.querySelector('span')!.dispatchEvent(new Event('pointerover', { bubbles: true }))
  await nextTick()
  expect(tip.textContent!.trim()).toBe('A reason.')
  expect(button.getAttribute('aria-describedby')).toBe(tip.id)

  button.dispatchEvent(new Event('pointerdown', { bubbles: true }))
  await nextTick()
  expect(tip.textContent!.trim()).toBe('')
  expect(button.hasAttribute('aria-describedby')).toBe(false)
  app.unmount()
})
