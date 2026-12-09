import { defineConfig } from "@playwright/test";

// Records the UX demo video (demo/record.ts). Not part of `npx playwright test`:
//   CAIRN_CHROMIUM=/opt/pw-browsers/chromium npx playwright test -c demo.config.ts
const executablePath = process.env.CAIRN_CHROMIUM;

export default defineConfig({
  testDir: "./demo",
  testMatch: "record.ts",
  workers: 1,
  retries: 0,
  timeout: 15 * 60_000,
  reporter: "list",
  // Keep the gate's test-results (and its server logs) when recording.
  outputDir: "demo-out/test-results",
  use: {
    launchOptions: executablePath ? { executablePath } : {},
    trace: "off",
  },
});
