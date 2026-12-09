import { defineConfig } from "@playwright/test";

// End-to-end tests run against the mock server: `npm run test:e2e`.
export default defineConfig({
  testDir: "./e2e",
  use: { baseURL: "http://127.0.0.1:5173/" },
  webServer: {
    command: "npm run dev -- --mock --host 127.0.0.1 --port 5173",
    url: "http://127.0.0.1:5173/",
    reuseExistingServer: true,
  },
});
