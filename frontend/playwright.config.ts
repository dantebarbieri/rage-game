import { defineConfig, devices } from '@playwright/test';

const web = `http://localhost:${process.env.WEB_PORT ?? 5185}/rage/`;
const api = process.env.API_PORT ?? 3103;
const shareWeb = process.env.SHARE_WEB_PORT ?? '5285';
const shareApi = process.env.SHARE_API_PORT ?? '3203';

// Real browsers against the built app: `pnpm build && pnpm test:e2e`.
export default defineConfig({
  testDir: 'e2e',
  timeout: 60_000,
  // Only a failing check waits this long. The CI runner can take seconds over one step.
  expect: { timeout: 15_000 },
  // The runner has few cores, and each engine paints in software there.
  workers: process.env.CI ? 2 : 4,
  reporter: 'list',
  use: {
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
    baseURL: web,
    serviceWorkers: 'block',
    // The server limits how many tables one address may open, so each worker is a visitor of its own.
    extraHTTPHeaders: { 'X-Forwarded-For': `198.51.100.${Number(process.env.TEST_WORKER_INDEX ?? 0) % 250}` },
  },
  webServer: [
    { command: 'pnpm preview', url: web, reuseExistingServer: true },
    {
      // Always a fresh one: its limits on new tables count across runs.
      command: 'cargo run -p rage-server --features fixed-deal',
      cwd: '..',
      url: `http://127.0.0.1:${api}/api/meta`,
      timeout: 300_000,
      env: { RAGE_PORT: String(api), ADMIN_ADDR: '', RUST_LOG: 'warn', FIXED_DEAL: '90' },
    },
    // A second pair with accounts switched on, for shared replays.
    {
      command: 'pnpm preview --bypass-lock',
      url: `http://localhost:${shareWeb}/rage/`,
      env: { WEB_PORT: shareWeb, API_PORT: shareApi },
    },
    {
      command: `cargo run -p rage-server --example share-server -- ${shareApi}`,
      cwd: '..',
      url: `http://127.0.0.1:${shareApi}/api/meta`,
      timeout: 300_000,
    },
  ],
  projects: [
    // Steady but slow without a GPU: steps that take Chromium a second take it several.
    {
      name: 'iphone-webkit',
      timeout: 180_000,
      use: { ...devices['iPhone 13'], viewport: { width: 390, height: 660 } },
    },
    { name: 'phone-chromium', use: { ...devices['Pixel 7'], viewport: { width: 390, height: 660 } } },
    { name: 'desktop-chromium', use: { ...devices['Desktop Chrome'], viewport: { width: 1440, height: 900 } } },
  ],
});
