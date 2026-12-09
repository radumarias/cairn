// `npm run dev -- --mock` serves fixtures/api/ in place of the server. Vite
// rejects unknown flags, so this strips `--mock` and passes it as an env var.
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const mock = args.includes("--mock");
const rest = args.filter((a) => a !== "--mock");
const vite = fileURLToPath(new URL("../node_modules/.bin/vite", import.meta.url));
const child = spawn(vite, rest, {
  stdio: "inherit",
  env: { ...process.env, ...(mock ? { CAIRN_MOCK: "1" } : {}) },
});
child.on("error", (e) => {
  console.error(`cannot start vite: ${e.message}`);
  process.exit(1);
});
child.on("exit", (code, signal) => process.exit(code ?? (signal ? 1 : 0)));
for (const sig of ["SIGINT", "SIGTERM"]) process.on(sig, () => child.kill(sig));
