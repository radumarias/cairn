// The teams gate (TM7, #170): "a plan from commit to team view, end to end with
// no agent". The real `cairn` on scratch git copies of rust-notes, the real
// graphify, no agent CLI reachable (see `noAgentEnv` in serve.ts) and no
// request leaving 127.0.0.1.
//
// In order:
// - The lead's checkout (`lead`): the example plan of docs/design/teams.md
//   (fixtures/plans/onboarding.toml) is added as `.cairn/plans/onboarding.toml`,
//   `cairn plan check` exits 0 on it, `cairn plan pin` pins its notes, and the
//   plan is committed. A second checkout (`fresh`) is a `git clone` of it.
// - `cairn serve` on `lead`: the plan is first in the Tour tab and on `#/paths`;
//   walking it in the player shows the lead's notes and its checkpoints; an edit
//   to `src/store.rs` turns a read step stale and the pinned note outdated.
// - Export downloads the file; `fresh`, served by a second `cairn serve`,
//   imports it; saved under `.cairn/team/` of `lead`, `#/progress?view=team`
//   shows the member, and `git status` in `lead` shows nothing under
//   `.cairn/team/`.
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { cairnBin, cleanup, commitAll, copyFixture, git, here, noAgentEnv, root, scratchDir, serve, type Running } from "./serve";

interface Checkpoint {
  choices: string[];
  expected: string[];
}
interface Step {
  id: string;
  title: string;
  focus: string[];
  source: unknown;
  note?: string | null;
  checkpoint?: Checkpoint | null;
}
interface Problem {
  kind: string;
  step?: string | null;
  message: string;
}
interface Path {
  id: string;
  kind: string;
  title: string;
  steps: Step[];
  problems?: Problem[];
}
interface Progress {
  learner: string;
  step: string;
  state: "read" | "passed" | "failed" | "stale";
  content_hash: string | null;
}
interface ProgressExport {
  schema_version: number;
  learner: string;
  exported_on: string;
  progress: Progress[];
}

/** The plan, as the lead commits it. */
const PLAN = { name: "onboarding", id: "plan:onboarding", title: "Backend onboarding" };
/** The step whose code the edit changes: `symbol = "Store"` in `src/store.rs`, with a pinned note. */
const EDITED_STEP = `${PLAN.id}/store-trait`;
/** An edit inside the `Store` trait that keeps every line where it was. */
const EDIT = {
  file: "src/store.rs",
  find: "fn load(&self, id: u64) -> Result<&Note, NotesError>;",
  replace: "fn load(&self, note_id: u64) -> Result<&Note, NotesError>;",
};
/** The graph nodes whose code the edit changes: the file and the trait. */
const EDITED_NODES = ["src_store", "src_store_store"];
/** The name typed into the export dialog, and the file the browser saves. */
const LEARNER = "Ana";
const EXPORT_FILE = "cairn-progress-ana.json";

const pathHref = (id: string, step: number) => `#/paths?${new URLSearchParams({ id, step: String(step) })}`;
const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const position = (page: Page) => page.getByTestId("position");
/** The Progress page, apart from the toolbar (which has an Export of its own). */
const progressPage = (page: Page) => page.getByRole("main", { name: "Progress canvas" });
/** A step with neither code nor focus: the player shows its note alone. */
const noteOnly = (s: Step) => s.source == null && s.focus.length === 0;

async function api<T>(page: Page, path: string): Promise<T> {
  return page.evaluate(async (p) => {
    const r = await fetch(p);
    if (!r.ok) throw new Error(`${p}: ${r.status}`);
    return r.json();
  }, path);
}

const progress = async (page: Page) => (await api<{ progress: Progress[] }>(page, "api/progress")).progress;
const plan = async (page: Page) => (await api<{ paths: Path[] }>(page, "api/paths")).paths.find((p) => p.id === PLAN.id)!;

/** `cairn plan <args> --repo <repo>`, with no agent; its exit code and output. */
function cairnPlan(repo: string, ...args: string[]): { code: number | null; out: string } {
  const r = spawnSync(cairnBin(), ["plan", ...args, "--repo", repo], { env: noAgentEnv(), encoding: "utf8", timeout: 5 * 60_000 });
  return { code: r.status, out: `${r.stdout}${r.stderr}` };
}

test.describe("Teams gate on rust-notes: a plan from commit to team view, with no agent", () => {
  test.describe.configure({ mode: "serial" });
  let scratch: string | undefined;
  /** The lead's checkout, where the plan is written and the team view is read. */
  let lead = "";
  /** A second checkout: a clone of `lead` at the commit that holds the plan. */
  let fresh = "";
  let leadServer: Running | undefined;
  let freshServer: Running | undefined;
  let base = "";
  let offHost: string[] = [];
  /** The plan as `lead` serves it before the edit. */
  let served: Path;
  /** Where the export is saved, and its text. */
  let exported = "";

  test.beforeAll(async () => {
    test.setTimeout(8 * 60_000);
    scratch = scratchDir("team-gate");
    lead = copyFixture("rust-notes", scratch);
    commitAll(lead);
    // The lead writes the plan, checks it, pins its notes and commits it.
    mkdirSync(join(lead, ".cairn/plans"), { recursive: true });
    copyFileSync(join(root, "fixtures/plans/onboarding.toml"), join(lead, `.cairn/plans/${PLAN.name}.toml`));
    const check = cairnPlan(lead, "check");
    expect(check.code, check.out).toBe(0);
    expect(check.out).toContain("plans: 1, 0 problems, 0 warnings");
    const pin = cairnPlan(lead, "pin", PLAN.name);
    expect(pin.code, pin.out).toBe(0);
    expect(pin.out).toContain(`pinned: step \`store-trait\``);
    const strict = cairnPlan(lead, "check", "--strict");
    expect(strict.code, strict.out).toBe(0);
    git(lead, "add", ".cairn/plans");
    git(lead, "commit", "-q", "--no-verify", "-m", "Add the onboarding plan");
    expect(git(lead, "show", "--name-only", "--format=", "HEAD").trim()).toBe(`.cairn/plans/${PLAN.name}.toml`);
    // The newcomer's second checkout, cloned before anything below runs.
    fresh = join(scratch, "fresh");
    git(scratch, "clone", "-q", lead, fresh);
    expect(existsSync(join(fresh, `.cairn/plans/${PLAN.name}.toml`))).toBe(true);

    leadServer = await serve(lead, { env: noAgentEnv(), log: join(here, "test-results", "team-gate-lead.log") });
    base = leadServer.url;
  });

  test.afterAll(async () => {
    await freshServer?.stop();
    await leadServer?.stop();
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

  test.afterEach(async ({ page }) => {
    expect(offHost, "requests that left 127.0.0.1").toEqual([]);
    // No agent, so nothing generated anywhere.
    await expect(page.locator(".sentence")).toHaveCount(0);
  });

  test("no agent is installed; the committed plan is served first, with no problem", async ({ page }) => {
    await page.goto(base + "#/explore");
    const agents = await api<{ agents: { installed: boolean }[]; selected: string | null }>(page, "api/agents");
    expect(agents.selected).toBeNull();
    for (const a of agents.agents) expect(a.installed).toBe(false);
    const { paths } = await api<{ paths: Path[] }>(page, "api/paths");
    served = paths[0]!;
    expect(served.id).toBe(PLAN.id);
    expect(served.kind).toBe("plan");
    expect(served.title).toBe(PLAN.title);
    expect(served.problems ?? []).toEqual([]);
    // The plan holds a note alone, the lead's notes beside code, and checkpoints.
    expect(noteOnly(served.steps[0]!)).toBe(true);
    expect(served.steps.filter((s) => s.note && !noteOnly(s)).length).toBeGreaterThan(0);
    expect(served.steps.find((s) => s.id === EDITED_STEP)?.checkpoint, "the pinned step has a checkpoint").toBeTruthy();
    // `cairn serve` kept `.cairn/team/` out of git before any file arrived.
    expect(readFileSync(join(lead, ".cairn/team/.gitignore"), "utf8")).toBe("*\n");
    expect(await progress(page)).toEqual([]);
  });

  test("the plan is first in the Tour tab, and its first step is the lead's note", async ({ page }) => {
    await page.goto(base + "#/explore");
    await page.getByRole("tab", { name: "Tour" }).click();
    const tours = page.getByRole("region", { name: "Tours" });
    const first = tours.getByRole("listitem").first().getByRole("button");
    await expect(first).toContainText("Plan");
    await expect(first).toContainText(PLAN.title);
    await first.click();
    const tour = page.getByRole("region", { name: `Tour: ${PLAN.title}` });
    await expect(tour.getByText(/^Step 1 of \d+/)).toBeVisible();
    await expect(tour.getByRole("region", { name: "From your team" })).toContainText("This plan takes about an hour.");
    // Showing the step recorded it; the player below carries on after it.
    await expect.poll(async () => (await progress(page)).map((p) => p.step)).toEqual([served.steps[0]!.id]);
  });

  test("the plan is first on #/paths, under From your team, and Start here links it", async ({ page }) => {
    await page.goto(base + "#/paths");
    const list = page.getByRole("region", { name: "Paths" });
    await expect(list.getByRole("heading", { level: 3 }).first()).toHaveText("From your team");
    const link = list.getByRole("link").first();
    await expect(link).toContainText(PLAN.title);
    await expect(link).toContainText(`Plan · ${served.steps.length} steps`);
    await expect(link).not.toContainText("problem");
    await expect(link).toHaveAttribute("href", `#/paths?id=${encodeURIComponent(PLAN.id)}`);
    // Start here points at it too.
    await page.goto(base + "#/start");
    await expect(page.getByText("Your team has a plan for this repository")).toBeVisible();
    await expect(page.getByText(`Your team has a plan for this repository: ${PLAN.title}`)).toBeVisible();
    await expect(page.getByRole("link", { name: /^(Start|Continue)$/ })).toHaveAttribute("href", `#/paths?id=${encodeURIComponent(PLAN.id)}`);
  });

  test("walking the plan in the player shows the notes and the checkpoints", async ({ page }) => {
    test.setTimeout(4 * 60_000);
    const n = served.steps.length;
    await page.goto(base + "#/paths");
    await page.getByRole("link", { name: new RegExp(`^${escape(PLAN.title)}`) }).click();
    await expect(page.getByTestId("player")).toBeVisible();
    // The Tour tab read the first step, so the player carries on at the second.
    await expect(position(page)).toHaveText(`Step 2 of ${n}`);
    await page.keyboard.press("p");
    const nav = page.getByRole("navigation", { name: `Steps of ${PLAN.title}` });
    // A note alone is drawn in the step list without a number.
    const items = nav.getByRole("listitem");
    await expect(items).toHaveCount(served.steps.length);
    await expect(items.first()).toContainText(served.steps[0]!.title);
    await expect(items.first()).not.toContainText("1.");
    await expect(items.nth(1)).toContainText(`2. ${served.steps[1]!.title}`);

    let notes = 0;
    let checkpoints = 0;
    for (const [i, step] of served.steps.entries()) {
      await expect(position(page)).toHaveText(`Step ${i + 1} of ${n}`);
      const lesson = page.getByRole("region", { name: step.title, exact: true });
      await expect(lesson).toBeVisible();
      await expect(page.getByTestId("step-problem")).toHaveCount(0);
      if (step.note) {
        const block = lesson.getByRole("region", { name: "From your team" });
        await expect(block).toContainText(step.note.trim().split("\n")[0]!);
        notes++;
      }
      if (noteOnly(step)) {
        // The note alone: no code, no lesson slot.
        await expect(lesson.locator(".code")).toHaveCount(0);
        await expect(lesson.locator(".slot")).toHaveCount(0);
      } else {
        await expect(lesson.locator(".code")).toBeVisible();
      }
      const cp = step.checkpoint;
      if (cp) {
        const form = page.getByRole("form", { name: "Checkpoint" });
        await expect(form).toBeVisible();
        expect(cp.choices.length, `${step.id}: choices`).toBeLessThanOrEqual(9);
        for (const id of cp.expected) await page.keyboard.press(String(cp.choices.indexOf(id) + 1));
        await page.keyboard.press("Enter");
        const verdict = page.getByTestId("verdict");
        await expect(verdict).toContainText("Correct.");
        await expect(verdict.locator(".edges li").first()).toBeVisible();
        checkpoints++;
      }
      if (i < n - 1) await page.keyboard.press("n");
    }
    expect(notes, "steps with a note").toBe(served.steps.filter((s) => s.note).length);
    expect(notes).toBeGreaterThanOrEqual(3);
    expect(checkpoints).toBeGreaterThan(0);
    await expect(page.getByText("You reached the end of this path.")).toBeVisible();

    // Every step is recorded: passed where it asked a question, read otherwise.
    await expect
      .poll(async () => {
        const rows = new Map((await progress(page)).map((p) => [p.step, p.state]));
        return served.steps.map((s) => rows.get(s.id));
      })
      .toEqual(served.steps.map((s) => (s.checkpoint ? "passed" : "read")));
    await page.goto(base + "#/paths");
    await expect(page.getByRole("link", { name: new RegExp(`^${escape(PLAN.title)}`) })).toContainText(`${n} of ${n} read`);
  });

  test("an edit to the code turns a read step stale and the pinned note outdated", async ({ page }) => {
    test.setTimeout(3 * 60_000);
    await page.goto(base + "#/explore");
    const before = (await progress(page)).find((p) => p.step === EDITED_STEP);
    expect(before?.state).toBe("passed");

    const file = join(lead, EDIT.file);
    const text = readFileSync(file, "utf8");
    expect(text, `${EDIT.file} still holds the line the gate edits`).toContain(EDIT.find);
    writeFileSync(file, text.replace(EDIT.find, EDIT.replace));
    expect(git(lead, "status", "--porcelain")).toContain(EDIT.file);

    // After the live refresh the step is stale: exactly the steps that show the
    // trait or the whole file, and no other.
    await expect.poll(async () => (await progress(page)).find((p) => p.step === EDITED_STEP)?.state, { timeout: 90_000 }).toBe("stale");
    const rows = await progress(page);
    expect(rows.map((p) => p.step).sort()).toEqual(served.steps.map((s) => s.id).sort());
    const touched = served.steps.filter((s) => s.focus.some((id) => EDITED_NODES.includes(id))).map((s) => s.id);
    expect(touched.length).toBeLessThan(served.steps.length);
    expect(rows.filter((p) => p.state === "stale").map((p) => p.step).sort()).toEqual(touched.sort());
    // The plan now says the lead's note was written for other code.
    const now = await plan(page);
    expect(now.problems?.map((p) => [p.kind, p.step])).toEqual([["note_outdated", EDITED_STEP]]);

    // The Progress page lists the stale lesson, linked to the player at that
    // step. It is not opened here: reading it would clear the mark, and the
    // export below carries it as it is.
    await page.goto(base + "#/progress");
    const index = served.steps.findIndex((s) => s.id === EDITED_STEP);
    const title = served.steps[index]!.title;
    const item = page.locator("ul.stale-list li", { hasText: `in ${PLAN.title}, step ${index + 1}` });
    await expect(item.getByRole("link", { name: title, exact: true })).toHaveAttribute("href", pathHref(PLAN.id, index));
    // The path list says the plan has a problem now.
    await page.goto(base + "#/paths");
    await expect(page.getByRole("link", { name: new RegExp(`^${escape(PLAN.title)}`) })).toContainText("1 problem");
  });

  test("Export downloads the file the dialog shows", async ({ page }) => {
    await page.goto(base + "#/progress");
    await progressPage(page).getByRole("button", { name: "Export" }).click();
    const dialog = page.getByRole("dialog", { name: "Export progress" });
    await dialog.getByLabel("Your name (optional)").fill(LEARNER);
    const shown = dialog.getByLabel("The file that will be saved");
    await expect(shown).toContainText(`"learner": "${LEARNER}"`);
    await expect(dialog).toContainText("This is everything in the file.");
    const save = dialog.getByRole("button", { name: "Save" });
    await expect(save).toBeEnabled();
    const [download] = await Promise.all([page.waitForEvent("download"), save.click()]);
    expect(download.suggestedFilename()).toBe(EXPORT_FILE);
    exported = join(scratch!, EXPORT_FILE);
    await download.saveAs(exported);
    // Saved outside the repository, by the browser: nothing was written into it.
    expect(git(lead, "status", "--porcelain", "--untracked-files=all")).not.toContain(EXPORT_FILE);

    const text = readFileSync(exported, "utf8");
    const file = JSON.parse(text) as ProgressExport;
    expect(file.schema_version).toBe(1);
    expect(file.learner).toBe(LEARNER);
    expect(file.exported_on).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    expect(Object.keys(file).sort()).toEqual(["exported_on", "learner", "progress", "schema_version"]);
    // One record per step walked, as the store keeps them, with no absolute path.
    expect(file.progress.map((p) => p.step).sort()).toEqual(served.steps.map((s) => s.id).sort());
    for (const p of file.progress) {
      expect(Object.keys(p).sort()).toEqual(["content_hash", "learner", "state", "step"]);
      expect(p.learner).toBe("local");
    }
    expect(file.progress.find((p) => p.step === EDITED_STEP)?.state).toBe("stale");
    expect(text).not.toContain(lead);
  });

  test("a second checkout imports the file", async ({ page }) => {
    test.setTimeout(6 * 60_000);
    expect(exported, "the export test ran").not.toBe("");
    const file = JSON.parse(readFileSync(exported, "utf8")) as ProgressExport;
    freshServer = await serve(fresh, { env: noAgentEnv(), log: join(here, "test-results", "team-gate-fresh.log") });
    const freshBase = freshServer.url;
    await page.goto(freshBase + "#/progress");
    expect(await progress(page)).toEqual([]);
    await progressPage(page).getByRole("button", { name: "Import" }).click();
    const dialog = page.getByRole("dialog", { name: "Import progress" });
    await dialog.getByLabel("A progress file").setInputFiles(exported);
    // Whose file it is, before anything is merged.
    await expect(dialog).toContainText(LEARNER);
    await expect(dialog).toContainText(file.exported_on);
    await expect(dialog).toContainText("cannot be undone");
    await dialog.getByRole("button", { name: "Import" }).click();
    await expect(dialog.getByRole("status")).toHaveText(`Added ${file.progress.length}, updated 0, kept 0, unknown 0.`);

    // Every record is stored here. The steps the edit staled arrived stale, but
    // their hash is this checkout's (the edit was never committed), so they are
    // read here.
    expect(file.progress.filter((p) => p.state === "stale").map((p) => p.step)).toContain(EDITED_STEP);
    const mine = new Map((await progress(page)).map((p) => [p.step, p]));
    for (const p of file.progress) {
      const want = p.state === "stale" ? "read" : p.state;
      expect(mine.get(p.step)?.state, p.step).toBe(want);
      expect(mine.get(p.step)?.content_hash, p.step).toBe(p.content_hash);
    }
    // Importing the same file twice changes nothing the second time.
    const again = await page.evaluate(
      async (body) => (await fetch("api/progress/import", { method: "POST", headers: { "content-type": "application/json" }, body })).json(),
      readFileSync(exported, "utf8"),
    );
    expect(again).toEqual({ added: 0, updated: 0, kept: file.progress.length, unknown: 0 });
    await page.goto(freshBase + "#/paths");
    const n = served.steps.length;
    await expect(page.getByRole("link", { name: new RegExp(`^${escape(PLAN.title)}`) })).toContainText(`${n} of ${n} read`);
  });

  test("with the file under .cairn/team/ of the first checkout, the team view shows the member", async ({ page }) => {
    expect(exported, "the export test ran").not.toBe("");
    const file = JSON.parse(readFileSync(exported, "utf8")) as ProgressExport;
    copyFileSync(exported, join(lead, ".cairn/team", EXPORT_FILE));

    await page.goto(base + "#/progress");
    await progressPage(page).getByRole("link", { name: "Team view" }).click();
    await expect(page).toHaveURL(/#\/progress\?view=team$/);
    const table = page.locator("table.team").first();
    const row = table.getByRole("row").filter({ has: page.getByRole("rowheader", { name: new RegExp(LEARNER) }) });
    await expect(row).toHaveCount(1);
    await expect(row.getByRole("rowheader")).toContainText(`${EXPORT_FILE}, ${file.exported_on}`);
    // Judged against this checkout: the steps the edit touched changed since
    // they were read, the rest are read.
    const n = served.steps.length;
    const changed = file.progress.filter((p) => p.state === "stale").length;
    expect(changed).toBeGreaterThan(0);
    const columns = await table.getByRole("columnheader").allInnerTexts();
    const col = columns.findIndex((c) => c.startsWith(PLAN.title));
    expect(col, "the plan's column").toBe(1);
    expect(columns[col]).toContain("1 problem");
    await expect(row.getByRole("cell").nth(col - 1)).toHaveText(`${n - changed} of ${n}, ${changed} changed since`);

    // The plan's steps against the member, with its problem in this checkout.
    await table.getByRole("columnheader").nth(col).getByRole("link", { name: PLAN.title }).click();
    await expect(page).toHaveURL(new RegExp(`view=team&plan=${escape(encodeURIComponent(PLAN.id))}$`));
    await expect(page.getByRole("heading", { level: 4, name: PLAN.title })).toBeVisible();
    await expect(page.locator(".problems-list")).toContainText("earlier version");
    const steps = page.locator("table.team.steps");
    const index = served.steps.findIndex((s) => s.id === EDITED_STEP);
    const stepRow = steps.getByRole("row").filter({ has: page.getByRole("rowheader", { name: `${index + 1}. ${served.steps[index]!.title}`, exact: true }) });
    await expect(stepRow.getByRole("cell")).toHaveText("changed since");
    await expect(steps.locator("td[data-state=unread]")).toHaveCount(0);
    // Nothing was merged: the lead's own progress is as it was.
    expect((await progress(page)).length).toBe(served.steps.length);
  });

  test("reading the stale step again shows the outdated note's notice and clears the mark", async ({ page }) => {
    const index = served.steps.findIndex((s) => s.id === EDITED_STEP);
    await page.goto(base + "#/progress");
    await progressPage(page).locator("ul.stale-list li").getByRole("link", { name: served.steps[index]!.title, exact: true }).click();
    await expect(page).toHaveURL(new RegExp(`${escape(pathHref(PLAN.id, index))}$`));
    await expect(position(page)).toHaveText(`Step ${index + 1} of ${served.steps.length}`);
    await expect(page.getByTestId("step-problem")).toHaveText(/earlier version of this code/);
    // The player also says the step changed since it was read, and marks it in the list.
    await expect(page.getByTestId("stale-note")).toContainText("Changed since you last read this.");
    await expect(page.getByRole("navigation", { name: `Steps of ${PLAN.title}` }).getByRole("listitem").nth(index).locator(".mark")).toHaveText("!");
    await expect(page.getByRole("region", { name: "From your team" })).toContainText(served.steps[index]!.note!);
    await expect.poll(async () => (await progress(page)).find((p) => p.step === EDITED_STEP)?.state).toBe("read");
  });

  test("git status shows nothing under .cairn/team/", async () => {
    const saved = join(lead, ".cairn/team", EXPORT_FILE);
    expect(existsSync(saved), "the member's file is there").toBe(true);
    const status = git(lead, "status", "--porcelain", "--untracked-files=all", "--ignored=no");
    expect(status.split("\n").filter((l) => l.includes(".cairn/team"))).toEqual([]);
    // Ignored by the `.gitignore` Cairn wrote, not by luck.
    expect(git(lead, "check-ignore", "-v", `.cairn/team/${EXPORT_FILE}`)).toContain(".cairn/team/.gitignore");
    // Only the edit and Cairn's own local files are outside the commit.
    expect(status).toContain(EDIT.file);
  });
});
