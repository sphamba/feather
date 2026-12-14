import { afterEach, expect, it, vi } from 'vitest'
import { createApp, h, nextTick, withDirectives } from 'vue'
import { vFold } from './storage'

function mount(key: string, arg?: string) {
  const host = document.createElement('div')
  const app = createApp({
    render: () => withDirectives(h('details', [h('summary', 'Fold')]), [[vFold, key, arg]]),
  })
  app.mount(host)
  return { app, details: host.querySelector('details')! }
}

afterEach(() => {
  vi.restoreAllMocks()
  localStorage.clear()
})

it('keeps the open state of each fold, closed on the first visit', async () => {
  const first = mount('physics')
  expect(first.details.open).toBe(false)
  first.details.open = true
  first.details.dispatchEvent(new Event('toggle'))
  first.app.unmount()
  expect(mount('physics').details.open).toBe(true)
  expect(mount('compute').details.open).toBe(false)
  await nextTick()
})

it('opens a fold with the open argument on the first visit and then keeps its state', () => {
  const first = mount('mesh', 'open')
  expect(first.details.open).toBe(true)
  first.details.open = false
  first.details.dispatchEvent(new Event('toggle'))
  first.app.unmount()
  expect(mount('mesh', 'open').details.open).toBe(false)
  expect(mount('safety', 'open').details.open).toBe(true)
})

it('works when the browser storage is not available', () => {
  vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
    throw new Error('blocked')
  })
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
    throw new Error('blocked')
  })
  const { details } = mount('physics')
  expect(details.open).toBe(false)
  details.open = true
  expect(() => details.dispatchEvent(new Event('toggle'))).not.toThrow()
  expect(details.open).toBe(true)
})
