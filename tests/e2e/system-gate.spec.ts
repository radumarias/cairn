// The gate of the several-repositories epic (MR12, #152): a system of two
// repositories end to end with the real graphify and no agent, and the hard
// requirements checked on it (docs/design/multi-repo.md, "The hard
// requirements").
//
// The system is fixtures/repos/system-notes: `notes-core` (named `core`) and
// `notes-cli` (named `cli`, a path dependency on core), each a scratch git
// repository inside a system directory whose `.cairn/config.toml` declares them.
// The server runs with no agent, a scratch `HOME`, canary values in key-like
// variables, and `CAIRN_GRAPHIFY_BIN` pointing at a wrapper that logs each
// graphify call (its arguments, working directory and environment) and then runs
// the real graphify.
//
// In order: R1 on a separate copy (no graphify: exit 3, nothing written); the
// top of the canvas shows both repositories and the link between them; each
// repository drills into its areas; a file of each opens in the code view; a
// trace crosses from cli to core; a save in core refreshes the map; then the
// wrapper's log is checked for R2 and R3. Timings go to
// test-results/system-timing.json.
import { execFileSync, spawnSync } from "node:child_process";
import { accessSync, chmodSync, constants, cpSync, existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { basename, delimiter, join, resolve, sep } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { cairnBin, cleanup, commitAll, fakeGraphify, here, noAgentEnv, root, scratchDir, serve, type Running } from "./serve";

/** The members as the config declares them: name, then the fixture directory. */
const MEMBERS = [
  { name: "core", dir: "notes-core" },
  { name: "cli", dir: "notes-cli" },
] as const;

/** Set in the server's environment; none of them, and no canary value, may reach graphify. */
const CANARIES: Record<string, string> = {
  ANTHROPIC_API_KEY: "canary-anthropic-7f3a",
  OPENAI_API_KEY: "canary-openai-7f3a",
  GEMINI_API_KEY: "canary-gemini-7f3a",
  GOOGLE_API_KEY: "canary-google-7f3a",
  GRAPHIFY_API_KEY: "canary-graphify-7f3a",
  GRAPHIFY_BACKEND: "canary-backend-7f3a",
};

/** The only graphify commands a system may run (R2, R3). */
const ALLOWED = new Set(["--version", "extract", "update", "merge-graphs"]);

/** A file of each repository, opened in the code view, and a line it shows. */
const FILES = [
  { repo: "cli", file: "cli/src/main.rs", label: "main.rs", line: "fn run_app(args: &[String])" },
  { repo: "core", file: "core/src/store.rs", label: "store.rs", line: "pub trait Store" },
] as const;

/** The edit saved in core: a new function, which must show on its file's canvas. */
const EDIT = {
  file: "src/validate.rs",
  shown: "core/src/validate.rs",
  add: "\n/// Checks that a body is not empty.\npub fn check_body(body: &str) -> bool {\n    !body.trim().is_empty()\n}\n",
  card: "sym:core::src_validate_check_body",
  before: "sym:core::src_validate_check_title",
};

/** Output a local run may have left in the fixture; a copy starts clean. */
const LEFTOVERS = new Set(["graphify-out", ".cairn", "target"]);

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const level = (page: Page) => page.getByTestId("canvas-level");

/**
 * The real graphify, as an absolute path (the wrapper runs it from each member's
 * directory): `CAIRN_GRAPHIFY_BIN`, else `graphify` on `PATH`.
 */
function realGraphify(): string {
  const set = process.env.CAIRN_GRAPHIFY_BIN;
  if (set && (set.includes("/") || set.includes(sep))) return resolve(set);
  return execFileSync("sh", ["-c", 'command -v "$0"', set || "graphify"], { encoding: "utf8" }).trim();
}

/** Writes the system directory `dir/notes`: the two members (each a git repository) and the config. */
function makeSystem(dir: string): { system: string; members: Record<string, string> } {
  // Cairn records the real paths (macOS's temporary directory is behind a link).
  const system = join(realpathSync(dir), "notes");
  mkdirSync(join(system, ".cairn"), { recursive: true });
  const members: Record<string, string> = {};
  let config = '[system]\nname = "notes"\n';
  for (const m of MEMBERS) {
    const path = join(system, m.dir);
    cpSync(join(root, "fixtures/repos/system-notes", m.dir), path, { recursive: true, filter: (src) => !LEFTOVERS.has(basename(src)) });
    commitAll(path);
    members[m.name] = path;
    config += `\n[[system.repos]]\nname = "${m.name}"\npath = "${m.dir}"\n`;
  }
  writeFileSync(join(system, ".cairn/config.toml"), config);
  return { system, members };
}

/** One graphify call as the wrapper logged it. */
interface Call {
  argv: string[];
  cwd: string;
  env: Map<string, string>;
}

/** Every call the wrapper logged, in the order the calls started. */
function readCalls(log: string): Call[] {
  if (!existsSync(log)) return [];
  const calls: Call[] = [];
  let cur: Call | null = null;
  for (const line of readFileSync(log, "utf8").split("\n")) {
    const [tag, ...rest] = line.split("\t");
    if (tag === "argv") cur = { argv: rest, cwd: "", env: new Map() };
    else if (tag === "cwd" && cur) cur.cwd = rest.join("\t");
    else if (tag === "env" && cur) {
      const kv = rest.join("\t");
      const at = kv.indexOf("=");
      if (at > 0) cur.env.set(kv.slice(0, at), kv.slice(at + 1));
    } else if (tag === "end" && cur) {
      calls.push(cur);
      cur = null;
    }
  }
  return calls;
}

/** `PATH` without every directory that holds a `graphify` executable. */
function pathWithoutGraphify(): string {
  return (process.env.PATH ?? "")
    .split(delimiter)
    .filter((d) => {
      try {
        accessSync(join(d, "graphify"), constants.X_OK);
        return false;
      } catch {
        return true;
      }
    })
    .join(delimiter);
}

test.describe("R1: a system with no graphify", () => {
  test.skip(fakeGraphify(), "the stand-in graphify knows only rust-notes");

  test("cairn serve exits 3, says how to install graphify, and writes nothing under .cairn/system/", () => {
    const scratch = scratchDir("system-r1");
    try {
      const { system, members } = makeSystem(scratch);
      const env = noAgentEnv();
      delete env.CAIRN_GRAPHIFY_BIN;
      env.PATH = pathWithoutGraphify();
      expect(spawnSync("sh", ["-c", "command -v graphify"], { env }).status, "graphify still on PATH").not.toBe(0);
      const run = spawnSync(cairnBin(), ["serve", system, "--no-open", "--port", "0"], { env, encoding: "utf8", timeout: 60_000 });
      expect(run.status, `${run.stdout}${run.stderr}`).toBe(3);
      expect(run.stderr).toContain('uv tool install "graphifyy>=0.9.128,<0.10"');
      expect(existsSync(join(system, ".cairn/system")), ".cairn/system/ was written").toBe(false);
      for (const [name, path] of Object.entries(members)) expect(existsSync(join(path, "graphify-out")), `${name}/graphify-out`).toBe(false);
    } finally {
      cleanup(scratch);
    }
  });
});

test.describe("a system end to end", () => {
  test.describe.configure({ mode: "serial" });
  test.skip(fakeGraphify(), "the stand-in graphify knows only rust-notes");

  let scratch: string | undefined;
  let server: Running | undefined;
  let base = "";
  let system = "";
  let members: Record<string, string> = {};
  let home = "";
  let log = "";
  let offHost: string[] = [];
  const timing: Record<string, number> = {};

  test.beforeAll(async () => {
    test.setTimeout(6 * 60_000);
    scratch = scratchDir("system-gate");
    ({ system, members } = makeSystem(scratch));
    home = join(scratch, "home");
    mkdirSync(home);
    const tools = join(scratch, "tools");
    mkdirSync(tools);
    log = join(tools, "graphify.log");
    // Logs the call, then runs the real graphify with the same arguments and
    // environment. Members run in parallel: each record is written to a file of
    // its own first and appended in one write, so records never interleave.
    const wrapper = join(tools, "graphify");
    const q = (s: string) => `'${s.replace(/'/g, `'\\''`)}'`;
    writeFileSync(
      wrapper,
      [
        "#!/bin/sh",
        `log=${q(log)}`,
        'rec=$(mktemp "$log.XXXXXX")',
        `{ printf 'argv'; for a in "$@"; do printf '\\t%s' "$a"; done; printf '\\ncwd\\t%s\\n' "$(pwd)"; env | sed 's/^/env\\t/'; echo end; } > "$rec"`,
        'cat "$rec" >> "$log"; rm -f "$rec"',
        `exec ${q(realGraphify())} "$@"`,
        "",
      ].join("\n"),
    );
    chmodSync(wrapper, 0o755);
    const env = noAgentEnv({ ...CANARIES, HOME: home, CAIRN_GRAPHIFY_BIN: wrapper });
    const t0 = performance.now();
    server = await serve(system, { env, log: join(here, "test-results", "system-gate.log") });
    timing.firstServeMs = Math.round(performance.now() - t0);
    base = server.url;
  });

  test.afterAll(async () => {
    await server?.stop();
    cleanup(scratch);
    if (Object.keys(timing).length) {
      mkdirSync(join(here, "test-results"), { recursive: true });
      writeFileSync(join(here, "test-results", "system-timing.json"), JSON.stringify({ system: "fixtures/repos/system-notes", ...timing }, null, 2) + "\n");
    }
  });

  test.beforeEach(async ({ page }) => {
    offHost = [];
    await page.addInitScript(() => {
      localStorage.setItem("cairn.welcome", "seen");
      localStorage.setItem("cairn.theme", "dark");
    });
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.route(
      (u) => u.hostname !== "127.0.0.1",
      (route) => {
        offHost.push(route.request().url());
        return route.abort();
      },
    );
  });

  test.afterEach(() => {
    expect(offHost, "requests that left 127.0.0.1").toEqual([]);
  });

  test("no agent is installed, and the system's graph is graphify's merge of both repositories (R4)", async ({ page }) => {
    test.info().annotations.push({ type: "first serve", description: `${timing.firstServeMs} ms` });
    await page.goto(base + "#/explore");
    const agents = await page.evaluate(async () => (await fetch("api/agents")).json());
    expect(agents.agents.length).toBeGreaterThan(0);
    for (const a of agents.agents) expect(a.installed, `${a.id} installed`).toBe(false);
    const repo = await page.evaluate(async () => (await fetch("api/repo")).json());
    // CI pins 0.9.128; Cairn accepts any 0.9 from 0.9.128 on.
    expect(repo.graphify_version).toMatch(/^0\.9\.\d+$/);
    expect(repo.name).toBe("notes");
    expect(repo.root).toBe("system");
    expect(repo.repos.map((r: { name: string }) => r.name).sort()).toEqual(["cli", "core"]);
    expect(existsSync(join(system, ".cairn/system/merged-graph.json"))).toBe(true);
    // No member's directory reaches the browser.
    expect(JSON.stringify(repo)).not.toContain(scratch!);
    expect(JSON.stringify(repo)).not.toContain(system);
  });

  test("the top shows two repositories and the link between them", async ({ page }) => {
    await page.goto(base + "#/explore");
    await expect(level(page)).toContainText(/notes\s*2 repositories/);
    await expect(page.getByRole("navigation", { name: "Breadcrumb" })).toContainText("notes");
    for (const m of MEMBERS) await expect(page.locator(`[data-group="repo:${m.name}"]`)).toBeVisible();
    const top = await page.evaluate(async () => (await fetch("api/hierarchy")).json());
    const links = (top.links as { source: string; target: string; relation: string; count: number }[]).filter(
      (l) => l.source === "repo:cli" && l.target === "repo:core",
    );
    // cli calls core and imports from it; nothing runs the other way.
    expect(links.map((l) => l.relation)).toEqual(expect.arrayContaining(["calls", "imports_from"]));
    expect(top.links.filter((l: { source: string }) => l.source === "repo:core")).toEqual([]);
    const calls = links.find((l) => l.relation === "calls")!;
    const label = page.locator(".cairn-edge-label.crossing");
    await expect(label).toHaveCount(1);
    await expect(label).toContainText("across repositories");
    await expect(label).toContainText(`calls ${calls.count}`);
    await expect(page.locator(".cairn-edge.crossing")).toHaveCount(1);
  });

  test("drilling into each repository shows its areas, and a file of each opens in the code view", async ({ page }) => {
    const repo = await (await page.request.get(base + "api/repo")).json();
    for (const f of FILES) {
      const entry = (repo.repos as { name: string; item: string; areas: string[] }[]).find((r) => r.name === f.repo)!;
      // Up to the system from wherever the last file left the canvas: the breadcrumb's first step.
      await page.goto(base + "#/explore");
      const up = page.getByRole("navigation", { name: "Breadcrumb" }).getByRole("button", { name: "notes", exact: true });
      if (await up.count()) await up.click();
      await expect(level(page)).toContainText(/notes\s*2 repositories/);
      await page.locator(`[data-group="${entry.item}"] button.head`).click();
      await expect(page).toHaveURL(new RegExp(`#/explore\\?in=${escape(encodeURIComponent(entry.item))}`));
      await expect(level(page)).toContainText(new RegExp(`${f.repo}\\s*${entry.areas.length} areas`));
      const cards = await page.locator("[data-card], [data-group]").evaluateAll((es) => es.map((e) => e.getAttribute("data-card") ?? e.getAttribute("data-group")));
      expect(new Set(cards.filter((c) => c?.startsWith("area:"))), `${f.repo}'s areas`).toEqual(new Set(entry.areas));
      // Only this repository's areas: none of the other's.
      expect(cards.filter((c) => c?.startsWith("area:") && !c.includes(`:${f.repo}/`))).toEqual([]);

      // Down from the area that holds the file to the file itself.
      const fileNode = (await (await page.request.get(base + `api/search?q=${encodeURIComponent(f.label)}`)).json()).nodes.find(
        (n: { kind: string; file: string }) => n.kind === "file" && n.file === f.file,
      );
      expect(fileNode, `${f.file} in the graph`).toBeTruthy();
      const answer = await (await page.request.get(base + `api/node?id=${encodeURIComponent(fileNode.id)}`)).json();
      const chain = (answer.ancestors as { id: string; level: string }[]).filter((i) => i.level !== "system" && i.level !== "repo");
      const area = (repo.areas as { id: string; members: string[] }[]).find((a) => chain.some((i) => a.members.includes(i.id)))!;
      expect(entry.areas).toContain(area.id);
      await page.locator(`[data-group="${area.id}"] button.head, [data-card="${area.id}"]`).first().click();
      for (const item of chain.slice(chain.findIndex((i) => area.members.includes(i.id)))) {
        const target = page.locator(`[data-card="${item.id}"], [data-group="${item.id}"] button.head`).first();
        await expect(target, `${item.id} on the canvas`).toBeVisible();
        await target.click();
      }
      await expect(page).toHaveURL(new RegExp(`#/node\\?id=${escape(encodeURIComponent(fileNode.id))}`));
      const panel = page.getByRole("complementary", { name: "Side panel" });
      await expect(panel.getByRole("heading", { level: 2, name: f.label })).toBeVisible();
      await expect(panel.locator("p.where")).toContainText(f.file);
      await expect(panel.locator(".cm-content")).toContainText(f.line);
      const crumbs = page.getByRole("navigation", { name: "Breadcrumb" });
      await expect(crumbs).toContainText("notes");
      await expect(crumbs).toContainText(f.repo);
    }
  });

  test("a trace crosses from cli to core, and the crossing hop is marked", async ({ page }) => {
    await page.goto(base + "#/trace");
    await expect(page.getByRole("heading", { name: "Trace" })).toBeVisible();
    const pick = async (label: "From" | "To", q: string, file: string) => {
      const box = page.getByRole("searchbox", { name: label, exact: true });
      const picker = page.locator("form.picker").filter({ has: box });
      await box.fill(q);
      await picker.getByRole("button", { name: "Search" }).click();
      await page
        .getByRole("list", { name: `${label} candidates` })
        .getByRole("button")
        .filter({ hasText: new RegExp(`^${q}\\b`) })
        .filter({ hasText: file })
        .first()
        .click();
      await expect(picker.locator("strong")).toContainText(q);
    };
    await pick("From", "main", "cli/src/main.rs");
    await pick("To", "check_title", "core/src/validate.rs");
    const chain = page.getByRole("list", { name: "Trace" });
    await expect(chain.locator("li.hop > a")).toHaveText([/^main/, /^run_app/, /^create_note/, /^check_title/]);
    await expect(chain.locator("li.hop .muted").first()).toContainText("cli/src/main.rs");
    const edges = chain.locator(".edge");
    await expect(edges).toHaveCount(3);
    // run_app (cli) -> create_note (core) is the one hop between the repositories.
    await expect(chain.locator(".edge[data-crossing]")).toHaveCount(1);
    await expect(edges.nth(1)).toHaveAttribute("data-crossing", "true");
    await expect(edges.nth(1)).toContainText("Crosses repositories");
    await expect(edges.nth(1)).toContainText(/calls · INFERRED \(0\.\d\d\)/);
  });

  test("Learn has a trail through both repositories", async ({ page }) => {
    await page.goto(base);
    await expect(page.getByRole("heading", { level: 1, name: "Learn notes" })).toBeVisible();
    for (const name of ["core", "cli"]) await expect(page.locator(".chapters")).toContainText(`Follow a request in ${name}`);
    await page.getByRole("link", { name: "Start the trail" }).click();
    await expect(page.getByRole("article", { name: "Lesson" }).getByRole("heading", { level: 1 })).toBeVisible();
  });

  test("a save in one repository refreshes the map", async ({ page }) => {
    await page.goto(base + `#/explore?in=${encodeURIComponent(`file:${EDIT.shown}`)}`);
    await expect(page.locator(`[data-card="${EDIT.before}"]`)).toBeVisible();
    await expect(page.locator(`[data-card="${EDIT.card}"]`)).toHaveCount(0);
    const before = readCalls(log).length;
    const file = join(members.core!, EDIT.file);
    const t0 = performance.now();
    writeFileSync(file, readFileSync(file, "utf8") + EDIT.add);
    await expect(page.locator(`[data-card="${EDIT.card}"]`)).toBeVisible({ timeout: 90_000 });
    timing.saveToMapMs = Math.round(performance.now() - t0);
    test.info().annotations.push({ type: "save to refreshed map", description: `${timing.saveToMapMs} ms` });
    await expect(page.getByRole("status").filter({ hasText: "Graph updated" })).toContainText(/Graph updated, \d+ nodes? changed\./);
    // Only the repository that changed ran graphify, then one merge.
    const after = readCalls(log).slice(before);
    expect(after.map((c) => [c.argv[0], c.argv[0] === "update" ? c.argv[1] : ""])).toEqual([
      ["update", members.core],
      ["merge-graphs", ""],
    ]);
  });

  test("R2 and R3: graphify ran only extract, update and merge-graphs, with no key and no GRAPHIFY_* but GRAPHIFY_OUT, and wrote nothing under HOME", () => {
    const calls = readCalls(log);
    expect(calls.length).toBeGreaterThan(0);
    const commands = new Set(calls.map((c) => c.argv[0]));
    for (const c of commands) expect(ALLOWED.has(c ?? ""), `graphify ${c}`).toBe(true);
    for (const c of ["--version", "extract", "merge-graphs"]) expect(commands.has(c), `graphify ${c} ran`).toBe(true);
    // Each member was extracted in its own directory; merges ran in .cairn/system/.
    for (const [name, path] of Object.entries(members)) {
      expect(calls.some((c) => c.argv[0] === "extract" && c.argv[1] === path && c.cwd === path), `extract ${name}`).toBe(true);
    }
    for (const c of calls.filter((c) => c.argv[0] === "merge-graphs")) expect(c.cwd).toBe(join(system, ".cairn/system"));
    const canaries = Object.values(CANARIES);
    for (const c of calls) {
      const names = [...c.env.keys()];
      expect(names.filter((n) => /API_KEY|_TOKEN$|SECRET/i.test(n)), `key-like variables for graphify ${c.argv[0]}`).toEqual([]);
      expect(names.filter((n) => n.startsWith("GRAPHIFY_") && n !== "GRAPHIFY_OUT"), `GRAPHIFY_* for graphify ${c.argv[0]}`).toEqual([]);
      const values = [...c.env.values(), ...c.argv].join("\n");
      for (const v of canaries) expect(values, `graphify ${c.argv[0]}`).not.toContain(v);
      expect(c.env.get("HOME"), "graphify ran with the scratch HOME").toBe(home);
    }
    expect(existsSync(join(home, ".graphify")), "graphify wrote under HOME/.graphify").toBe(false);
  });
});
