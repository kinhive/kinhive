import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
  testDir: '.',
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 2 : 0,
  workers: process.env.CI ? 1 : undefined,
  reporter: [['html', { open: 'never' }]],
  
  use: {
    baseURL: 'http://localhost:3001',
    trace: 'on-first-retry',
  },

  // Configure web server to start before tests
  webServer: {
    command: 'WEB_PORT=3001 BACKEND_STATS_PORT=46816 TRACKER_PORT=45816 SEEDER_PEER_ID=1V9cePrbugCPhARNKEvW SEEDER_FILES_DIRS=ToSeed pnpm dev:all',
    url: 'http://localhost:3001',
    reuseExistingServer: !process.env.CI,
    timeout: 120 * 1000,
    stdout: 'pipe',
    stderr: 'pipe',
  },

  projects: [
    {
      name: 'chromium',
      use: { ...devices['Desktop Chrome'] },
    },
  ],
});
