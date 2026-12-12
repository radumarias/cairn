// Times a system the way the MR12 gate records it: how long `cairn serve`
// takes to print its address, and how long a saved source file takes to reach
// the browser's map. Not a test; run it by hand on a system directory (a
// directory whose `.cairn/config.toml` has a `[system]` table).
//
//   node system-timing.mjs <system dir> <member>/<file in it> [--runs N] [--bin <cairn>]
//
// The file must be a Rust source with few enough symbols that a new one gets
// its own card on the file's canvas level. Each run appends a function to the
// file and then takes it out again, so the file is as it was at the end.
// Prints one line per measurement and a JSON summary on the last line.
//
// The server runs with no agent (every agent binary variable points at a path
// that does not exist), as the gate specs do.
import { spawn } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");

const args = process.argv.slice(2);
const opt = (name, fallback) => {
  const i = args.indexOf(name);
  if (i < 0) return fallback;
  const v = args[i + 1];
  args.splice(i, 2);
  return v;
};
const runs = Number(opt("--runs", "3"));
const bin = opt("--bin", process.env.CAIRN_BIN ?? join(root, "target/debug/cairn"));
const [systemDir, target] = args;
if (!systemDir || !target || !target.includes("/") || !(runs > 0)) {
  console.error("usage: node system-timing.mjs <system dir> <member>/<file> [--runs N] [--bin <cairn>]");
  process.exit(2);
}
const member = target.slice(0, target.indexOf("/"));
const config = readFileSync(join(systemDir, ".cairn/config.toml"), "utf8");
/** A `key = "value"` (or single-quoted) line of one `[[system.repos]]` table. */
const field = (block, key) => block.match(new RegExp(`^\\s*${key}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`, "m"))?.slice(1).find((v) => v !== undefined);
// The member's directory, from its `[[system.repos]]` table; cairn checks the rest.
const dir = config
  .split(/^\s*\[\[system\.repos\]\]\s*$/m)
  .slice(1)
  .map((block) => block.split(/^\s*\[/m)[0])
  .find((block) => field(block, "name") === member);
const memberPath = dir && field(dir, "path");
if (!memberPath) {
  console.error(`no repository named ${member} in ${systemDir}/.cairn/config.toml`);
  process.exit(2);
}
const file = resolve(systemDir, memberPath, target.slice(member.length + 1));
const original = readFileSync(file, "utf8");

const env = { ...process.env };
delete env.GRAPHIFY_OUT;
for (const k of ["CAIRN_CLAUDE_BIN", "CAIRN_CODEX_BIN", "CAIRN_AGY_BIN"]) env[k] = join(tmpdir(), "cairn-no-agent-here", k.toLowerCase());
env.CAIRN_OLLAMA_ADDR = "127.0.0.1:1";

const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)];
const ms = (t0) => Math.round(performance.now() - t0);

const t0 = performance.now();
const child = spawn(bin, ["serve", systemDir, "--no-open", "--port", "0"], { env, stdio: ["ignore", "pipe", "inherit"] });
const url = await new Promise((ok, fail) => {
  child.once("error", (e) => fail(new Error(`cannot start ${bin}: ${e.message}`)));
  child.once("exit", (code) => fail(new Error(`cairn serve exited early (code ${code})`)));
  createInterface({ input: child.stdout }).on("line", (line) => {
    if (line.startsWith("http://")) ok(line.trim());
  });
});
const firstServe = ms(t0);
console.log(`first serve: ${firstServe} ms`);

/** The server's event stream: resolves `next(type)` with the next event of that type. */
const waiting = [];
const events = await fetch(url + "api/events");
(async () => {
  const decoder = new TextDecoder();
  let buf = "";
  for await (const chunk of events.body) {
    buf += decoder.decode(chunk, { stream: true });
    let end;
    while ((end = buf.indexOf("\n\n")) >= 0) {
      const block = buf.slice(0, end);
      buf = buf.slice(end + 2);
      const type = block.match(/^event: (.*)$/m)?.[1];
      const data = block.match(/^data: (.*)$/m)?.[1];
      for (const w of waiting.filter((x) => x.type === type)) {
        waiting.splice(waiting.indexOf(w), 1);
        w.ok({ at: performance.now(), data: data ? JSON.parse(data) : null });
      }
    }
  }
})().catch(() => {});
/** Resolves with the next event of `type`; it is armed when called, so call it before the save. */
const next = (type, timeout = 600_000) => {
  const p = new Promise((ok, fail) => {
    const w = { type };
    const timer = setTimeout(() => {
      waiting.splice(waiting.indexOf(w), 1);
      fail(new Error(`no ${type} event in ${timeout} ms`));
    }, timeout);
    timer.unref();
    w.ok = (v) => {
      clearTimeout(timer);
      ok(v);
    };
    waiting.push(w);
  });
  // A run that fails before awaiting it must not leave an unhandled rejection behind.
  p.catch(() => {});
  return p;
};

const browser = await chromium.launch(process.env.CAIRN_CHROMIUM ? { executablePath: process.env.CAIRN_CHROMIUM } : {});
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await page.addInitScript(() => localStorage.setItem("cairn.welcome", "seen"));
let t = performance.now();
await page.goto(url + "#/explore");
await page.locator("[data-group^='repo:']").first().waitFor({ timeout: 600_000 });
const firstMap = ms(t);
console.log(`first map (top of the system drawn): ${firstMap} ms`);
await page.goto(url + `#/explore?in=${encodeURIComponent(`file:${target}`)}`);
await page.locator("[data-card]").first().waitFor({ timeout: 600_000 });

const samples = { started: [], updated: [], map: [], removed: [] };
try {
  for (let i = 1; i <= runs; i++) {
    const probe = `cairn_timing_probe_${i}`;
    const card = page.locator(`[data-card^="sym:"][data-card$="_${probe}"]`);
    const started = next("update_started");
    const updated = next("graph_updated");
    t = performance.now();
    writeFileSync(file, `${original}\n/// Added by system-timing.mjs.\npub fn ${probe}() {}\n`);
    const s = await started;
    const u = await updated;
    await card.waitFor({ timeout: 600_000 });
    const map = ms(t);
    samples.started.push(Math.round(s.at - t));
    samples.updated.push(Math.round(u.at - t));
    samples.map.push(map);
    console.log(`run ${i}: save -> update_started ${Math.round(s.at - t)} ms, -> graph_updated ${Math.round(u.at - t)} ms (${u.data?.changed?.length ?? 0} changed), -> card on the map ${map} ms`);
    // Take it out again; that is a save too.
    const back = next("graph_updated");
    t = performance.now();
    writeFileSync(file, original);
    await back;
    await card.waitFor({ state: "detached", timeout: 600_000 });
    samples.removed.push(ms(t));
    console.log(`run ${i}: removing it -> card gone ${samples.removed.at(-1)} ms`);
  }
} finally {
  writeFileSync(file, original);
  await browser.close();
  child.kill("SIGINT");
}
const summary = {
  system: systemDir,
  file: target,
  firstServeMs: firstServe,
  firstMapMs: firstMap,
  medianMs: {
    saveToUpdateStarted: median(samples.started),
    saveToGraphUpdated: median(samples.updated),
    saveToMap: median(samples.map),
    removeToMap: median(samples.removed),
  },
  samples,
};
console.log(JSON.stringify(summary));
process.exit(0);
