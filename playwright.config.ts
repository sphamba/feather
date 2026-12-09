import { defineConfig, devices } from '@playwright/test'

export default defineConfig({
  testDir: 'e2e',
  testMatch: '*.e2e.ts',
  use: { baseURL: 'http://localhost:4174/feather/', trace: 'retain-on-failure' },
  projects: [{ name: 'chromium', use: devices['Desktop Chrome'] }],
  webServer: {
    command: 'vite build && vite preview --port 4174 --strictPort',
    url: 'http://localhost:4174/feather/',
    reuseExistingServer: !process.env.CI,
  },
})
