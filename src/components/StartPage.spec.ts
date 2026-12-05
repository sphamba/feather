import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { answerConfirm, confirmRequest, nextConfirm } from '@/dialog'
import { useProjectStore } from '@/stores/project'
import StartPage from './StartPage.vue'

const apps: App[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  apps.length = 0
  document.body.replaceChildren()
  vi.useRealTimers()
  vi.restoreAllMocks()
})

function mount(part: { name: string } | null = null) {
  setActivePinia(createPinia())
  const p = useProjectStore()
  Object.defineProperty(p, 'part', { configurable: true, value: part })
  const onOpen = vi.fn<() => void>()
  const host = document.body.appendChild(document.createElement('div'))
  const app = createApp(StartPage, { onOpen })
  apps.push(app)
  app.mount(host)
  return { p, host, onOpen }
}

function dragEvent(type: string, files: File[] = []) {
  const event = new Event(type, { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'dataTransfer', { value: { files } })
  return event
}

it('opens a dropped file and shows the release state while a file is over the page', async () => {
  const { p, host } = mount()
  const importFile = vi.spyOn(p, 'importFile').mockResolvedValue(undefined)
  const page = host.querySelector('.page')!
  const file = new File(['solid'], 'part.stl')

  page.dispatchEvent(dragEvent('dragenter'))
  await nextTick()
  expect(host.querySelector('.drop')!.classList).toContain('over')
  expect(host.querySelector('#drop-title')!.textContent).toBe('Release to open the part')

  page.dispatchEvent(dragEvent('drop', [file]))
  await nextTick()
  expect(importFile).toHaveBeenCalledWith(file)
  expect(host.querySelector('.drop')!.classList).not.toContain('over')
})

it('opens the selected file', () => {
  const { p, host } = mount()
  const importFile = vi.spyOn(p, 'importFile').mockResolvedValue(undefined)
  const input = host.querySelector<HTMLInputElement>('.drop input[type="file"]')!
  const file = new File(['solid'], 'part.stl')
  Object.defineProperty(input, 'files', { value: [file] })

  input.dispatchEvent(new Event('change'))
  expect(input.accept).toBe('.stl,.fea')
  expect(importFile).toHaveBeenCalledWith(file)
})

it('runs the refine demo with a progress bar', async () => {
  vi.useFakeTimers()
  const { host } = mount()
  const button = host.querySelector<HTMLButtonElement>('.refine button')!
  const image = host.querySelector<HTMLImageElement>('.scene img')!
  expect(image.src).toContain('bracket-results')

  button.click()
  await nextTick()
  const bar = host.querySelector('[role="progressbar"]')!
  expect(button.disabled).toBe(true)
  expect(host.querySelector('.progress span')!.textContent).toBe('Meshing')
  expect(bar.getAttribute('aria-valuenow')).toBe('0')
  expect(image.src).toContain('bracket-mesh')

  await vi.advanceTimersByTimeAsync(140 * 10)
  expect(host.querySelector('.progress span')!.textContent).toBe('Solving')
  expect(bar.getAttribute('aria-valuenow')).toBe('45')
  expect(image.src).toContain('bracket-loads')

  await vi.runAllTimersAsync()
  expect(host.querySelector('[role="progressbar"]')).toBeNull()
  expect(button.disabled).toBe(false)
  expect(image.src).toContain('bracket-results')
})

it('shows the empty state with no saved study', () => {
  const { host } = mount()
  expect(host.querySelector('.study')).toBeNull()
  expect(host.querySelector('.empty')!.textContent).toContain('No studies yet')
  expect(host.querySelector('.studies footer')!.textContent).toContain('Saved in this browser only')
})

it('opens, downloads and deletes the saved study', async () => {
  const { p, host, onOpen } = mount({ name: 'bracket.stl' })
  const bytes = new Uint8Array([1, 2])
  vi.spyOn(p, 'exportStudy').mockResolvedValue(bytes)
  const deleteStudy = vi.spyOn(p, 'deleteStudy').mockResolvedValue()
  URL.createObjectURL = () => 'blob:study'
  URL.revokeObjectURL = () => {}
  const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    expect(this.download).toBe('bracket.fea')
  })

  host.querySelector<HTMLButtonElement>('.study .name')!.click()
  expect(onOpen).toHaveBeenCalledOnce()

  host.querySelector<HTMLButtonElement>('[aria-label="Download bracket.fea"]')!.click()
  await vi.waitFor(() => expect(click).toHaveBeenCalledOnce())

  host.querySelector<HTMLButtonElement>('[aria-label="Delete bracket"]')!.click()
  expect(confirmRequest.value?.title).toBe('Delete bracket?')
  answerConfirm(false)
  nextConfirm()
  await nextTick()
  expect(deleteStudy).not.toHaveBeenCalled()

  host.querySelector<HTMLButtonElement>('[aria-label="Delete bracket"]')!.click()
  await vi.waitFor(() => expect(confirmRequest.value).not.toBeNull())
  answerConfirm(true)
  nextConfirm()
  await vi.waitFor(() => expect(deleteStudy).toHaveBeenCalledOnce())
})
