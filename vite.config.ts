import { createHash } from 'node:crypto'
import { readdirSync, readFileSync } from 'node:fs'
import { fileURLToPath, URL } from 'node:url'
import { defineConfig, type Plugin } from 'vitest/config'
import vue from '@vitejs/plugin-vue'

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

export default defineConfig({
  base: '/feather/',
  plugins: [vue(), serviceWorker()],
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
      input: ['index.html', 'validation_report.html', 'fea_format_specification.html'],
    },
  },
  server: { host: '0.0.0.0', headers: isolationHeaders },
  preview: { headers: isolationHeaders },
  worker: { format: 'es' },
  test: { environment: 'jsdom' },
})
