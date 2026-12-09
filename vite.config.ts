import { createHash } from 'node:crypto'
import { readdirSync, readFileSync } from 'node:fs'
import { fileURLToPath, URL } from 'node:url'
import { defineConfig, type Plugin } from 'vitest/config'
import vue from '@vitejs/plugin-vue'
import { contents, markdown } from './scripts/markdown.ts'

const isolationHeaders = {
  'Cross-Origin-Embedder-Policy': 'require-corp',
  'Cross-Origin-Opener-Policy': 'same-origin',
}

function serviceWorker(): Plugin {
  return {
    name: 'feather:service-worker',
    apply: 'build',
    enforce: 'post',
    generateBundle(_, bundle) {
      const hash = createHash('sha256')
      const files: string[] = []
      for (const file of Object.values(bundle)) {
        if (file.type === 'asset' && file.originalFileNames.some((n) => n.startsWith('assets/')))
          continue
        // The report loads MathJax on demand. The app does not precache it.
        if (
          file.type === 'chunk' &&
          file.moduleIds.every((id) => /node_modules\/@?mathjax\//.test(id))
        )
          continue
        files.push(file.fileName)
        hash.update(file.type === 'chunk' ? file.code : file.source)
      }
      for (const name of readdirSync('public')) {
        files.push(name)
        hash.update(readFileSync(`public/${name}`))
      }
      const source = readFileSync('src/sw.js', 'utf8')
        .replace('self.PRECACHE_VERSION', JSON.stringify(hash.digest('hex').slice(0, 16)))
        .replace('self.PRECACHE_FILES', JSON.stringify(files))
      this.emitFile({ type: 'asset', fileName: 'sw.js', source })
    },
  }
}

function specification(): Plugin {
  return {
    name: 'feather:specification',
    transformIndexHtml: {
      order: 'pre',
      handler(html, { filename }) {
        if (!filename.endsWith('fea_format_specification.html')) return
        const spec = markdown(
          'docs/reference/fea-format/README.md',
          'https://github.com/sphamba/feather/blob/main',
        )
        return html
          .replace('<!-- contents -->', contents(spec.headings))
          .replace('<!-- specification -->', spec.html)
      },
    },
  }
}

export default defineConfig({
  base: '/feather/',
  define: {
    __APP_VERSION__: JSON.stringify(JSON.parse(readFileSync('package.json', 'utf8')).version),
    __SOLVER_VERSION__: JSON.stringify(
      /^version = "(.+)"/m.exec(readFileSync('crates/core/Cargo.toml', 'utf8'))![1],
    ),
  },
  plugins: [vue(), specification(), serviceWorker()],
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
      '@wasm': fileURLToPath(new URL('./crates/core/pkg/feather_core.js', import.meta.url)),
      '@wasm-threads': fileURLToPath(
        new URL('./crates/core/pkg-threads/feather_core.js', import.meta.url),
      ),
    },
  },
  build: {
    rolldownOptions: {
      input: [
        'index.html',
        'validation_report.html',
        'fea_format_specification.html',
        ...(process.env.FEATHER_BENCH ? ['bench.html'] : []),
      ],
    },
  },
  server: {
    host: '0.0.0.0',
    headers: isolationHeaders,
    watch: { ignored: [`${import.meta.dirname}/target*/**`, `${import.meta.dirname}/.claude/**`] },
  },
  preview: { headers: isolationHeaders },
  worker: { format: 'es' },
  test: { environment: 'jsdom' },
})
