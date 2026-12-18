import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import TurnControls from './TurnControls.vue'

const mounted: { app: App; host: HTMLElement }[] = []

afterEach(() => {
  for (const { app, host } of mounted) {
    app.unmount()
    host.remove()
  }
  mounted.length = 0
})

it('shows and clamps the angle, then emits the selected axis and angle', async () => {
  const turn = vi.fn<(axis: 0 | 1 | 2, degrees: number) => void>()
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp(TurnControls, { onTurn: turn })
  mounted.push({ app, host })
  app.mount(host)

  const input = host.querySelector<HTMLInputElement>('input[type="number"]')!
  expect(input.value).toBe('90')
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
})
