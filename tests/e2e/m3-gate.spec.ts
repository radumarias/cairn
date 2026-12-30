// The M3 gate (#40): "Every generated sentence cites a file and line, through a
// local agent CLI and with no API key." The real `cairn serve` on a scratch git
// copy of rust-notes with the real graphify, in two runs:
//
// - With an agent: `fake-agent` (crates/cairn-agent) copied to a scratch
//   directory as `claude`, reached through CAIRN_CLAUDE_BIN, in its `cite`
//   scenario: it answers each narration and Ask prompt from the source blocks
//   the prompt shows, and adds one sentence citing a line it was never shown,
//   which Cairn must drop. Narration in the path player, the node panel's
//   Explain, Ask, change prep's reading list, and a stale lesson written again
//   after an edit on disk. After each, every generated sentence on screen is
//   checked for a valid `file:line` citation.
//   The domain view is built by `cairn bake` from fake-agent's domain-shaped
//   answer, and every step of its flow shows a `file:line` for each node it
//   cites; a step that cites a node the prompt did not list is dropped.
// - With no agent: every screen opens and shows its fallback, and no
//   generated sentence appears.
//
// In both, nothing asks for or sends an API key: not the served UI, not a
// request, not the agent's command line or environment (whose variable names
// fake-agent records).
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, type Locator, type Page, type Request } from "@playwright/test";
import { cairnBin, cleanup, commitAll, copyFixture, git, here, noAgentEnv, scratchDir, serve, type Running } from "./serve";

interface Step {
  id: string;
  title: string;
  focus: string[];
  slot: { kind: string; id: string };
}
interface Path {
  id: string;
  kind: string;
  title: string;
  steps: Step[];
}
interface Citation {
  file: string;
  line: number;
}
interface NarrationView {
  narration: { sentences: { text: string; citations: Citation[] }[] } | null;
  stale: boolean;
}
/** One `-p` call as fake-agent records it. */
interface Call {
  args: string[];
  env: string[];
  stdin: string;
}

/** fake-agent's sentence with a citation outside what it was shown (`UNSHOWN` in fake-agent.rs). */
const UNSHOWN = "fake-agent: this sentence cites a line it was never shown.";
/** fake-agent's domain-view step that cites a node the prompt did not list, and that node (`UNLISTED_*` in fake-agent.rs). */
const UNLISTED_STEP = "fake-agent: this step cites a node it was never shown.";
const UNLISTED_NODE = "fake-agent-unlisted-node";
/** What every sentence fake-agent writes starts with. */
const GENERATED = "fake-agent:";
/** The edit that turns a lesson stale: the body of `check_title`, as in the M2 gate. */
const EDIT = { file: "src/validate.rs", find: "n == 0", replace: "n < 1" };
/**
 * Key-like variables set in the server's environment. Cairn must pass none of
 * them to the agent; their values must never reach a request or a call.
 */
const CANARY = "cairn-gate-canary-not-a-key";
const CANARY_VARS = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "OPENAI_API_KEY", "GEMINI_API_KEY", "GOOGLE_API_KEY"];
/** Wording or fields that would ask for a key, in the UI or in a request. */
const KEY_WORDS = /api[\s_-]?key|apikey|x-api-key|secret[\s_-]?key|access[\s_-]?key|bearer\s/i;

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const pathHref = (id: string, step: number) => `#/paths?${new URLSearchParams({ id, step: String(step) })}`;

async function api<T>(page: Page, path: string): Promise<T> {
  return page.evaluate(async (p) => {
    const r = await fetch(p);
    if (!r.ok) throw new Error(`${p}: ${r.status}`);
    return r.json();
  }, path);
}

/** Open a view from the toolbar's "More" menu, as a reader would. */
async function openFromMore(page: Page, label: string) {
  const views = page.getByRole("navigation", { name: "Views" });
  // It carries the name of the view that is open when that is one of its own.
  await views.getByRole("button").click();
  await views.getByRole("link", { name: label, exact: true }).click();
}

/** Every request the page makes, and those that tried to leave 127.0.0.1. */
function watch(page: Page) {
  const seen: Request[] = [];
  const offHost: string[] = [];
  page.on("request", (r) => seen.push(r));
  return { seen, offHost };
}

/** No request carries a key, asks for one, or holds a canary value. */
async function expectNoKeyInRequests(seen: Request[]) {
  for (const r of seen) {
    const headers = await r.allHeaders();
    for (const [name, value] of Object.entries(headers)) {
      expect(name, `${r.url()}: header ${name}`).not.toMatch(/authorization|api[-_]?key|x-goog|openai|anthropic/i);
      expect(value, `${r.url()}: header ${name}`).not.toContain(CANARY);
    }
    expect(r.url()).not.toMatch(KEY_WORDS);
    expect(r.url()).not.toContain(CANARY);
    const body = r.postData() ?? "";
    expect(body, `${r.url()}: body`).not.toMatch(KEY_WORDS);
    expect(body, `${r.url()}: body`).not.toContain(CANARY);
  }
}

/** A screen asks for no key: no password field, no key wording. */
async function expectNoKeyOnScreen(page: Page) {
  await expect(page.locator('input[type="password"]')).toHaveCount(0);
  expect(await page.locator("body").innerText()).not.toMatch(KEY_WORDS);
}

/**
 * The citation-coverage check. Every generated sentence the page shows is in a
 * `.sentence` with at least one `file:line` citation; each cited file is in
 * the repository and the line inside it; and, where `shown` is given, the line
 * is inside a source block shown to the agent in this run. (The validator's
 * own rule is narrower, the blocks of that one prompt; fake-agent's planted
 * sentence tests it, citing the prompt's own file past every block of it.)
 * The planted sentence never appears, and no generated text shows outside a
 * cited sentence. Returns how many sentences `scope` holds.
 */
async function expectCited(page: Page, scope: Locator, repo: string, shown?: Block[]): Promise<number> {
  const sentences = await scope.locator(".sentence").evaluateAll((els) =>
    els.map((e) => ({
      text: (e.firstChild?.textContent ?? "").trim(),
      cites: [...e.querySelectorAll("button.cite")].map((b) => b.textContent ?? ""),
    })),
  );
  for (const s of sentences) {
    expect(s.cites.length, `"${s.text}" has a citation`).toBeGreaterThan(0);
    for (const c of s.cites) {
      const m = c.match(/^(.+):(\d+)$/);
      expect(m, `citation "${c}" is file:line`).toBeTruthy();
      const [, file, n] = m!;
      const line = Number(n);
      const path = join(repo, file!);
      expect(existsSync(path), `${c}: the file is in the repository`).toBe(true);
      // A final newline ends the last line; it does not start another.
      const lines = readFileSync(path, "utf8").replace(/\n$/, "").split("\n").length;
      expect(line, `${c}: the line is in the file`).toBeGreaterThanOrEqual(1);
      expect(line, `${c}: the line is in the file`).toBeLessThanOrEqual(lines);
      if (shown) {
        expect(
          shown.some((b) => b.file === file && b.start <= line && line <= b.end),
          `${c}: the agent was shown that line`,
        ).toBe(true);
      }
    }
  }
  // Nothing generated outside a cited sentence, anywhere on the page.
  const all = await page.locator("body").innerText();
  expect(all).not.toContain(UNSHOWN);
  const onPage = all.split(GENERATED).length - 1;
  // Both sides count what is on screen: innerText leaves hidden text out.
  const cited = await page.locator(".sentence").filter({ hasText: GENERATED, visible: true }).count();
  expect(onPage, "generated sentences outside a cited sentence").toBe(cited);
  return sentences.length;
}

interface Block {
  file: string;
  start: number;
  end: number;
}

test.describe("M3 gate on rust-notes, with fake-agent as Claude Code", () => {
  test.describe.configure({ mode: "serial" });
  let scratch: string | undefined;
  let repo = "";
  let agentDir = "";
  let agentEnv: NodeJS.ProcessEnv = {};
  let server: Running | undefined;
  let base = "";
  let watched: ReturnType<typeof watch>;
  /** The first path the curriculum lists. */
  let first: Path;

  const calls = (): Call[] => {
    const file = join(agentDir, "calls.jsonl");
    if (!existsSync(file)) return [];
    return readFileSync(file, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((l) => JSON.parse(l) as Call);
  };
  /** Every source block any call showed the agent. */
  const shown = (): Block[] =>
    calls().flatMap((c) =>
      [...c.stdin.matchAll(/^BEGIN SOURCE (.+) lines (\d+)-(\d+)$/gm)].map((m) => ({ file: m[1]!, start: Number(m[2]), end: Number(m[3]) })),
    );

  test.beforeAll(async () => {
    test.setTimeout(6 * 60_000);
    scratch = scratchDir("m3-gate");
    repo = copyFixture("rust-notes", scratch);
    commitAll(repo);
    // fake-agent reads its scenario from a file beside it, because Cairn
    // gives the agent no variable of its own.
    agentDir = join(scratch, "agent");
    mkdirSync(agentDir);
    const fake = process.env.CAIRN_FAKE_AGENT ?? join(cairnBin(), "..", "fake-agent");
    expect(existsSync(fake), `${fake} (cargo build -p cairn-agent --bin fake-agent)`).toBe(true);
    copyFileSync(fake, join(agentDir, "claude"));
    writeFileSync(join(agentDir, "fake-agent.json"), JSON.stringify({ call: "cite", record: join(agentDir, "calls.jsonl") }));
    const env = noAgentEnv({
      CAIRN_CLAUDE_BIN: join(agentDir, "claude"),
      ...Object.fromEntries(CANARY_VARS.map((k) => [k, CANARY])),
    });
    agentEnv = env;
    server = await serve(repo, { env, log: join(here, "test-results", "m3-gate.log") });
    base = server.url;
    // Here, not in a test, so a test run on its own still has it.
    const r = await fetch(base + "api/paths");
    expect(r.ok).toBe(true);
    first = ((await r.json()) as { paths: Path[] }).paths[0]!;
  });

  test.afterAll(async () => {
    await server?.stop();
    cleanup(scratch);
  });

  test.beforeEach(async ({ page }) => {
    watched = watch(page);
    await page.addInitScript(() => {
      localStorage.setItem("cairn.welcome", "seen");
      localStorage.setItem("cairn.theme", "dark");
    });
    await page.setViewportSize({ width: 1440, height: 900 });
    // Nothing leaves the machine.
    await page.route(
      (u) => u.hostname !== "127.0.0.1",
      (route) => {
        watched.offHost.push(route.request().url());
        return route.abort();
      },
    );
  });

  test.afterEach(async () => {
    expect(watched.offHost, "requests that left 127.0.0.1").toEqual([]);
    await expectNoKeyInRequests(watched.seen);
  });

  test("the agent is fake-agent, found through CAIRN_CLAUDE_BIN, and Settings is in the toolbar", async ({ page }) => {
    await page.goto(base + "#/explore");
    const agents = await api<{ agents: { id: string; installed: boolean; signed_in: boolean }[]; selected: string | null }>(page, "api/agents");
    expect(agents.selected).toBe("claude-code");
    for (const a of agents.agents) {
      expect(a.installed, `${a.id} installed`).toBe(a.id === "claude-code");
      expect(a.signed_in, `${a.id} signed in`).toBe(a.id === "claude-code");
    }
    expect(first.steps.length).toBeGreaterThan(1);

    await openFromMore(page, "Settings");
    await expect(page).toHaveURL(/#\/settings$/);
    const settings = page.getByRole("region", { name: "Settings" });
    await expect(settings.getByRole("radio", { name: "claude-code" })).toBeChecked();
    await expect(settings).toContainText("signed in");
    await expect(settings.getByRole("radiogroup", { name: "Reader level" })).toBeVisible();
    await expectNoKeyOnScreen(page);
  });

  test("the served UI never asks for a key", async ({ page }) => {
    const reads: Promise<{ url: string; type: string; text: string }>[] = [];
    page.on("response", (r) => {
      const type = r.request().resourceType();
      if (["document", "script", "stylesheet"].includes(type)) reads.push(r.text().then((text) => ({ url: r.url(), type, text })));
    });
    await page.goto(base + "#/settings");
    await expect(page.getByRole("region", { name: "Settings" })).toBeVisible();
    // Every chunk the page loads, lazy ones included, before reading them.
    await page.waitForLoadState("networkidle");
    const bodies = await Promise.all(reads);
    for (const type of ["document", "script", "stylesheet"]) expect(bodies.some((b) => b.type === type), type).toBe(true);
    for (const b of bodies) {
      expect(b.text.length, b.url).toBeGreaterThan(0);
      expect(b.text, b.url).not.toMatch(KEY_WORDS);
      expect(b.text, b.url).not.toMatch(/type\s*[=:]\s*["']password["']/);
    }
  });

  test("narration in the path player: every lesson of the first path, each sentence cited", async ({ page }) => {
    test.setTimeout(3 * 60_000);
    await page.goto(base + "#/explore");
    await openFromMore(page, "Paths");
    await page.getByRole("link", { name: new RegExp(`^${escape(first.title)}`) }).click();
    await expect(page.getByTestId("player")).toBeVisible();
    for (const [i, step] of first.steps.entries()) {
      await expect(page.getByTestId("position")).toHaveText(`Step ${i + 1} of ${first.steps.length}`);
      const lesson = page.getByRole("region", { name: step.title });
      const slot = lesson.locator(`.slot[data-slot-kind="${step.slot.kind}"][data-slot-id="${step.slot.id}"]`);
      await expect(slot.locator(".sentence").first()).toBeVisible({ timeout: 30_000 });
      await expect(slot.locator(".fallback-note")).toHaveCount(0);
      const n = await expectCited(page, lesson, repo, shown());
      expect(n, `${step.id}: sentences`).toBeGreaterThan(0);
      // The server cached what the player shows, under the step's slot.
      const view = await api<NarrationView>(page, `api/narration?${new URLSearchParams({ kind: step.slot.kind, id: step.slot.id })}`);
      expect(view.stale).toBe(false);
      expect(view.narration?.sentences.length).toBe(n);
      if (i < first.steps.length - 1) await page.keyboard.press("n");
    }
    // The lessons were written by POST /api/narration, which named only the slot.
    const posts = watched.seen.filter((r) => r.method() === "POST" && new URL(r.url()).pathname.endsWith("/api/narration"));
    expect(posts.length).toBeGreaterThan(0);
    for (const r of posts) expect(Object.keys(r.postDataJSON()).sort()).toEqual(["id", "kind", "level"]);
    // A citation shows the code at its line: in the player's own code view when
    // that holds the line (no second view), else in the citation's peek.
    const cite = page.locator(".lesson .sentence button.cite").first();
    const at = (await cite.textContent())!;
    await cite.click();
    const peek = page.getByRole("region", { name: `Code at ${at}` });
    const own = page.locator(".lesson .code .cm-hl-line");
    await expect(cite).toHaveAttribute("aria-expanded", "true");
    await expect(peek.or(own.first())).toBeVisible();
    if (await peek.count()) await expect(peek.locator(".cm-hl-line")).toHaveCount(1);
    else await expect(page.getByRole("region", { name: /^Code at / })).toHaveCount(0);
    await expectNoKeyOnScreen(page);
  });

  test("the node panel reads the cache, and explains on request", async ({ page }) => {
    await page.goto(base + "#/node?id=src_store_memorystore_save");
    const panel = page.getByRole("complementary", { name: "Side panel" });
    await expect(panel.getByRole("heading", { level: 2, name: /save/ })).toBeVisible();
    const before = calls().length;
    const explain = panel.getByRole("button", { name: "Explain with the agent" });
    await expect(explain).toBeVisible();
    // Opening the node did not call the agent.
    expect(calls().length).toBe(before);
    await explain.click();
    await expect(panel.locator(".sentence").first()).toBeVisible({ timeout: 30_000 });
    expect(calls().length).toBe(before + 1);
    expect(await expectCited(page, panel, repo, shown())).toBeGreaterThan(0);
  });

  test("Ask answers with cited sentences, and a citation opens the code", async ({ page }) => {
    await page.goto(base + "#/explore");
    await openFromMore(page, "Ask");
    await page.getByLabel("Ask about this repository").fill("How does a note get saved?");
    await page.getByRole("button", { name: "Ask", exact: true }).click();
    const answer = page.locator(".answer");
    await expect(answer.locator(".sentence").first()).toBeVisible({ timeout: 30_000 });
    expect(await expectCited(page, answer, repo, shown())).toBeGreaterThan(0);
    const cite = answer.locator("button.cite").first();
    const at = (await cite.textContent())!;
    await cite.click();
    await expect(page.getByRole("region", { name: `Code at ${at}` })).toBeVisible();

    // A follow-up is part of the same conversation: the first turn stays, and the agent is told of it.
    await page.getByLabel("Ask about this repository").fill("And why?");
    await page.getByRole("button", { name: "Ask", exact: true }).click();
    await expect(page.locator(".answer")).toHaveCount(2, { timeout: 30_000 });
    expect(await expectCited(page, page.locator(".answer").last(), repo, shown())).toBeGreaterThan(0);
    expect(calls().at(-1)!.stdin).toContain("> developer: How does a note get saved?");
    await expectNoKeyOnScreen(page);
  });

  test("change prep's reading list opens in the player with cited lessons", async ({ page }) => {
    await page.goto(base + "#/explore");
    await openFromMore(page, "Change prep");
    await page.getByRole("searchbox", { name: "Symbol to change" }).fill("save");
    await page.getByRole("button", { name: "Find" }).click();
    await page.getByRole("list", { name: "Matches" }).getByRole("button", { name: /save/ }).filter({ hasText: "src/store.rs" }).first().click();
    const reading = page.locator("a.reading");
    await expect(reading).toBeVisible();
    await reading.click();
    await expect(page.getByTestId("player")).toBeVisible();
    const lesson = page.locator("section.lesson");
    await expect(lesson.locator(".sentence").first()).toBeVisible({ timeout: 30_000 });
    expect(await expectCited(page, lesson, repo, shown())).toBeGreaterThan(0);
    await expect(page.getByRole("alert")).toHaveCount(0);
  });

  test("the domain view the agent built cites a node in a file at every step, and drops the node it was not shown", async ({ page }) => {
    test.setTimeout(3 * 60_000);
    // `cairn bake` builds the view with the agent when none is kept.
    const before = calls().length;
    execFileSync(cairnBin(), ["bake", repo], { env: agentEnv, encoding: "utf8", timeout: 120_000 });
    const asked = calls().slice(before).filter((c) => c.stdin.includes("BEGIN NODES"));
    expect(asked.length, "the domain prompt was sent").toBe(1);
    const listed = [...asked[0]!.stdin.matchAll(/^- (\S+) \| /gm)].map((m) => m[1]!);
    expect(listed.length).toBeGreaterThan(0);
    expect(listed).not.toContain(UNLISTED_NODE);

    await page.goto(base + "#/domain");
    await expect(page.locator(".card .name", { hasText: "Fake domain" })).toBeVisible();
    await page.getByRole("button", { name: /Fake flow/ }).click();
    const steps = page.getByRole("list", { name: "Steps of Fake flow" }).getByRole("listitem");
    // One step per listed node the agent cited; the step that cited an unlisted node is gone.
    await expect(steps).toHaveCount(Math.min(3, listed.length));
    const body = await page.locator("body").innerText();
    expect(body).not.toContain(UNLISTED_STEP);
    expect(await page.locator('a[href*="' + UNLISTED_NODE + '"]').count()).toBe(0);
    for (const step of await steps.all()) {
      expect(await step.locator(".text").innerText()).toContain(GENERATED);
      const cites = step.locator(".cites a.cite");
      expect(await cites.count(), "the step cites a node").toBeGreaterThan(0);
      for (const c of await cites.all()) {
        const id = new URL((await c.getAttribute("href"))!.slice(1), "http://x").searchParams.get("id")!;
        expect(listed, `${id}: a node the prompt listed`).toContain(id);
        // The file and line are on the chip, not only in a tooltip.
        const at = (await c.locator(".at").innerText()).trim();
        // A node with a file and no span says so instead of showing a line.
        const m = at.match(/^(.+?)(?::(\d+)| \(no line\))$/);
        expect(m, `citation "${at}" is file:line or file (no line)`).toBeTruthy();
        const path = join(repo, m![1]!);
        expect(existsSync(path), `${at}: the file is in the repository`).toBe(true);
        const lines = readFileSync(path, "utf8").replace(/\n$/, "").split("\n").length;
        if (m![2]) {
          expect(Number(m![2])).toBeGreaterThanOrEqual(1);
          expect(Number(m![2])).toBeLessThanOrEqual(lines);
        }
      }
    }
  });

  test("an edit turns a lesson stale, and Write it again asks the agent for a fresh one", async ({ page }) => {
    test.setTimeout(3 * 60_000);
    // The first path's step whose slot holds check_title.
    const index = first.steps.findIndex((s) => s.focus.includes("src_validate_check_title"));
    expect(index, "the first path shows check_title").toBeGreaterThanOrEqual(0);
    const step = first.steps[index]!;
    const slotQuery = `api/narration?${new URLSearchParams({ kind: step.slot.kind, id: step.slot.id })}`;
    // Keep the app's own event stream, to listen on it below.
    await page.addInitScript(() => {
      const Native = window.EventSource;
      window.EventSource = class extends Native {
        constructor(url: string | URL, init?: EventSourceInit) {
          super(url, init);
          (window as unknown as { appEvents: EventSource }).appEvents = this;
        }
      };
    });
    await page.goto(base + "#/explore");
    // Written by the player test already; written here when this test runs alone.
    const written = await page.evaluate(
      async (slot) => (await fetch("api/narration", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ ...slot, level: null }) })).json(),
      step.slot,
    );
    expect((written as NarrationView).narration, "the slot has a narration").not.toBeNull();
    expect((await api<NarrationView>(page, slotQuery)).stale).toBe(false);

    // The narration turns stale as soon as the file changes, but the live
    // refresh (graphify update) lands later and makes the open view load again.
    // Listen for it, so the lesson is not reloaded while it is being checked:
    // on the app's own stream, once it is open, and after the app's listeners,
    // so that an event seen here has already made the app reload. (A stream
    // of its own could see the event before the app's does.)
    await page.waitForFunction(() => (window as unknown as { appEvents?: EventSource }).appEvents?.readyState === 1);
    await page.evaluate(() => {
      const w = window as unknown as { appEvents: EventSource; liveDone: string[] };
      w.liveDone = [];
      for (const t of ["graph_updated", "update_failed"]) w.appEvents.addEventListener(t, () => w.liveDone.push(t));
    });
    const file = join(repo, EDIT.file);
    const text = readFileSync(file, "utf8");
    expect(text).toContain(EDIT.find);
    writeFileSync(file, text.replace(EDIT.find, EDIT.replace));
    expect(git(repo, "status", "--porcelain")).toContain(EDIT.file);
    // The cached narration no longer matches the code.
    await expect.poll(async () => (await api<NarrationView>(page, slotQuery)).stale, { timeout: 90_000 }).toBe(true);
    const refreshed = () => page.evaluate(() => (window as unknown as { liveDone: string[] }).liveDone);
    await expect.poll(refreshed, { timeout: 90_000 }).toContain("graph_updated");

    const before = calls().length;
    await page.goto(base + pathHref(first.id, index));
    const lesson = page.getByRole("region", { name: step.title });
    const badge = lesson.locator(".stale .badge");
    await expect(badge).toHaveText("stale");
    // The old narration still shows, cited; reading it did not call the agent.
    expect(await expectCited(page, lesson, repo)).toBeGreaterThan(0);
    expect(calls().length).toBe(before);
    await lesson.getByRole("button", { name: "Write it again" }).click();
    await expect(badge).toHaveCount(0, { timeout: 30_000 });
    expect(calls().length).toBe(before + 1);
    // The fresh narration was written from the edited code, and cites it.
    expect(calls().at(-1)!.stdin).toContain(EDIT.replace);
    expect(await expectCited(page, lesson, repo, shown())).toBeGreaterThan(0);
    expect((await api<NarrationView>(page, slotQuery)).stale).toBe(false);
  });

  test("every agent call ran without --bare, without a key, and with the scrubbed environment", async () => {
    const all = calls();
    // After the tests above; run on its own it checks the calls it finds.
    test.skip(all.length === 0, "no agent call was made in this run");
    for (const c of all) {
      expect(c.args[0]).toBe("-p");
      expect(c.args.some((a) => a === "--bare" || a.startsWith("--bare="))).toBe(false);
      for (const k of CANARY_VARS) expect(c.env, `${k} reached the agent`).not.toContain(k);
      for (const name of c.env) expect(name, "a key-like variable reached the agent").not.toMatch(/KEY|TOKEN|SECRET|PASSWORD|CREDENTIAL/i);
      expect(JSON.stringify(c)).not.toContain(CANARY);
    }
  });
});

test.describe("M3 gate on rust-notes, with no agent: every screen works on its fallback", () => {
  test.describe.configure({ mode: "serial" });
  let scratch: string | undefined;
  let server: Running | undefined;
  let base = "";
  let watched: ReturnType<typeof watch>;

  test.beforeAll(async () => {
    test.setTimeout(6 * 60_000);
    scratch = scratchDir("m3-gate-no-agent");
    const repo = copyFixture("rust-notes", scratch);
    commitAll(repo);
    server = await serve(repo, { env: noAgentEnv(), log: join(here, "test-results", "m3-gate-no-agent.log") });
    base = server.url;
  });

  test.afterAll(async () => {
    await server?.stop();
    cleanup(scratch);
  });

  test.beforeEach(async ({ page }) => {
    watched = watch(page);
    await page.addInitScript(() => {
      localStorage.setItem("cairn.welcome", "seen");
      localStorage.setItem("cairn.theme", "dark");
    });
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.route(
      (u) => u.hostname !== "127.0.0.1",
      (route) => {
        watched.offHost.push(route.request().url());
        return route.abort();
      },
    );
  });

  test.afterEach(async ({ page }) => {
    expect(watched.offHost, "requests that left 127.0.0.1").toEqual([]);
    await expectNoKeyInRequests(watched.seen);
    // No agent, so nothing generated anywhere.
    // What Cairn itself says in Ask, from the graph, is marked as Cairn's.
    await expect(page.locator('.sentence:not([data-author="cairn"] .sentence)')).toHaveCount(0);
  });

  /** A screen that opened: its marker is visible and no error is shown. */
  async function opened(page: Page, marker: Locator) {
    await expect(marker).toBeVisible();
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expectNoKeyOnScreen(page);
  }

  test("no agent is found", async ({ page }) => {
    await page.goto(base + "#/explore");
    const agents = await api<{ agents: { id: string; installed: boolean }[]; selected: string | null }>(page, "api/agents");
    expect(agents.selected).toBeNull();
    for (const a of agents.agents) expect(a.installed, `${a.id} installed`).toBe(false);
  });

  test("Explore, Start here, the Overview graph, Trace and Progress", async ({ page }) => {
    await page.goto(base + "#/explore");
    await opened(page, page.getByTestId("canvas-level"));
    await page.goto(base + "#/start");
    await opened(page, page.getByRole("heading", { name: "Start here" }));
    await page.goto(base + "#/map");
    await opened(page, page.locator(".map"));
    await page.goto(base + "#/trace");
    await opened(page, page.getByRole("heading", { name: "Trace" }));
    await page.goto(base + "#/progress");
    await opened(page, page.getByRole("heading", { name: "Progress" }).first());
  });

  test("the path player shows the graph's own words in every lesson", async ({ page }) => {
    await page.goto(base + "#/explore");
    const { paths } = await api<{ paths: Path[] }>(page, "api/paths");
    const path = paths[0]!;
    await page.goto(base + "#/paths");
    await opened(page, page.getByRole("link", { name: new RegExp(`^${escape(path.title)}`) }));
    for (const [i, step] of path.steps.entries()) {
      await page.goto(base + pathHref(path.id, i));
      const lesson = page.getByRole("region", { name: step.title });
      await expect(lesson.locator(".fallback-note")).toBeVisible();
      await opened(page, lesson.locator(".lesson article").first());
      await expect(lesson.locator(".code")).toBeVisible();
    }
  });

  test("the node panel shows the code and its relationships; Explain is not offered", async ({ page }) => {
    await page.goto(base + "#/node?id=src_validate_check_title");
    const panel = page.getByRole("complementary", { name: "Side panel" });
    await opened(page, panel.getByRole("heading", { level: 2, name: /check_title/ }));
    await expect(panel.locator(".cm-content")).toContainText("pub fn check_title");
    await expect(panel.getByRole("heading", { name: "Relationships" })).toBeVisible();
    // With no agent ready the slot does not offer to ask one.
    await expect(panel.getByRole("button", { name: "Explain with the agent" })).toHaveCount(0);
  });

  test("Ask replies in words from the graph, and shows the matching part of it", async ({ page }) => {
    await page.goto(base + "#/ask");
    await page.getByLabel("Ask about this repository").fill("How does a note get saved?");
    await page.getByRole("button", { name: "Ask", exact: true }).click();
    await expect(page.getByText(/No local agent is ready/)).toBeVisible({ timeout: 30_000 });
    await opened(page, page.getByText(/The closest match is/));
    await expect(page.locator(".answer")).toHaveAttribute("data-author", "cairn");
    await expect(page.getByText(/Code this reply looked at/)).toBeVisible();
  });

  test("change prep and its reading list", async ({ page }) => {
    await page.goto(base + "#/change");
    await page.getByRole("searchbox", { name: "Symbol to change" }).fill("save");
    await page.getByRole("button", { name: "Find" }).click();
    await page.getByRole("list", { name: "Matches" }).getByRole("button", { name: /save/ }).filter({ hasText: "src/store.rs" }).first().click();
    await opened(page, page.locator("a.reading"));
    await page.locator("a.reading").click();
    await opened(page, page.locator("section.lesson .lesson article").first());
  });

  test("Settings says no agent is ready, and the Domain view needs one", async ({ page }) => {
    await page.goto(base + "#/settings");
    await opened(page, page.getByText(/No agent is ready\. Everything else works/));
    await page.goto(base + "#/domain");
    await opened(page, page.getByRole("heading", { name: "The domain view needs a local agent" }));
  });
});
