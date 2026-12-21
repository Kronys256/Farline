import { defineConfig, devices } from '@playwright/test';

// Screens and flows against the mock build: nothing here talks to Nord or to the service.
export default defineConfig({
  testDir: 'e2e',
  outputDir: 'test-results',
  fullyParallel: true,
  reporter: [['list']],
  use: {
    baseURL: 'http://localhost:5173',
    viewport: { width: 980, height: 640 },
    deviceScaleFactor: 2,
    reducedMotion: 'reduce',
    timezoneId: 'Europe/Paris',
  },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'], viewport: { width: 980, height: 640 }, deviceScaleFactor: 2 } }],
  webServer: {
    command: 'pnpm dev:mock',
    url: 'http://localhost:5173',
    reuseExistingServer: true,
    timeout: 60_000,
  },
});
