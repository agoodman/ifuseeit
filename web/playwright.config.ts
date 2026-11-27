import { defineConfig, devices } from '@playwright/test';

// End-to-end tests never touch the network: catalog and cube requests are
// served from local fixtures via route interception (see e2e/fixtures.ts).
export default defineConfig({
  testDir: 'e2e',
  timeout: 60_000,
  fullyParallel: false,
  reporter: [['list']],
  use: { baseURL: 'http://localhost:5179', trace: 'retain-on-failure' },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
  webServer: {
    // Run vite directly (not `pnpm dev`) so the real-catalog check is skipped.
    command: 'pnpm exec vite --port 5179 --strictPort',
    url: 'http://localhost:5179',
    reuseExistingServer: false,
  },
});
