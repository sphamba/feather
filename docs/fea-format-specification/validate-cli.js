#!/usr/bin/env node
// SPDX-License-Identifier: MIT
// Usage: node validate-cli.js <file.fea>... Exit code 1 if a file has an error.
import { readFileSync } from 'node:fs'
import { unzipSync } from 'fflate'
import { validateStudy } from './validate.js'

const schema = JSON.parse(readFileSync(new URL('study.schema.json', import.meta.url), 'utf8'))
let failed = false
for (const path of process.argv.slice(2)) {
  let report
  try {
    report = await validateStudy(unzipSync(readFileSync(path)), schema)
  } catch (e) {
    report = { errors: [`the file is not a zip archive (${e.message})`], warnings: [] }
  }
  failed ||= report.errors.length > 0
  console.log(`${path}: ${report.errors.length ? 'not valid' : 'valid'}`)
  for (const text of report.errors) console.log(`  error: ${text}`)
  for (const text of report.warnings) console.log(`  warning: ${text}`)
}
process.exitCode = failed ? 1 : 0
