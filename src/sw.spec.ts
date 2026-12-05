// @vitest-environment node
import { existsSync, readFileSync } from 'node:fs'
import { build, type Rollup } from 'vite'
import { expect, it } from 'vitest'

it('precaches the app and both WebAssembly packages but not the examples', async () => {
  const output = (await build({
    logLevel: 'silent',
    build: { write: false },
  })) as Rollup.RollupOutput
  const sw = output.output.find((file) => file.fileName === 'sw.js') as Rollup.OutputAsset
  const files: string[] = JSON.parse(String(sw.source).match(/const FILES = (\[.*\])/)![1]!)

  expect(files).toContain('index.html')
  expect(files).toContain('validation_report.html')
  expect(files).toContain('fea_format_specification.html')
  expect(files).toContain('manifest.webmanifest')
  expect(files.filter((f) => f.endsWith('.wasm'))).toHaveLength(2)
  expect(files.some((f) => f.includes('workerHelpers'))).toBe(true)
  expect(files.some((f) => f.includes('core.worker'))).toBe(true)
  expect(files.some((f) => f.endsWith('.woff2'))).toBe(true)
  expect(files.some((f) => f.endsWith('.stl'))).toBe(false)
  const spec = output.output.find((file) => file.fileName === 'fea_format_specification.html')
  const page = String((spec as Rollup.OutputAsset).source)
  expect(page).toContain('<a href="#7-links-between-the-files">')
  expect(page).toContain('<h2 id="7-links-between-the-files">')
  expect(page).toContain('<figure><svg class="figure"')
  expect(page).not.toContain('<!-- specification -->')
  const emitted = output.output.map((file) => file.fileName)
  for (const file of files.filter((f) => f.startsWith('assets/'))) expect(emitted).toContain(file)
})

it('has an installable manifest under the deploy base', () => {
  const manifest = JSON.parse(readFileSync('public/manifest.webmanifest', 'utf8'))
  expect(manifest).toMatchObject({
    start_url: '/feather/',
    scope: '/feather/',
    display: 'standalone',
  })
  expect(manifest.icons.map((icon: { sizes: string }) => icon.sizes)).toEqual(
    expect.arrayContaining(['192x192', '512x512']),
  )
  for (const icon of manifest.icons) expect(existsSync(`public/${icon.src}`)).toBe(true)
})
