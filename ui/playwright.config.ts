import { defineConfig } from "@playwright/test";

// End-to-end tests run against the mock server: `npm run test:e2e`.
// Set CAIRN_CHROMIUM to use a browser that is not Playwright's own download.
const executablePath = process.env.CAIRN_CHROMIUM;

export default defineConfig({
  testDir: "./e2e",
  use: {
    baseURL: "http://127.0.0.1:5173/",
    launchOptions: executablePath ? { executablePath } : {},
  },
  webServer: {
    command: "npm run dev -- --mock --host 127.0.0.1 --port 5173 --strictPort",
    url: "http://127.0.0.1:5173/",
    reuseExistingServer: !process.env.CI,
  },
});
