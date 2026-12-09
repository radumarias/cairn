import { svelte } from "@sveltejs/vite-plugin-svelte";
import { svelteTesting } from "@testing-library/svelte/vite";
import { defineConfig } from "vitest/config";
import { mockApi } from "./mock/plugin.ts";

// `npm run dev -- --mock` (see scripts/dev.mjs) serves fixtures/api/ in place of the server.
const mock = process.env.CAIRN_MOCK === "1";

export default defineConfig({
  // Relative asset URLs: the app is served under /{token}/ and never knows the token.
  base: "./",
  plugins: [svelte(), svelteTesting(), ...(mock ? [mockApi()] : [])],
  build: { outDir: "dist", emptyOutDir: true },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.ts", "mock/**/*.test.ts"],
    setupFiles: ["./src/test-setup.ts"],
    // Vitest empties CSS by default; the theme test reads the tokens to check contrast.
    css: { include: [/lib\/theme\/tokens\.css/] },
  },
});
