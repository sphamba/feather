import { fileURLToPath, URL } from 'node:url'
import { defineConfig } from 'vitest/config'
import vue from '@vitejs/plugin-vue'

export default defineConfig({
  base: '/feather/',
  plugins: [vue()],
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
      '@wasm': fileURLToPath(new URL('./crates/core/pkg/feather_core.js', import.meta.url)),
    },
  },
  server: { host: '0.0.0.0' },
  worker: { format: 'es' },
  test: { environment: 'jsdom' },
})
