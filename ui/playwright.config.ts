import { defineConfig, devices } from '@playwright/test';

// Screens and flows against the mock build: nothing here talks to Nord or to the service.
// Its own port, so it never reuses the dev server of a running `tauri dev` (real backend).
const PORT = 5174;
export default defineConfig({
  testDir: 'e2e',
  outputDir: 'test-results',
  fullyParallel: true,
  reporter: [['list']],
  use: {
    baseURL: `http://localhost:${PORT}`,
    viewport: { width: 980, height: 640 },
    deviceScaleFactor: 2,
    reducedMotion: 'reduce',
    timezoneId: 'Europe/Paris',
  },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'], viewport: { width: 980, height: 640 }, deviceScaleFactor: 2 } }],
  webServer: {
    command: `pnpm dev:mock --port ${PORT} --strictPort`,
    url: `http://localhost:${PORT}`,
    reuseExistingServer: true,
    timeout: 60_000,
  },
});
