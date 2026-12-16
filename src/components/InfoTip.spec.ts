import { afterEach, expect, it } from 'vitest'
import { createApp, h, nextTick, type App } from 'vue'
import InfoTip from './InfoTip.vue'

const apps: App[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  apps.length = 0
})

function mount() {
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp({ render: () => h(InfoTip, { text: 'A short tip.' }) })
  apps.push(app)
  app.mount(host)
  const button = host.querySelector<HTMLButtonElement>('.info-tip')!
  const tip = document.getElementById(button.getAttribute('aria-describedby')!)!
  const shown = () => tip.style.display !== 'none'
  return { button, tip, shown }
}

const pointer = (type: string, pointerType: string) =>
  Object.assign(new Event(type, { bubbles: true }), { pointerType })

it('links the button to a hidden tooltip', () => {
  const { button, tip, shown } = mount()
  expect(tip.getAttribute('role')).toBe('tooltip')
  expect(tip.textContent!.trim()).toBe('A short tip.')
  expect(button.getAttribute('aria-label')).toBe('More information')
  expect(shown()).toBe(false)
})

it('shows on mouse hover and on focus, and Escape closes', async () => {
  const { button, shown } = mount()
  button.dispatchEvent(pointer('pointerenter', 'mouse'))
  await nextTick()
  expect(shown()).toBe(true)
  button.dispatchEvent(pointer('pointerleave', 'mouse'))
  await nextTick()
  expect(shown()).toBe(false)

  button.dispatchEvent(new FocusEvent('focus'))
  await nextTick()
  expect(shown()).toBe(true)
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await nextTick()
  expect(shown()).toBe(false)
})

it('stays after a tap and hides after a tap elsewhere', async () => {
  const { button, shown } = mount()
  button.dispatchEvent(pointer('pointerenter', 'touch'))
  button.click()
  await nextTick()
  expect(shown()).toBe(true)
  button.dispatchEvent(pointer('pointerleave', 'touch'))
  await nextTick()
  expect(shown()).toBe(true)
  document.body.dispatchEvent(pointer('pointerdown', 'touch'))
  await nextTick()
  expect(shown()).toBe(false)

  button.click()
  await nextTick()
  button.click()
  await nextTick()
  expect(shown()).toBe(false)
})

it('shows the slow-solve text with a clock', () => {
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp({ render: () => h(InfoTip, { clock: true }) })
  apps.push(app)
  app.mount(host)
  const button = host.querySelector<HTMLButtonElement>('.info-tip')!
  expect(button.querySelector('svg')).not.toBeNull()
  expect(
    document.getElementById(button.getAttribute('aria-describedby')!)!.textContent!.trim(),
  ).toBe('The solve takes about 10 times longer.')
})
