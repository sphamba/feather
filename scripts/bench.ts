// Benchmark harness of the acceleration study. Refer to docs/development/benchmarks.md.
import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { createServer, type Server } from 'node:http'
import { homedir, tmpdir } from 'node:os'
import { extname, join, normalize, resolve } from 'node:path'
import { parseArgs } from 'node:util'

const root = resolve(import.meta.dirname, '..')
const chrome = join(
  homedir(),
  '.cache/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-linux64/chrome-headless-shell',
)
const cases = ['E', 'EL', 'P', 'PL', 'PLC']
const sizes = ['3.5k', '5k', '20k', '50k', '100k', '200k']

type Record = { [key: string]: unknown; total: number; phases: { [phase: string]: number } }

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: {
    cases: { type: 'string', default: cases.join(',') },
    sizes: { type: 'string', default: sizes.join(',') },
    threads: { type: 'string', default: '1,8' },
    runs: { type: 'string', default: '3' },
    'long-run': { type: 'string', default: '120' },
    variant: { type: 'string', default: 'baseline' },
    tangent: { type: 'string', default: 'cpu' },
    solver: { type: 'string', default: 'cpu' },
    out: { type: 'string', default: 'perf/results' },
    lock: { type: 'string', default: process.env.FEATHER_LOCK ?? '/tmp/feather-bench.lock' },
    chrome: { type: 'string', default: chrome },
  },
})
const [command, ...files] = positionals
if (!['cpu', 'f32', 'mixed'].includes(values.tangent))
  throw new Error('Use --tangent cpu, f32 or mixed.')
if (!['cpu', 'mixed', 'f32'].includes(values.solver))
  throw new Error('Use --solver cpu, mixed or f32.')
const gpu = values.tangent !== 'cpu' || values.solver !== 'cpu'
const variant = [
  values.variant,
  ...(values.tangent === 'cpu' ? [] : [values.tangent]),
  ...(values.solver === 'cpu' ? [] : [`solver-${values.solver}`]),
].join('-')
const commit = execFileSync('git', ['rev-parse', '--short', 'HEAD'], { cwd: root })
  .toString()
  .trim()

function readRecords(file: string): Record[] {
  return readFileSync(file, 'utf8')
    .split('\n')
    .filter(Boolean)
    .map((line) => JSON.parse(line) as Record)
}

function runNative(output: string, kase: string, size: string, threads: string) {
  const result = spawnSync(
    'flock',
    [
      values.lock,
      'cargo',
      'test',
      '-q',
      '--release',
      '-p',
      'feather-core',
      '--features',
      gpu ? 'threads,gpu' : 'threads',
      '--test',
      'api',
      'bench_case',
      '--',
      '--ignored',
    ],
    {
      cwd: root,
      stdio: ['ignore', 'ignore', 'inherit'],
      env: {
        ...process.env,
        FEATHER_CASE: kase,
        FEATHER_SIZE: size,
        FEATHER_THREADS: threads,
        FEATHER_VARIANT: values.variant,
        FEATHER_TANGENT: values.tangent,
        FEATHER_SOLVER: values.solver,
        FEATHER_OUT: output,
      },
    },
  )
  if (result.status !== 0) throw new Error(`The native run ${kase} ${size} ${threads} failed.`)
}

function runBrowser(output: string, kase: string, size: string, threads: string) {
  const result = spawnSync(
    'flock',
    [
      values.lock,
      process.execPath,
      join(root, 'scripts/bench.ts'),
      'browser-run',
      output,
      kase,
      size,
      threads,
      '--variant',
      values.variant,
      '--tangent',
      values.tangent,
      '--solver',
      values.solver,
      '--chrome',
      values.chrome,
    ],
    { cwd: root, stdio: 'inherit' },
  )
  if (result.status !== 0) throw new Error(`The browser run ${kase} ${size} ${threads} failed.`)
}

const types: { [extension: string]: string } = {
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.wasm': 'application/wasm',
  '.json': 'application/json',
  '.svg': 'image/svg+xml',
}

function serve(directory: string): Promise<Server> {
  const server = createServer((request, response) => {
    const path = normalize(decodeURIComponent(new URL(request.url ?? '/', 'http://x').pathname))
    const file = join(directory, path.replace(/^\/feather\//, '/'))
    if (!file.startsWith(directory) || !existsSync(file)) {
      response.writeHead(404).end()
      return
    }
    response.writeHead(200, {
      'Content-Type': types[extname(file)] ?? 'application/octet-stream',
      'Cross-Origin-Opener-Policy': 'same-origin',
      'Cross-Origin-Embedder-Policy': 'require-corp',
    })
    response.end(readFileSync(file))
  })
  return new Promise((done) => server.listen(0, '127.0.0.1', () => done(server)))
}

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms))

async function browserRun(output: string, kase: string, size: string, threads: string) {
  const dist = join(root, 'dist')
  if (!existsSync(join(dist, 'bench.html')))
    throw new Error('Build first: FEATHER_BENCH=1 pnpm build')
  const server = await serve(dist)
  const address = server.address()
  if (!address || typeof address === 'string') throw new Error('The server did not start.')
  const profile = process.env.FEATHER_PROFILE ?? mkdtempSync(join(tmpdir(), 'feather-bench-'))
  const port = 9300 + Math.floor(Math.random() * 600)
  const env = { ...process.env }
  delete env.DISPLAY
  const browser = spawn(
    values.chrome,
    [
      '--enable-unsafe-webgpu',
      '--use-angle=vulkan',
      '--enable-features=Vulkan',
      '--disable-vulkan-surface',
      `--remote-debugging-port=${port}`,
      `--user-data-dir=${profile}`,
      'about:blank',
    ],
    { stdio: 'ignore', env },
  )
  try {
    let socketUrl: string | undefined
    for (let attempt = 0; attempt < 100 && !socketUrl; attempt++) {
      try {
        const targets = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()) as {
          type: string
          webSocketDebuggerUrl: string
        }[]
        socketUrl = targets.find((target) => target.type === 'page')?.webSocketDebuggerUrl
      } catch {
        await sleep(200)
      }
    }
    if (!socketUrl) throw new Error('The browser did not start.')
    const version = (await (await fetch(`http://127.0.0.1:${port}/json/version`)).json()) as {
      Browser: string
    }
    const socket = new WebSocket(socketUrl)
    await new Promise((done) => socket.addEventListener('open', done))
    const pending = new Map<number, (value: unknown) => void>()
    socket.addEventListener('message', (message) => {
      const data = JSON.parse(String(message.data)) as { id?: number; result?: unknown }
      if (data.id) pending.get(data.id)?.(data.result)
    })
    let id = 0
    const send = (method: string, params = {}) =>
      new Promise<unknown>((done) => {
        pending.set(++id, done)
        socket.send(JSON.stringify({ id, method, params }))
      })
    const evaluate = async (expression: string) =>
      ((await send('Runtime.evaluate', { expression })) as { result?: { value?: string } }).result
        ?.value ?? ''
    const query = new URLSearchParams({
      case: kase,
      size,
      threads,
      tangent: values.tangent,
      solver: values.solver,
    })
    await send('Page.navigate', {
      url: `http://127.0.0.1:${address.port}/feather/bench.html?${query}`,
    })
    let text = ''
    while (!text) {
      await sleep(500)
      text = await evaluate("document.getElementById('out')?.textContent ?? ''")
    }
    socket.close()
    const result = JSON.parse(text) as Record & {
      error?: string
      isolated?: boolean
      gpu?: unknown
    }
    if (result.error) throw new Error(result.error)
    if (!result.isolated) throw new Error('The page is not cross-origin isolated.')
    const { isolated: _, ...record } = result
    console.error(`gpu adapter ${JSON.stringify(record.gpu)}`)
    appendFileSync(
      output,
      `${JSON.stringify({ platform: 'browser', variant, commit, tangent: values.tangent, solver: values.solver, browser: version.Browser, ...record })}\n`,
    )
  } finally {
    browser.kill()
    server.close()
    await sleep(500)
    if (!process.env.FEATHER_PROFILE) rmSync(profile, { recursive: true, force: true })
  }
}

function minimum(records: Record[], key: (record: Record) => number | undefined) {
  const numbers = records.map(key).filter((value) => value !== undefined)
  return numbers.length ? Math.min(...numbers) : undefined
}

const groupKey = (record: Record) =>
  `${record.platform} ${record.case} ${record.size} ${record.threads}`

function groups(records: Record[]) {
  const map = new Map<string, Record[]>()
  for (const record of records)
    map.set(groupKey(record), [...(map.get(groupKey(record)) ?? []), record])
  return map
}

const format = (value: number | undefined, digits = 3) =>
  value === undefined ? '-' : value.toFixed(digits)
const checks = ['dof', 'newton', 'pcg', 'max_displacement', 'max_von_mises', 'max_plastic_strain']

function compare(before: Record[], after: Record[]) {
  const afterGroups = groups(after)
  for (const [key, first] of groups(before)) {
    const second = afterGroups.get(key)
    if (!second) continue
    console.log(`\n## ${key} (runs ${first.length} / ${second.length})\n`)
    console.log('| Phase | A (s) | B (s) | B / A | Noise A |')
    console.log('| --- | --- | --- | --- | --- |')
    const phases = [
      ...new Set([...first, ...second].flatMap((record) => Object.keys(record.phases))),
    ]
    for (const phase of [...phases, 'mesh', 'solve', 'total']) {
      const pick = (record: Record) =>
        phase in record.phases ? record.phases[phase] : (record[phase] as number | undefined)
      const a = minimum(first, pick)
      const b = minimum(second, pick)
      const largest = Math.max(...first.map((record) => pick(record) ?? 0))
      const noise = a ? `${(((largest - a) / a) * 100).toFixed(1)} %` : '-'
      console.log(
        `| ${phase} | ${format(a)} | ${format(b)} | ${a && b ? format(b / a) : '-'} | ${noise} |`,
      )
    }
    console.log('\n| Check | A | B | Relative difference |')
    console.log('| --- | --- | --- | --- |')
    for (const check of checks) {
      const a = first[0]?.[check] as number | undefined
      const b = second[0]?.[check] as number | undefined
      const difference =
        a !== undefined && b !== undefined && a !== 0 ? (b - a) / Math.abs(a) : undefined
      console.log(
        `| ${check} | ${a ?? '-'} | ${b ?? '-'} | ${difference === undefined ? '-' : difference.toExponential(2)} |`,
      )
    }
  }
}

async function matrix(platform: 'native' | 'browser') {
  const directory = resolve(values.out)
  mkdirSync(directory, { recursive: true })
  const output = join(directory, `${platform}-${variant}.jsonl`)
  for (const kase of values.cases.split(',')) {
    if (values.tangent !== 'cpu' && kase === 'E') {
      console.error('Case E is linear and has no Newton tangent. The GPU tangent run skips it.')
      continue
    }
    for (const size of values.sizes.split(','))
      for (const threads of values.threads.split(','))
        for (let run = 0; run < Number(values.runs); run++) {
          if (platform === 'native') runNative(output, kase, size, threads)
          else runBrowser(output, kase, size, threads)
          const seconds = readRecords(output).at(-1)!.total
          console.error(
            `${platform} ${kase} ${size} ${threads} run ${run + 1}: ${seconds.toFixed(1)} s`,
          )
          if (seconds > Number(values['long-run'])) break
        }
  }
}

if (command === 'native' || command === 'browser') await matrix(command)
else if (command === 'browser-run' && files.length === 4)
  await browserRun(...(files as [string, string, string, string]))
else if (command === 'compare' && files.length === 2)
  compare(readRecords(files[0]!), readRecords(files[1]!))
else {
  console.error(`Usage:
  node scripts/bench.ts native|browser [--cases E,PL] [--sizes 3.5k,20k] [--threads 1,8] [--runs 3] [--variant baseline] [--tangent cpu|f32|mixed] [--solver cpu|mixed|f32] [--out perf/results]
  node scripts/bench.ts compare before.jsonl after.jsonl`)
  process.exit(1)
}
