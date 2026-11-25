import { readFileSync } from 'node:fs'
import { initSync } from '@wasm'
import { createPinia, setActivePinia } from 'pinia'
import { beforeAll, expect, it } from 'vitest'
import { useGreeterStore } from './greeter'

beforeAll(() => {
  initSync({ module: readFileSync('crates/core/pkg/feather_core_bg.wasm') })
  setActivePinia(createPinia())
})

it('greets through WASM', () => {
  const greeter = useGreeterStore()
  greeter.name = 'Feather'
  expect(greeter.greeting).toBe('Hello, Feather!')
})
