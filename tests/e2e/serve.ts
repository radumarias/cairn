// Shared by the UX gate spec and the demo recording: make a scratch git copy of
// a repository, start the real `cairn serve` on it with no agent CLI reachable,
// and stop it again.
import { execFileSync, spawn } from "node:child_process";
import { cpSync, createWriteStream, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, delimiter, dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

export const here = dirname(fileURLToPath(import.meta.url));
export const root = resolve(here, "../..");

/** Output a local run may have left in a fixture; a copy starts clean. */
const LEFTOVERS = new Set(["graphify-out", ".cairn", "target", "node_modules"]);
/** The agent CLIs Cairn can drive. None may be reachable from the server. */
const AGENTS = ["claude", "codex", "gemini", "ollama"];
/** A real graphify extract of a repository takes seconds; allow for a cold CI runner. */
const START_TIMEOUT_MS = 5 * 60 * 1000;

export function git(repo: string, ...args: string[]): string {
  return execFileSync("git", ["-C", repo, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...args], {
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
  git(repo, "commit", "-q", "-m", message);
}

/** PATH with every directory that holds an agent CLI left out. */
export function pathWithoutAgents(path = process.env.PATH ?? ""): string {
  const hasAgent = (dir: string) =>
    AGENTS.some((a) => {
      try {
        return statSync(join(dir, a)).isFile();
      } catch {
        return false;
      }
    });
  return path
    .split(delimiter)
    .filter((d) => d && !hasAgent(d))
    .join(delimiter);
}

/** The server's environment: no agent on PATH, no agent binary override, the default graphify-out. */
export function noAgentEnv(extra: Record<string, string> = {}): NodeJS.ProcessEnv {
  const env: NodeJS.ProcessEnv = { ...process.env, PATH: pathWithoutAgents() };
  delete env.GRAPHIFY_OUT;
  for (const k of Object.keys(env)) if (/^CAIRN_(CLAUDE|CODEX|GEMINI|OLLAMA)_BIN$/.test(k)) delete env[k];
  return { ...env, ...extra };
}

/** Whether any agent CLI is reachable on `path`. */
export function agentsOn(path: string): string[] {
  return path
    .split(delimiter)
    .flatMap((d) => {
      try {
        return readdirSync(d).filter((f) => AGENTS.includes(f));
      } catch {
        return [];
      }
    });
}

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
