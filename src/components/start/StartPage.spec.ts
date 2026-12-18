import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createApp, nextTick, type App } from 'vue'
import { answerConfirm, confirmRequest, nextConfirm } from '@/ui/dialog'
import type { StudyRecord } from '@/study/storage'
import { useProjectStore } from '@/stores/project'
import StartPage from './StartPage.vue'

// jsdom never matches :popover-open, so its default style hides every popover.
document.head.append(
  Object.assign(document.createElement('style'), { textContent: '[popover] { display: block }' }),
)

const apps: App[] = []

afterEach(() => {
  for (const app of apps) app.unmount()
  apps.length = 0
  document.body.replaceChildren()
  vi.useRealTimers()
  vi.restoreAllMocks()
})

function mount(part: { name: string } | null = null, loading = false) {
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      observe() {}
      disconnect() {}
    },
  )
  setActivePinia(createPinia())
  const p = useProjectStore()
  Object.defineProperty(p, 'part', { configurable: true, value: part })
  p.studiesLoading = loading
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

it('shows the studies loading state, a live example host and the footer', async () => {
  vi.useFakeTimers({ now: new Date(2028, 0, 1) })
  const { p, host } = mount(null, true)
  expect(host.querySelector('.studies [role="status"]')!.textContent).toBe('Loading studies…')
  expect(host.querySelector('.scene img')).toBeNull()
  expect(host.querySelector('.foot')!.textContent).toContain(
    '© 2026-2028 Son Pham-Ba and contributors',
  )

  p.studiesLoading = false
  await nextTick()
  expect(host.querySelector('.studies [role="status"]')).toBeNull()
  expect(host.querySelector('.empty')!.textContent).toContain('No studies yet')
})

it('shows the empty state with no saved study', () => {
  const { host } = mount()
  expect(host.querySelector('.study')).toBeNull()
  expect(host.querySelector('.empty')!.textContent).toContain('No studies yet')
  expect(host.querySelector('.studies footer')!.textContent).toContain('Saved in this browser only')
  expect(host.querySelector('.studies footer')!.textContent).not.toContain(' of ')
})

it('shows the browser storage of the app and the quota in the footer', async () => {
  Object.defineProperty(navigator, 'storage', {
    configurable: true,
    value: { estimate: async () => ({ usage: 120_000_000, quota: 9.8e9 }) },
  })
  const { host } = mount()
  await vi.waitFor(() =>
    expect(host.querySelector('.studies footer span')!.textContent).toBe(
      'Saved in this browser only · 120 MB of 9.8 GB',
    ),
  )
  Reflect.deleteProperty(navigator, 'storage')
})

const record = (id: string, name: string, date: number, safety: number | null): StudyRecord => ({
  id,
  name,
  date,
  thumbnail: '',
  summary: {
    meta: 'PLA · 100 % infill',
    supports: '1 support',
    loads: safety === null ? 'No load' : '10 N',
    cause: safety === null ? 'Add a load to solve' : 'Material yields first',
    failed: safety !== null && safety < 1,
    safety,
  },
})

it('sorts the studies and opens, downloads, duplicates, renames and deletes a study', async () => {
  const { p, host, onOpen } = mount()
  p.studies = [
    record('a', 'bracket', 3, 2),
    record('b', 'arm', 2, null),
    record('c', 'clip', 1, 0.5),
  ]
  await nextTick()
  const names = () =>
    [...host.querySelectorAll('.study .name')].map((name) => name.textContent!.trim())
  const sortBy = async (value: string) => {
    const select = host.querySelector<HTMLSelectElement>('[aria-label="Sort studies"]')!
    select.value = value
    select.dispatchEvent(new Event('change'))
    await nextTick()
  }
  expect(host.querySelector('.studies small')!.textContent).toBe('3')
  expect(names()).toEqual(['bracket', 'arm', 'clip'])
  await sortBy('safety')
  expect(names()).toEqual(['clip', 'bracket', 'arm'])
  await sortBy('name')
  expect(names()).toEqual(['arm', 'bracket', 'clip'])
  const rows = host.querySelectorAll('.study')
  expect(rows[0]!.querySelector('.sf')!.textContent).toContain('Not solved')
  expect(rows[0]!.querySelector('.cause')!.textContent).toBe('Add a load to solve')
  expect(rows[2]!.querySelector('.sf')!.classList).toContain('low')

  const openStudy = vi.spyOn(p, 'openStudy').mockImplementation(async (id) => void (p.studyId = id))
  rows[0]!.querySelector<HTMLButtonElement>('.name')!.click()
  await vi.waitFor(() => expect(onOpen).toHaveBeenCalledOnce())
  expect(openStudy).toHaveBeenCalledWith('b')

  vi.spyOn(p, 'studyFile').mockResolvedValue(new Uint8Array([1, 2]))
  URL.createObjectURL = () => 'blob:study'
  URL.revokeObjectURL = () => {}
  const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    expect(this.download).toBe('arm.fea')
  })
  host.querySelector<HTMLButtonElement>('[aria-label="Download arm.fea"]')!.click()
  await vi.waitFor(() => expect(click).toHaveBeenCalledOnce())

  const more = host.querySelector<HTMLButtonElement>('[aria-label="More actions for arm"]')!
  const key = (target: Element, key: string) =>
    target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }))
  const item = (label: string) =>
    [...host.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].find((button) =>
      button.textContent!.includes(label),
    )!
  key(more, 'ArrowDown')
  await vi.waitFor(() => expect(document.activeElement).toBe(item('Duplicate')))
  expect(more.getAttribute('aria-expanded')).toBe('true')
  key(document.activeElement!, 'End')
  expect(document.activeElement).toBe(item('Delete'))
  key(document.activeElement!, 'ArrowDown')
  expect(document.activeElement).toBe(item('Duplicate'))
  key(document.activeElement!, 'Escape')
  await nextTick()
  expect(host.querySelector('[role="menu"]')).toBeNull()
  expect(document.activeElement).toBe(more)

  const duplicate = vi.spyOn(p, 'duplicateStudy').mockResolvedValue()
  more.click()
  await nextTick()
  item('Duplicate').click()
  expect(duplicate).toHaveBeenCalledWith('b')

  const rename = vi.spyOn(p, 'renameStudy').mockResolvedValue()
  for (const [answer, calls] of [
    ['Escape', 0],
    ['Enter', 1],
  ] as const) {
    more.click()
    await nextTick()
    item('Rename').click()
    await vi.waitFor(() => expect(document.activeElement).toBe(host.querySelector('.rename')))
    ;(document.activeElement as HTMLInputElement).value = 'lever'
    key(document.activeElement!, answer)
    await vi.waitFor(() => expect(document.activeElement!.textContent!.trim()).toBe('arm'))
    expect(rename).toHaveBeenCalledTimes(calls)
  }
  expect(rename).toHaveBeenCalledWith('b', 'lever')

  const deleteStudy = vi.spyOn(p, 'deleteStudy').mockResolvedValue()
  for (const answer of [false, true]) {
    more.click()
    await nextTick()
    item('Delete').click()
    await vi.waitFor(() => expect(confirmRequest.value?.title).toBe('Delete arm?'))
    answerConfirm(answer)
    nextConfirm()
    await nextTick()
  }
  await vi.waitFor(() => expect(deleteStudy).toHaveBeenCalledOnce())
  expect(deleteStudy).toHaveBeenCalledWith('b')
})

it('downloads a renamed study with the new name', async () => {
  const { p, host } = mount()
  p.studies = [record('a', 'arm', 1, null)]
  vi.spyOn(p, 'renameStudy').mockImplementation(async (id, name) => {
    p.studies = p.studies.map((study) => (study.id === id ? { ...study, name } : study))
  })
  vi.spyOn(p, 'studyFile').mockResolvedValue(new Uint8Array([1, 2]))
  URL.createObjectURL = () => 'blob:study'
  URL.revokeObjectURL = () => {}
  const names: string[] = []
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    names.push(this.download)
  })
  await nextTick()
  host.querySelector<HTMLButtonElement>('[aria-label="More actions for arm"]')!.click()
  await nextTick()
  host.querySelector<HTMLButtonElement>('[role="menuitem"]:nth-child(2)')!.click()
  await vi.waitFor(() => expect(host.querySelector('.rename')).not.toBeNull())
  const input = host.querySelector<HTMLInputElement>('.rename')!
  input.value = 'lever'
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }))
  await vi.waitFor(() =>
    expect(host.querySelector('.study .name')!.textContent!.trim()).toBe('lever'),
  )

  host.querySelector<HTMLButtonElement>('[aria-label="Download lever.fea"]')!.click()
  host.querySelector<HTMLButtonElement>('[aria-label="More actions for lever"]')!.click()
  await nextTick()
  ;[...host.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')]
    .find((button) => button.textContent!.includes('Download .fea'))!
    .click()
  await vi.waitFor(() => expect(names).toEqual(['lever.fea', 'lever.fea']))
})
