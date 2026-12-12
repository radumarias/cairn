// Shared by the UX gate spec and the demo recording: make a scratch git copy of
// a repository, start the real `cairn serve` on it with no agent CLI reachable,
// and stop it again.
import { execFileSync, spawn } from "node:child_process";
import { cpSync, createWriteStream, existsSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

export const here = dirname(fileURLToPath(import.meta.url));
export const root = resolve(here, "../..");

/** Output a local run may have left in a fixture; a copy starts clean. */
const LEFTOVERS = new Set(["graphify-out", ".cairn", "target", "node_modules"]);
/** The variables that point Cairn at an agent CLI instead of PATH. */
const AGENT_BIN_VARS = ["CAIRN_CLAUDE_BIN", "CAIRN_CODEX_BIN", "CAIRN_AGY_BIN"];
/** Ollama is found over HTTP: an address nothing listens on. */
const OLLAMA_ADDR_VAR = "CAIRN_OLLAMA_ADDR";
/** A real graphify extract of a repository takes seconds; allow for a cold CI runner. */
const START_TIMEOUT_MS = 5 * 60 * 1000;

export function git(repo: string, ...args: string[]): string {
  // The developer's own hooks and signing never run on a scratch repository.
  const config = ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"];
  return execFileSync("git", ["-C", repo, ...config, ...args], {
    stdio: "pipe",
    encoding: "utf8",
    env: Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("GIT_"))),
  });
}

/** A fresh scratch directory; remove it with `cleanup`. */
export function scratchDir(prefix: string): string {
  return mkdtempSync(join(tmpdir(), `cairn-${prefix}-`));
}

export function cleanup(dir: string | undefined): void {
  if (!dir) return;
  try {
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  } catch (e) {
    console.warn(`could not remove ${dir}: ${(e as Error).message}`);
  }
}

/** Copies `fixtures/repos/<name>` into `dir/<name>`, without leftovers. */
export function copyFixture(name: string, dir: string): string {
  const repo = join(dir, name);
  cpSync(join(root, "fixtures/repos", name), repo, { recursive: true, filter: (src) => !LEFTOVERS.has(basename(src)) });
  return repo;
}

/**
 * Copies Cairn's own checkout (the files git tracks at HEAD) into `dir/cairn`.
 * With `CAIRN_SELF_GRAPHIFY_OUT` set to an existing `graphify-out`, that index is
 * copied in and `cairn serve` updates it instead of extracting from scratch.
 */
export function copyCairn(dir: string): string {
  const repo = join(dir, "cairn");
  mkdirSync(repo, { recursive: true });
  const tar = execFileSync("git", ["-C", root, "archive", "--format=tar", "HEAD"], { maxBuffer: 512 * 1024 * 1024 });
  execFileSync("tar", ["-x", "-C", repo], { input: tar });
  const reuse = process.env.CAIRN_SELF_GRAPHIFY_OUT;
  if (reuse && existsSync(join(reuse, "graph.json"))) cpSync(reuse, join(repo, "graphify-out"), { recursive: true });
  return repo;
}

/** Makes `repo` a git repository on `main` with one commit. Call it before graphify runs. */
export function commitAll(repo: string, message = "base"): void {
  git(repo, "init", "-q", "-b", "main");
  git(repo, "add", "-A");
  git(repo, "commit", "-q", "--no-verify", "-m", message);
}

/**
 * The server's environment, with no agent: each agent binary variable points at
 * a path that does not exist, so Cairn finds none even where one is on PATH (CI
 * also checks that none is). PATH itself is kept: graphify, git and coreutils
 * often share a directory with an agent. The default graphify-out is used.
 */
export function noAgentEnv(extra: Record<string, string> = {}): NodeJS.ProcessEnv {
  const missing = join(tmpdir(), "cairn-no-agent-here");
  const env: NodeJS.ProcessEnv = { ...process.env };
  delete env.GRAPHIFY_OUT;
  for (const k of AGENT_BIN_VARS) env[k] = join(missing, k.toLowerCase());
  env[OLLAMA_ADDR_VAR] = "127.0.0.1:1";
  return { ...env, ...extra };
}

/** Whether the graphify in use is the stand-in that only knows rust-notes. */
export const fakeGraphify = () => /fake-graphify[\\/]graphify$/.test(process.env.CAIRN_GRAPHIFY_BIN ?? "");

export const cairnBin = () => process.env.CAIRN_BIN ?? join(root, "target/debug/cairn");

export interface Running {
  url: string;
  stop: () => Promise<void>;
}

/** Starts `cairn serve <repo>` on a free port; resolves with its URL (which carries the token). */
export async function serve(repo: string, opts: { log?: string; env?: NodeJS.ProcessEnv } = {}): Promise<Running> {
  const env = opts.env ?? noAgentEnv();
  const child = spawn(cairnBin(), ["serve", repo, "--no-open", "--port", "0"], { env, stdio: ["ignore", "pipe", "pipe"] });
  const log = opts.log ? createWriteStream(opts.log) : null;
  log?.on("error", (e) => console.error(`${opts.log}: ${e.message}`));
  const closed = new Promise<void>((ok) => child.once("close", () => ok()));
  if (log) child.stderr.pipe(log, { end: false });
  else child.stderr.resume();
  let onUrl: ((u: string) => void) | undefined;
  createInterface({ input: child.stdout }).on("line", (line) => {
    log?.write(line + "\n");
    if (line.startsWith("http://")) onUrl?.(line.trim());
  });
  const stop = async () => {
    if (child.exitCode === null && child.signalCode === null) child.kill("SIGINT");
    const timer = setTimeout(() => child.kill("SIGKILL"), 10_000);
    if (child.pid !== undefined) await closed;
    clearTimeout(timer);
    log?.end();
  };
  try {
    const url = await new Promise<string>((ok, fail) => {
      const timer = setTimeout(() => fail(new Error(`cairn serve ${repo} printed no URL in time`)), START_TIMEOUT_MS);
      onUrl = (u) => {
        clearTimeout(timer);
        ok(u);
      };
      child.once("error", (e) => {
        clearTimeout(timer);
        fail(new Error(`cannot start ${cairnBin()}: ${e.message}`));
      });
      child.once("exit", (code, signal) => {
        clearTimeout(timer);
        fail(new Error(`cairn serve ${repo} exited early (code ${code}, signal ${signal})`));
      });
    });
    return { url, stop };
  } catch (e) {
    await stop();
    throw e;
  }
}
