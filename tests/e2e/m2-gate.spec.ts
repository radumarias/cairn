// The M2 gate (#27): "A full learning path runs end to end with no agent
// configured." The real `cairn serve` on a scratch git copy of rust-notes, the
// real graphify, and no agent CLI reachable (see `noAgentEnv` in serve.ts).
//
// In order, on one server (progress is kept in the copy's `.cairn/`):
// (a) the first path the curriculum lists is completed with the keyboard only,
//     every checkpoint answered (one wrong first, then retried);
// (b) a function a read lesson shows is edited on disk: after the live refresh
//     the lesson is stale on the canvas and on the Progress page, whose link
//     opens the player at that step;
// (c) change prep's reading list opens in the same player.
// Paths, Progress and Change prep are reached through the toolbar, not by URL.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { cleanup, commitAll, copyFixture, git, here, noAgentEnv, scratchDir, serve, type Running } from "./serve";

interface Checkpoint {
  choices: string[];
  expected: string[];
}
interface Step {
  id: string;
  title: string;
  focus: string[];
  checkpoint?: Checkpoint | null;
}
interface Path {
  id: string;
  kind: string;
  title: string;
  steps: Step[];
}
interface Progress {
  step: string;
  state: "read" | "passed" | "failed" | "stale";
}

/** The edit (b) makes: the body of `check_title`, which the Orientation path shows. */
const EDIT = { file: "src/validate.rs", find: "n == 0", replace: "n < 1" };

/** The player's URL, as `pathHref` in ui/src/features/paths/url.ts builds it. */
const pathHref = (id: string, step: number) => `#/paths?${new URLSearchParams({ id, step: String(step) })}`;
const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** Matches the page URL when it ends with the player at `step`. */
const atStep = (id: string, step: number) => new RegExp(`${escape(pathHref(id, step))}$`);

async function api<T>(page: Page, path: string): Promise<T> {
  return page.evaluate(async (p) => {
    const r = await fetch(p);
    if (!r.ok) throw new Error(`${p}: ${r.status}`);
    return r.json();
  }, path);
}

const progress = async (page: Page) => (await api<{ progress: Progress[] }>(page, "api/progress")).progress;

/** Open a view from the toolbar's "More" menu, as a reader would. */
async function openFromMore(page: Page, label: string) {
  const views = page.getByRole("navigation", { name: "Views" });
  await views.locator("details.more > summary").click();
  await views.getByRole("link", { name: label, exact: true }).click();
}

const position = (page: Page) => page.getByTestId("position");

test.describe("M2 gate on rust-notes", () => {
  test.describe.configure({ mode: "serial" });
  let scratch: string | undefined;
  let repo = "";
  let server: Running | undefined;
  let base = "";
  let offHost: string[] = [];
  /** The path (a) completes, as the server lists it. */
  let first: Path;

  test.beforeAll(async () => {
    test.setTimeout(6 * 60_000);
    scratch = scratchDir("m2-gate");
    repo = copyFixture("rust-notes", scratch);
    commitAll(repo);
    server = await serve(repo, { env: noAgentEnv(), log: join(here, "test-results", "m2-gate.log") });
    base = server.url;
  });

  test.afterAll(async () => {
    await server?.stop();
    cleanup(scratch);
  });

  test.beforeEach(async ({ page }) => {
    offHost = [];
    await page.addInitScript(() => {
      localStorage.setItem("cairn.welcome", "seen");
      localStorage.setItem("cairn.theme", "dark");
    });
    await page.setViewportSize({ width: 1440, height: 900 });
    // Nothing leaves the machine.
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

  test("no agent is installed, and the curriculum is built from graphify's graph", async ({ page }) => {
    await page.goto(base + "#/explore");
    const agents = await api<{ agents: { id: string; installed: boolean }[] }>(page, "api/agents");
    expect(agents.agents.length).toBeGreaterThan(0);
    for (const a of agents.agents) expect(a.installed, `${a.id} installed`).toBe(false);
    const info = await api<{ graphify_version: string }>(page, "api/repo");
    expect(info.graphify_version).toMatch(/^0\.9\./);
    const { paths } = await api<{ paths: Path[] }>(page, "api/paths");
    expect(paths.length).toBeGreaterThan(1);
    first = paths[0]!;
    // The learning order opens with the orientation path.
    expect(first.kind).toBe("orientation");
    expect(first.steps.length).toBeGreaterThan(1);
    expect(first.steps.some((s) => s.checkpoint), "the path has checkpoints").toBe(true);
    // Its checkpoints are answerable from the graph: the expected ids are among the choices.
    for (const s of first.steps) {
      if (s.checkpoint) for (const e of s.checkpoint.expected) expect(s.checkpoint.choices).toContain(e);
    }
    expect(await progress(page)).toEqual([]);
  });

  test("(a) the first path, completed with its checkpoints by the keyboard alone", async ({ page }) => {
    const n = first.steps.length;
    await page.goto(base + "#/explore");
    await openFromMore(page, "Paths");
    await expect(page).toHaveURL(/#\/paths$/);
    const link = page.getByRole("link", { name: new RegExp(`^${escape(first.title)}`) });
    await expect(link).toContainText(`${n} steps`);
    await expect(link).not.toContainText("read");
    // From here on, keys only.
    await link.focus();
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("player")).toBeVisible();
    await expect(page.getByRole("navigation", { name: `Steps of ${first.title}` })).toBeVisible();

    // The help lists the player's keys; with the search palette open they do nothing.
    await page.keyboard.press("?");
    const help = page.getByRole("dialog", { name: "Keyboard shortcuts" });
    await expect(help).toContainText("Path player");
    await expect(help).toContainText("Next step");
    await page.keyboard.press("Escape");
    await expect(help).toBeHidden();
    await expect(position(page)).toHaveText(`Step 1 of ${n}`);
    await page.keyboard.press("/");
    const palette = page.getByRole("dialog", { name: "Search symbols" });
    await expect(palette).toBeVisible();
    await page.keyboard.press("n");
    // Focus leaves the palette while it stays open: still no step change.
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    expect(await page.evaluate(() => document.activeElement === document.body)).toBe(true);
    await expect(palette).toBeVisible();
    await page.keyboard.press("n");
    await page.keyboard.press("Escape");
    await expect(palette).toBeHidden();
    await expect(position(page)).toHaveText(`Step 1 of ${n}`);

    let retried = false;
    for (const [i, step] of first.steps.entries()) {
      await expect(position(page)).toHaveText(`Step ${i + 1} of ${n}`);
      await expect(page).toHaveURL(atStep(first.id, i));
      const lesson = page.getByRole("region", { name: step.title });
      await expect(lesson).toBeVisible();
      // No agent: the lesson is the graph's own words, and the code is shown.
      await expect(lesson.locator(".lesson article").first()).toBeVisible();
      await expect(lesson.locator(".code")).toBeVisible();
      const cp = step.checkpoint;
      if (cp) {
        const form = page.getByRole("form", { name: "Checkpoint" });
        await expect(form).toBeVisible();
        // The player picks choices 1 to 9 by key.
        expect(cp.choices.length, `${step.id}: choices`).toBeLessThanOrEqual(9);
        const right = cp.expected.map((id) => cp.choices.indexOf(id));
        if (!retried) {
          // One wrong answer first, then `r` to try again.
          const wrong = cp.choices.findIndex((id) => !cp.expected.includes(id));
          expect(wrong, `${step.id}: a choice that is not an answer`).toBeGreaterThanOrEqual(0);
          await page.keyboard.press(String(wrong + 1));
          await page.keyboard.press("Enter");
          await expect(page.getByTestId("verdict")).toContainText("Not quite.");
          await page.keyboard.press("r");
          await expect(page.getByTestId("verdict")).toBeHidden();
          retried = true;
        }
        for (const k of right) await page.keyboard.press(String(k + 1));
        await page.keyboard.press("Enter");
        const verdict = page.getByTestId("verdict");
        await expect(verdict).toContainText("Correct.");
        // The verdict cites the graph's edge.
        await expect(verdict.locator(".edges li").first()).toBeVisible();
      }
      if (i < n - 1) await page.keyboard.press("n");
    }
    expect(retried, "the path had a checkpoint to get wrong").toBe(true);
    await expect(page.getByText("You reached the end of this path.")).toBeVisible();

    // The server recorded every step: passed where there was a checkpoint, read otherwise.
    await expect
      .poll(async () => {
        const rows = new Map((await progress(page)).map((p) => [p.step, p.state]));
        return first.steps.map((s) => rows.get(s.id));
      })
      .toEqual(first.steps.map((s) => (s.checkpoint ? "passed" : "read")));

    await page.keyboard.press("p");
    await expect(position(page)).toHaveText(`Step ${n - 1} of ${n}`);
    // Back to the list: the path is read to the end.
    await page.goto(base + "#/paths");
    await expect(page.getByRole("link", { name: new RegExp(`^${escape(first.title)}`) })).toContainText(`${n} of ${n} read`);
  });

  test("(b) an edit to the code turns the lesson stale, on the canvas and the Progress page", async ({ page }) => {
    test.setTimeout(3 * 60_000);
    // Steps of the first path that show `check_title`: the edit must stale them.
    const touched = first.steps.filter((s) => s.focus.includes("src_validate_check_title"));
    expect(touched.length, "the path shows check_title").toBeGreaterThan(0);

    await page.goto(base + "#/explore");
    await expect(page.getByTestId("canvas-level")).toContainText(/\d+ areas/);
    const toggle = page.getByRole("button", { name: "Progress", exact: true });
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-pressed", "true");
    const badge = (word: string) => page.locator("[data-card], [data-group]").locator(".badge", { hasText: new RegExp(`^${word}$`) });
    await expect(badge("read").first()).toBeVisible();
    await expect(badge("stale")).toHaveCount(0);

    const file = join(repo, EDIT.file);
    const text = readFileSync(file, "utf8");
    expect(text, `${EDIT.file} still holds the line the gate edits`).toContain(EDIT.find);
    writeFileSync(file, text.replace(EDIT.find, EDIT.replace));
    expect(git(repo, "status", "--porcelain")).toContain(EDIT.file);

    // The live refresh reloads the canvas marks by itself.
    await expect(badge("stale").first()).toBeVisible({ timeout: 90_000 });
    const stale = (await progress(page)).filter((p) => p.state === "stale").map((p) => p.step);
    for (const s of touched) expect(stale).toContain(s.id);
    // Nothing the learner had not read goes stale.
    const read = new Set(first.steps.map((s) => s.id));
    for (const s of stale) expect(read.has(s), `${s} stale`).toBe(true);

    // The Overview graph's progress overlay reads the same report, and stays on.
    await page.getByRole("navigation", { name: "Views" }).getByRole("link", { name: "Overview graph" }).click();
    await page.getByRole("checkbox", { name: "Learning progress" }).check();
    await expect(page.getByLabel("Learning progress legend")).toContainText("Stale");
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expect(page.getByRole("checkbox", { name: "Learning progress" })).toBeChecked();

    await openFromMore(page, "Progress");
    const list = page.locator("ul.stale-list");
    const target = touched[0]!;
    const index = first.steps.indexOf(target);
    const item = list.locator("li", { hasText: target.title }).filter({ hasText: `step ${index + 1}` });
    await expect(item).toContainText(`in ${first.title}, step ${index + 1}`);
    // Continue goes to a stale lesson first.
    const firstStale = first.steps.findIndex((s) => stale.includes(s.id));
    await expect(page.getByRole("link", { name: /^Continue: / })).toHaveAttribute("href", pathHref(first.id, firstStale));
    await item.getByRole("link", { name: target.title }).click();
    await expect(page).toHaveURL(atStep(first.id, index));
    await expect(position(page)).toHaveText(`Step ${index + 1} of ${first.steps.length}`);

    // Reading it again (the link did) clears the mark.
    await expect.poll(async () => (await progress(page)).find((p) => p.step === target.id)?.state).toBe("read");
    await openFromMore(page, "Progress");
    // Loaded first: an empty list while the page still says "Loading" proves nothing.
    await expect(page.getByRole("heading", { name: "Stale lessons" })).toBeVisible();
    await expect(list.locator("li", { hasText: target.title }).filter({ hasText: `step ${index + 1}` })).toHaveCount(0);
  });

  test("(c) change prep's reading list opens in the path player", async ({ page }) => {
    await page.goto(base + "#/explore");
    await openFromMore(page, "Change prep");
    await expect(page.getByRole("heading", { name: "Change prep" })).toBeVisible();
    await page.getByRole("searchbox", { name: "Symbol to change" }).fill("save");
    await page.getByRole("button", { name: "Find" }).click();
    await page.getByRole("list", { name: "Matches" }).getByRole("button", { name: /save/ }).filter({ hasText: "src/store.rs" }).first().click();
    const reading = page.locator("a.reading");
    await expect(reading).toBeVisible();
    const name = (await reading.textContent())!.trim();
    const m = name.match(/^(.*) \((\d+) steps?\)$/);
    expect(m, `reading link "${name}"`).toBeTruthy();
    const [, title, count] = m!;
    await reading.click();
    await expect(page.getByTestId("player")).toBeVisible();
    await expect(page.getByRole("navigation", { name: `Steps of ${title}` })).toBeVisible();
    await expect(position(page)).toHaveText(`Step 1 of ${count}`);
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expect(page.locator(".code")).toBeVisible();
    if (Number(count) > 1) {
      await page.keyboard.press("n");
      await expect(position(page)).toHaveText(`Step 2 of ${count}`);
    }
  });
});
