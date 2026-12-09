import { defineConfig } from "@playwright/test";

// The M1 end-to-end test: one real `cairn serve` (started in global-setup.ts),
// one browser, no agent. Set CAIRN_CHROMIUM to use a browser that is not
// Playwright's own download.
const executablePath = process.env.CAIRN_CHROMIUM;

export default defineConfig({
  testDir: ".",
  testMatch: "*.spec.ts",
  globalSetup: "./global-setup.ts",
  // One server is shared, and the tests read only; serial keeps the log readable.
  workers: 1,
  timeout: 60_000,
  retries: process.env.CI ? 1 : 0,
  reporter: process.env.CI ? [["list"], ["html", { open: "never" }]] : "list",
  use: {
    launchOptions: executablePath ? { executablePath } : {},
    viewport: { width: 1280, height: 800 },
    trace: process.env.CI ? "retain-on-failure" : "off",
  },
});
