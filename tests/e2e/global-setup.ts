// Starts `cairn serve` on a copy of fixtures/repos/rust-notes and hands its
// URL (which carries the access token) to the tests in CAIRN_URL.
//
// Environment:
// - CAIRN_BIN: the cairn binary (default: target/debug/cairn).
// - CAIRN_E2E_REPO: the repository to serve. Default: a fresh temporary copy
//   of rust-notes, so graphify-out is never written into the checkout.
// - CAIRN_GRAPHIFY_BIN: passed through; unset means the real graphify on PATH.
import { spawn } from "node:child_process";
import { cpSync, createWriteStream, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");

/** A real graphify extract of a small repo takes seconds; allow for a cold CI runner. */
const START_TIMEOUT_MS = 5 * 60 * 1000;

export default async function globalSetup(): Promise<() => Promise<void>> {
  const bin = process.env.CAIRN_BIN ?? join(root, "target/debug/cairn");
  let repo = process.env.CAIRN_E2E_REPO;
  let scratch: string | undefined;
  if (!repo) {
    scratch = mkdtempSync(join(tmpdir(), "cairn-e2e-"));
    repo = join(scratch, "rust-notes");
    cpSync(join(root, "fixtures/repos/rust-notes"), repo, { recursive: true });
  }

  const outDir = join(here, "test-results");
  mkdirSync(outDir, { recursive: true });
  const log = createWriteStream(join(outDir, "server.log"));

  const env = { ...process.env };
  delete env.GRAPHIFY_OUT;
  const child = spawn(bin, ["serve", repo, "--no-open", "--port", "0"], {
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  child.stderr.pipe(log);

  const url = await new Promise<string>((ok, fail) => {
    const timer = setTimeout(() => fail(new Error("cairn serve printed no URL in time; see test-results/server.log")), START_TIMEOUT_MS);
    const lines = createInterface({ input: child.stdout });
    lines.on("line", (line) => {
      log.write(line + "\n");
      if (line.startsWith("http://")) {
        clearTimeout(timer);
        ok(line.trim());
      }
    });
    child.on("error", (e) => {
      clearTimeout(timer);
      fail(new Error(`cannot start ${bin}: ${e.message}`));
    });
    child.on("exit", (code, signal) => {
      clearTimeout(timer);
      fail(new Error(`cairn serve exited early (code ${code}, signal ${signal}); see test-results/server.log`));
    });
  });
  process.env.CAIRN_URL = url;

  return async () => {
    const exited = new Promise<void>((ok) => {
      if (child.exitCode !== null || child.signalCode !== null) ok();
      else child.once("exit", () => ok());
    });
    child.kill("SIGINT");
    const timer = setTimeout(() => child.kill("SIGKILL"), 10_000);
    await exited;
    clearTimeout(timer);
    log.end();
    if (scratch) rmSync(scratch, { recursive: true, force: true });
  };
}
