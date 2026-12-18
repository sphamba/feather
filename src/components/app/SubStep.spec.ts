import { afterEach, expect, it } from 'vitest'
import { createApp, h, nextTick } from 'vue'
import SubStep from './SubStep.vue'

const apps: ReturnType<typeof createApp>[] = []

function mount(props: InstanceType<typeof SubStep>['$props']) {
  const host = document.createElement('div')
  const app = createApp({ render: () => h(SubStep, props, () => h('p', 'Body')) })
  app.mount(host)
  apps.push(app)
  return host.querySelector('details')!
}

afterEach(() => {
  apps.splice(0).forEach((app) => app.unmount())
  localStorage.clear()
})

it('shows the title, the summary and the state badge of a task', () => {
  const done = mount({ sub: 'mesh', title: 'Mesh', summary: '12 408 nodes', state: 'done' })
  expect(done.classList).toContain('task')
  expect(done.classList).toContain('done')
  expect(done.querySelector('summary b')!.textContent).toBe('Mesh, done')
  expect(done.querySelector('.sum')!.textContent).toBe('12 408 nodes')
  expect(done.querySelector('.badge')!.textContent).toBe('✓')
  expect(done.querySelector('svg path')!.getAttribute('d')).toMatch(/^M/)

  const failed = mount({ sub: 'checks', title: 'Checks', summary: '', state: 'failed' })
  expect(failed.querySelector('.badge')!.textContent).toBe('×')
  const outdated = mount({ sub: 'safety', title: 'Safety', summary: '', state: 'outdated' })
  expect(outdated.querySelector('.badge')!.textContent).toBe('!')
  const todo = mount({ sub: 'file', title: 'File', summary: '', state: 'not-done' })
  expect(todo.querySelector('.badge')).toBeNull()
})

it('shows an option with a neutral circle and no badge', () => {
  const option = mount({ sub: 'compute', title: 'Compute', summary: 'GPU off', warn: true })
  expect(option.classList).not.toContain('task')
  expect(option.querySelector('.badge')).toBeNull()
  expect(option.querySelector('summary b')!.textContent).toBe('Compute')
  expect(option.querySelector('.sum.warn')).not.toBeNull()
})

it('opens on the first visit when asked and keeps the open state of each substep', async () => {
  const display = mount({ sub: 'display', title: 'Display', summary: '', open: true })
  expect(display.open).toBe(true)
  expect(mount({ sub: 'export', title: 'Export', summary: '' }).open).toBe(false)

  display.open = false
  display.dispatchEvent(new Event('toggle'))
  await nextTick()
  expect(mount({ sub: 'display', title: 'Display', summary: '', open: true }).open).toBe(false)
})
