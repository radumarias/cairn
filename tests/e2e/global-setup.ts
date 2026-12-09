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
import { basename, dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");

/** A real graphify extract of a small repo takes seconds; allow for a cold CI runner. */
const START_TIMEOUT_MS = 5 * 60 * 1000;

/** Output a local run may have left in the fixture; the copy starts clean. */
const LEFTOVERS = new Set(["graphify-out", ".cairn", "target"]);

export default async function globalSetup(): Promise<() => Promise<void>> {
  const bin = process.env.CAIRN_BIN ?? join(root, "target/debug/cairn");
  let repo = process.env.CAIRN_E2E_REPO;
  let scratch: string | undefined;
  if (!repo) {
    scratch = mkdtempSync(join(tmpdir(), "cairn-e2e-"));
    repo = join(scratch, "rust-notes");
    cpSync(join(root, "fixtures/repos/rust-notes"), repo, {
      recursive: true,
      filter: (src) => !LEFTOVERS.has(basename(src)),
    });
  }

  const outDir = join(here, "test-results");
  mkdirSync(outDir, { recursive: true });
  const log = createWriteStream(join(outDir, "server.log"));
  log.on("error", (e) => console.error(`server.log: ${e.message}`));

  const env = { ...process.env };
  delete env.GRAPHIFY_OUT;
  const child = spawn(bin, ["serve", repo, "--no-open", "--port", "0"], {
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  // `close` comes after both pipes are drained, unlike `exit`; the log is
  // ended only then, so no late line is written to a closed stream.
  const closed = new Promise<void>((ok) => child.once("close", () => ok()));
  child.stderr.pipe(log, { end: false });
  let onUrl: ((url: string) => void) | undefined;
  createInterface({ input: child.stdout }).on("line", (line) => {
    log.write(line + "\n");
    if (line.startsWith("http://")) onUrl?.(line.trim());
  });

  const stop = async () => {
    if (child.exitCode === null && child.signalCode === null) child.kill("SIGINT");
    const timer = setTimeout(() => child.kill("SIGKILL"), 10_000);
    await closed;
    clearTimeout(timer);
    log.end();
    // A live refresh's graphify may still be writing graphify-out (cairn does
    // not wait for it on exit); retry, and never fail a run over a temp dir.
    if (scratch) {
      try {
        rmSync(scratch, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
      } catch (e) {
        console.warn(`could not remove ${scratch}: ${(e as Error).message}`);
      }
    }
  };

  try {
    process.env.CAIRN_URL = await new Promise<string>((ok, fail) => {
      const timer = setTimeout(
        () => fail(new Error("cairn serve printed no URL in time; see test-results/server.log")),
        START_TIMEOUT_MS,
      );
      onUrl = (url) => {
        clearTimeout(timer);
        ok(url);
      };
      child.once("error", (e) => {
        clearTimeout(timer);
        fail(new Error(`cannot start ${bin}: ${e.message}`));
      });
      child.once("exit", (code, signal) => {
        clearTimeout(timer);
        fail(new Error(`cairn serve exited early (code ${code}, signal ${signal}); see test-results/server.log`));
      });
    });
  } catch (e) {
    // A child that never spawned emits no `close`; do not wait for it.
    if (child.pid === undefined) {
      log.end();
      if (scratch) rmSync(scratch, { recursive: true, force: true });
    } else {
      await stop();
    }
    throw e;
  }
  return stop;
}
