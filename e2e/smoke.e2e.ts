import { expect, test } from '@playwright/test'

const verdict = /^(Strong enough|Near the limit|Will break)\./

test('the example study meshes, solves and shows a verdict', async ({ page }) => {
  test.setTimeout(300_000)
  await page.goto('')
  await page.getByLabel('Select STL file').setInputFiles('assets/simple_bracket.fea')
  const results = page.getByRole('region', { name: 'Results' })
  await expect(results.getByText(verdict)).toBeVisible()
  const outdated = page.getByText('These results come from another solver version.')
  await expect(outdated).toBeHidden()
  await expect(page.getByRole('button', { name: /^Results, step 5 of 5, Done/ })).toBeVisible()

  await page.getByRole('button', { name: /^Solve, step 4 of 5/ }).click()
  await page.getByRole('button', { name: 'Regenerate mesh' }).click()
  await expect(page.getByRole('button', { name: 'Regenerate mesh' })).toBeEnabled({
    timeout: 120_000,
  })
  await expect(page.getByText(/^\d[\d ]* nodes, \d[\d ]* tetrahedr/)).toBeVisible()

  await page.getByRole('button', { name: 'Run simulation' }).click()
  await expect(results.getByText('Minimum safety factor')).toBeVisible({ timeout: 240_000 })
  await expect(results.getByText(verdict)).toBeVisible()
  await expect(outdated).toBeHidden()
})

test('a bad STL shows an error and the app stays usable', async ({ page }) => {
  await page.goto('')
  await page.getByLabel('Select STL file').setInputFiles({
    name: 'open.stl',
    mimeType: 'model/stl',
    buffer: Buffer.from(
      'solid open\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid open\n',
    ),
  })
  await expect(page.getByRole('alert')).toContainText('This file cannot be read')

  await page.getByRole('button', { name: 'Try an example' }).click()
  await expect(page.getByRole('button', { name: 'Replace' })).toBeVisible()
  await expect(page.getByRole('alert')).toBeHidden()
})

test('the example study optimizes the shape and gives an STL file', async ({ page }) => {
  test.setTimeout(900_000)
  await page.goto('')
  await page.getByLabel('Select STL file').setInputFiles('assets/simple_bracket.fea')
  const results = page.getByRole('region', { name: 'Results' })
  await expect(results.getByText(verdict)).toBeVisible()

  await page.getByRole('button', { name: /^Solve, step 4 of 5/ }).click()
  const advanced = page.locator('details', { has: page.locator('#mesh-size') })
  await advanced.getByText('Advanced', { exact: true }).click()
  const useDefault = advanced.getByRole('checkbox', { name: 'Use default' })
  if (await useDefault.isChecked()) await useDefault.uncheck()
  await page.getByLabel('Mesh size (mm)').fill('8')
  await page.getByLabel('Mesh size (mm)').press('Enter')
  await page.getByRole('button', { name: 'Run simulation' }).click()
  await expect(results.getByText('Minimum safety factor')).toBeVisible({ timeout: 240_000 })

  await results.getByText('Optimize', { exact: true }).click()
  await expect(results.getByRole('slider', { name: 'Volume to keep' })).toHaveValue('70')
  await results.getByRole('button', { name: 'Optimize shape' }).click()
  await expect(results.getByText(/Volume: .+cm³, was .+cm³\. Mass: .+g, was .+g\./)).toBeVisible({
    timeout: 600_000,
  })
  await expect(results.getByText(/same mass with .+ % infill|Less infill cannot/)).toBeVisible()
  const download = page.waitForEvent('download')
  await results.getByRole('button', { name: 'Download STL' }).click()
  expect((await download).suggestedFilename()).toMatch(/-optimized\.stl$/)
})
