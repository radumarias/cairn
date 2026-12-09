// `npm run dev -- --mock` serves fixtures/api/ in place of the server. Vite
// rejects unknown flags, so this strips `--mock` and passes it as an env var.
import { spawn } from "node:child_process";

const args = process.argv.slice(2);
const mock = args.includes("--mock");
const rest = args.filter((a) => a !== "--mock");
const child = spawn("npx", ["vite", ...rest], {
  stdio: "inherit",
  env: { ...process.env, ...(mock ? { CAIRN_MOCK: "1" } : {}) },
});
child.on("exit", (code) => process.exit(code ?? 0));
for (const sig of ["SIGINT", "SIGTERM"]) process.on(sig, () => child.kill(sig));
