import { afterAll, afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { askConfirm } from '@/ui/dialog'
import AppDialog from './AppDialog.vue'

const apps: App[] = []
const hosts: HTMLElement[] = []
const originalShowModal = HTMLDialogElement.prototype.showModal
const originalClose = HTMLDialogElement.prototype.close

beforeEach(() => {
  Object.defineProperties(HTMLDialogElement.prototype, {
    showModal: {
      configurable: true,
      writable: true,
      value: function (this: HTMLDialogElement) {
        this.open = true
      },
    },
    close: {
      configurable: true,
      writable: true,
      value: function (this: HTMLDialogElement) {
        this.open = false
        this.dispatchEvent(new Event('close'))
      },
    },
  })
})

afterEach(() => {
  for (const app of apps) app.unmount()
  for (const host of hosts) host.remove()
  apps.length = 0
  hosts.length = 0
  document.body.innerHTML = ''
})

afterAll(() => {
  Object.defineProperties(HTMLDialogElement.prototype, {
    showModal: { configurable: true, writable: true, value: originalShowModal },
    close: { configurable: true, writable: true, value: originalClose },
  })
})

function render() {
  const host = document.createElement('div')
  document.body.append(host)
  hosts.push(host)
  const app = createApp(AppDialog)
  apps.push(app)
  app.mount(host)
  const previous = document.createElement('button')
  previous.textContent = 'Previous'
  document.body.append(previous)
  previous.focus()
  return { host, previous }
}

function button(host: HTMLElement, text: string) {
  return Array.from(host.querySelectorAll('button')).find(
    (candidate) => candidate.textContent?.trim() === text,
  )!
}

async function waitForOpen(host: HTMLElement) {
  await nextTick()
  await vi.waitFor(() => expect(host.querySelector('dialog')!.open).toBe(true))
}

it('resolves true on confirm and returns focus', async () => {
  const { host, previous } = render()
  const answer = askConfirm({ title: 'Delete', text: 'Delete the study.', confirm: 'Delete study' })
  await waitForOpen(host)
  expect((document.activeElement as HTMLButtonElement).textContent?.trim()).toBe('Cancel')

  button(host, 'Delete study').click()
  await expect(answer).resolves.toBe(true)
  await nextTick()
  expect(host.querySelector('dialog')!.open).toBe(false)
  expect(document.activeElement).toBe(previous)
})

it('resolves false on Cancel', async () => {
  const { host } = render()
  const answer = askConfirm({ title: 'Delete', text: 'Delete the study.', confirm: 'Delete' })
  await waitForOpen(host)
  button(host, 'Cancel').click()
  await expect(answer).resolves.toBe(false)
})

it('resolves false on Escape', async () => {
  const { host } = render()
  const answer = askConfirm({ title: 'Delete', text: 'Delete the study.', confirm: 'Delete' })
  await waitForOpen(host)
  host.querySelector('dialog')!.dispatchEvent(new Event('cancel', { cancelable: true }))
  await expect(answer).resolves.toBe(false)
})

it('queues a second request until the first dialog closes', async () => {
  const { host } = render()
  const first = askConfirm({ title: 'First', text: 'First request.', confirm: 'OK' })
  const second = askConfirm({ title: 'Second', text: 'Second request.', confirm: 'OK' })
  await waitForOpen(host)
  expect(host.textContent).toContain('First request.')

  button(host, 'OK').click()
  await expect(first).resolves.toBe(true)
  await waitForOpen(host)
  expect(host.textContent).toContain('Second request.')
  button(host, 'Cancel').click()
  await expect(second).resolves.toBe(false)
})
