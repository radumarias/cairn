// The Learn milestone gate (#284): the trail, the map and the flows, with the
// real binary and no agent, on two repositories.
//
// - A copy of Cairn's own checkout, whose chapters are written in `.cairn/trail/`:
//   a chapter from start to end, a question answered in the text, in the code and
//   in the drawing, filters, a path on the map, a flow and the other way it can go.
// - A copy of rust-notes, which has no trail file: chapters and a flow made from
//   the graph alone, and a question answered on the map.
//
// No request may leave the machine. CAIRN_SELF_GRAPHIFY_OUT is as in ux-gate.spec.ts.
import { appendFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { cleanup, commitAll, copyCairn, copyFixture, fakeGraphify, here, noAgentEnv, scratchDir, serve, type Running } from "./serve";

// ---- what `GET /api/trail` says, as far as the gate reads it

interface Question {
  kind: "choose" | "line" | "file" | "order" | "part";
  text: string;
  options: string[];
  answers: number[];
  lines: number[];
  files: string[];
  parts: string[];
}
interface Stop {
  id: string;
  title: string;
  question: Question | null;
}
interface Trail {
  author: "written" | "graph";
  chapters: { id: string; title: string; aside: boolean; stops: Stop[] }[];
  flows: { id: string; ways: { title: string; steps: string[] }[] }[];
  stack: { parts: { id: string; title: string }[] } | null;
  problems: unknown[];
}

let server: Running | undefined;
let base = "";
let trail: Trail;
let offHost: string[] = [];
let faults: string[] = [];

async function start(copy: (dir: string) => string, name: string): Promise<string> {
  test.setTimeout(6 * 60_000);
  const scratch = scratchDir(name);
  const repo = copy(scratch);
  commitAll(repo);
  server = await serve(repo, { env: noAgentEnv(), log: join(here, "test-results", `${name}.log`) });
  base = server.url;
  trail = (await (await fetch(`${base}api/trail`)).json()) as Trail;
  return scratch;
}

test.beforeEach(async ({ page }) => {
  offHost = [];
  faults = [];
  await page.addInitScript(() => localStorage.setItem("cairn.welcome", "seen"));
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.emulateMedia({ reducedMotion: "reduce" });
  page.on("pageerror", (e) => faults.push(String(e)));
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
  expect(faults, "errors in the page").toEqual([]);
});

const bare = (s: string) => s.replace(/`/g, "");
/** The stop with this id, and its question. */
function stopOf(id: string): Stop & { question: Question } {
  const stop = trail.chapters.flatMap((c) => c.stops).find((s) => s.id === id);
  expect(stop?.question, `the question of ${id}`).toBeTruthy();
  return stop as Stop & { question: Question };
}

const lesson = (page: Page) => page.getByRole("article", { name: "Lesson" });
const stage = (page: Page) => page.getByRole("region", { name: "Stage" });
const quiz = (page: Page) => page.getByRole("region", { name: "Question" });
const card = (page: Page) => page.locator(".card");
const next = (page: Page) => lesson(page).getByRole("button", { name: /^Next/ });
/** Where a file is on the map, which has only pixels: a tip names what the pointer is over. */
async function onMap(page: Page, name: string): Promise<{ x: number; y: number }> {
  const at = await stage(page).locator(".mapwrap").evaluate(async (map, name) => {
    const canvas = map.querySelector("canvas")!;
    const box = canvas.getBoundingClientRect();
    for (let y = box.y + 6; y < box.bottom; y += 7) {
      for (let x = box.x + 10; x < box.right; x += 28) {
        canvas.dispatchEvent(new PointerEvent("pointermove", { clientX: x, clientY: y, pointerType: "mouse", bubbles: true }));
        await Promise.resolve();
        if (map.querySelector(".tip strong")?.textContent?.endsWith(name)) return { x, y };
      }
    }
    return null;
  }, name);
  expect(at, `${name} on the map`).not.toBeNull();
  return at!;
}

/** Answers the question of the open stop as a reader does, the right way at once. */
async function answer(page: Page, { question: q }: Stop & { question: Question }): Promise<void> {
  const box = quiz(page);
  if (q.kind === "choose") {
    const options = box.getByRole("group", { name: "Answers" }).getByRole("button");
    for (const i of q.answers) await options.nth(i).click();
    if (q.answers.length > 1) await box.getByRole("button", { name: "Check answer" }).click();
  } else if (q.kind === "order") {
    const steps = box.getByRole("group", { name: "Steps to put in order" });
    for (const o of q.options) await steps.getByRole("button", { name: bare(o) }).click();
  } else {
    await box.getByRole("button", { name: /^Answer (in the code|on the map|in the drawing)$/ }).click();
    if (q.kind === "line") await stage(page).locator(`#line-${q.lines[0]}`).click();
    else if (q.kind === "file") {
      const { x, y } = await onMap(page, q.files[0]!.split("/").at(-1)!);
      await page.mouse.click(x, y);
    }
    else await stage(page).locator(`.crate[data-k="${q.parts[0]}"]`).click();
  }
  await expect(box.getByRole("heading", { name: "Correct" })).toBeVisible();
}

/** Every stop of a chapter with the Next button, every question answered, to the page at its end. */
async function walk(page: Page, id: string): Promise<void> {
  const chapter = trail.chapters.find((c) => c.id === id)!;
  await page.goto(`${base}#/learn/${chapter.stops[0]!.id}`);
  for (const stop of chapter.stops) {
    await expect(lesson(page).getByRole("heading", { level: 1 })).toHaveText(bare(stop.title));
    await expect(stage(page).locator(".stagebody > *").first()).toBeVisible();
    if (stop.question) await answer(page, stop as Stop & { question: Question });
    await next(page).click();
  }
  await expect(page.getByRole("heading", { level: 1, name: `You finished ${chapter.title}` })).toBeVisible();
  const asked = chapter.stops.filter((s) => s.question).length;
  if (asked) await expect(page.getByText(`${asked} of ${asked} questions right at the first try.`)).toBeVisible();
}

const noAgent = async (page: Page) => {
  const { agents } = (await (await page.request.get(`${base}api/agents`)).json()) as { agents: { id: string; installed: boolean }[] };
  expect(agents.length).toBeGreaterThan(0);
  expect(agents.filter((a) => a.installed)).toEqual([]);
};

test.describe("Learn gate on cairn: chapters from trail files", () => {
  // The stand-in graphify only knows rust-notes' graph.
  test.skip(fakeGraphify(), "needs the real graphify");
  let scratch: string | undefined;

  test.beforeAll(async () => {
    scratch = await start(copyCairn, "learn-cairn");
  });
  test.afterAll(async () => {
    await server?.stop();
    cleanup(scratch);
  });

  test("the app opens on the trail; every place it names is still in the code", async ({ page }) => {
    await noAgent(page);
    expect(trail.author).toBe("written");
    expect(trail.problems).toEqual([]);
    await page.goto(base);
    await expect(page.getByRole("heading", { level: 1, name: "Learn cairn" })).toBeVisible();
    await expect(page.getByText("Eight chapters, 59 stops.")).toBeVisible();
    await expect(page.getByRole("radio")).toHaveCount(3);
    await expect(page.getByRole("link", { name: "Start the trail" })).toBeVisible();
    const chapters = page.locator(".chapters");
    for (const c of trail.chapters.filter((c) => !c.aside)) await expect(chapters).toContainText(c.title);
  });

  test("a chapter from start to end, with a question in the code and one with several answers", async ({ page }) => {
    await walk(page, "change");
    // What was read is kept beside the code, not in the browser.
    await page.evaluate(() => localStorage.clear());
    await page.goto(`${base}#/learn`);
    await page.reload();
    await expect(page.getByText("5 of 59")).toBeVisible();
    await expect(page.getByRole("link", { name: "Continue" })).toBeVisible();
  });

  test("a miss in the drawing gives a hint, and the question waits on the start page until it is right", async ({ page }) => {
    const stop = stopOf("stack-1");
    const again = page.locator(".besides").getByRole("button", { name: bare(stop.question.text) });
    const wrong = trail.stack!.parts.find((p) => !stop.question.parts.includes(p.id))!;
    await page.goto(`${base}#/learn/${stop.id}`);
    await quiz(page).getByRole("button", { name: "Answer in the drawing" }).click();
    await stage(page).locator(`.crate[data-k="${wrong.id}"]`).click();
    await expect(stage(page).getByRole("status")).toContainText("Not there.");
    await page.goto(`${base}#/learn`);
    await again.click();
    await answer(page, stop);
    await page.goto(`${base}#/learn`);
    await expect(page.getByRole("heading", { level: 1, name: "Learn cairn" })).toBeVisible();
    await expect(again).toHaveCount(0);
  });

  test("steps are put in order", async ({ page }) => {
    const stop = stopOf("forms-3");
    await page.goto(`${base}#/learn/${stop.id}`);
    await answer(page, stop);
  });

  test("the filters hold what the codebase has, and take files off the map", async ({ page }) => {
    const atlas = await (await page.request.get(`${base}api/atlas`)).json();
    const total: number = atlas.files.length;
    await page.goto(`${base}#/atlas`);
    await expect(page.getByRole("img", { name: /^Map of cairn/ })).toBeVisible();
    await page.keyboard.press("f");
    const count = page.getByText(new RegExp(`^\\d[\\d,]* of ${total} files`));
    await expect(count).toContainText(`${total} of ${total} files`);
    const layers = page.getByRole("group", { name: "Layer" });
    await expect(layers.getByRole("checkbox")).toHaveCount(atlas.layers.length);
    const inFirst = atlas.files.filter((f: { layer: number }) => f.layer === 0).length;
    await layers.getByRole("button", { name: `Only ${atlas.layers[0].title}` }).click();
    await expect(count).toContainText(`${inFirst} of ${total} files`);
    await page.getByRole("button", { name: "Show everything" }).click();
    await expect(count).toContainText(`${total} of ${total} files`);
  });

  test("a path between two files is drawn and walked with its code", async ({ page }) => {
    await page.goto(`${base}#/atlas`);
    await page.getByRole("tab", { name: "Path" }).click();
    const panel = page.getByRole("region", { name: "Find a path" });
    for (const [end, file] of [["From", "cairn-cli/src/main.rs"], ["To", "load/graph.rs"]] as const) {
      const box = panel.getByRole("combobox", { name: end });
      await box.fill(file);
      await panel.getByRole("option").first().click();
    }
    await expect(panel.getByText(/^\d+ steps?\.$/)).toBeVisible();
    const files = panel.locator("ol > li");
    const n = await files.count();
    expect(n).toBeGreaterThan(2);
    await expect(page.locator(".mpin")).toHaveCount(n);
    await panel.getByRole("button", { name: "Walk it, step by step" }).click();
    await expect(files.first().getByRole("button")).toHaveAttribute("aria-current", "step");
    await expect(page.getByRole("region", { name: /^Code of .*main\.rs$/ })).toBeVisible();
    await page.keyboard.press("ArrowRight");
    await expect(files.nth(1).getByRole("button")).toHaveAttribute("aria-current", "step");
  });

  test("a flow step by step, and the other way it can go", async ({ page }) => {
    await page.goto(`${base}#/flows/explain`);
    const flow = trail.flows.find((f) => f.id === "explain")!;
    const n = flow.ways[0]!.steps.length;
    await expect(card(page)).toContainText(`Step 1 of ${n}`);
    await page.keyboard.press("ArrowRight");
    await expect(card(page)).toContainText(`Step 2 of ${n}`);
    await page.getByRole("button", { name: "Play" }).click();
    await expect(card(page)).toContainText(`Step 3 of ${n}`);
    const other = flow.ways[1]!;
    await page.getByRole("group", { name: "How it goes" }).getByRole("button", { name: other.title }).click();
    const parts = other.steps.findIndex((s, i) => s !== flow.ways[0]!.steps[i]) + 1;
    await expect(card(page)).toContainText(`Step ${parts} of ${other.steps.length}`);
    await expect(page.getByRole("columnheader", { name: other.title })).toBeVisible();
  });

  test("one search finds a lesson, a file and a symbol", async ({ page }) => {
    await page.goto(`${base}#/learn`);
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    await page.keyboard.press("/");
    const box = page.getByRole("combobox", { name: "Search" });
    await box.fill("store");
    for (const g of ["Lessons", "Files", "Symbols"]) await expect(page.getByRole("group", { name: g }).getByRole("option").first()).toBeVisible();
    await box.fill("cairn-graph/src/lib.rs");
    await box.press("Enter");
    await expect(page).toHaveURL(/#\/atlas$/);
    await expect(page.getByRole("heading", { level: 1, name: /lib\.rs/ })).toBeVisible();
  });

  test("on a phone nothing is wider than the page, and a lesson can be read and answered", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    for (const hash of ["#/learn", "#/learn/picture-1", "#/learn/picture/end", "#/learn/picture/page", "#/atlas", "#/flows"]) {
      await page.goto(base + hash);
      await expect(page.getByRole("heading", { level: 1 }).first()).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.scrollWidth), hash).toBeLessThanOrEqual(390);
    }
    const stop = stopOf("picture-3");
    await page.goto(`${base}#/learn/${stop.id}`);
    await answer(page, stop);
  });
});

test.describe("Learn gate on rust-notes: chapters from the graph alone", () => {
  let scratch: string | undefined;

  test.beforeAll(async () => {
    scratch = await start((dir) => copyFixture("rust-notes", dir), "learn-rust-notes");
  });
  test.afterAll(async () => {
    await server?.stop();
    cleanup(scratch);
  });

  test("the trail says that nobody has written, and what it can still show", async ({ page }) => {
    await noAgent(page);
    expect(trail.author).toBe("graph");
    await page.goto(base);
    await expect(page.getByRole("heading", { level: 1, name: "Learn rust-notes" })).toBeVisible();
    await expect(page.getByText(/^No agent has written about this codebase yet\./)).toBeVisible();
    await page.getByRole("link", { name: "Start the trail" }).click();
    await expect(lesson(page).getByText("Made from the graph, with no agent.", { exact: false })).toBeVisible();
  });

  test("every chapter from start to end, with a question answered on the map", async ({ page }) => {
    const kinds = new Set(trail.chapters.flatMap((c) => c.stops).map((s) => s.question?.kind));
    expect([...kinds]).toEqual(expect.arrayContaining(["choose", "file", "order"]));
    for (const c of trail.chapters) await walk(page, c.id);
  });

  test("the flow is read from the calls, and stays honest about it", async ({ page }) => {
    await page.goto(`${base}#/flows`);
    await expect(page.getByText(/^One flow, read from the calls in the graph\./)).toBeVisible();
    const n = trail.flows[0]!.ways[0]!.steps.length;
    for (let i = 1; i <= n; i++) {
      await expect(card(page)).toContainText(`Step ${i} of ${n}`);
      if (i < n) await card(page).getByRole("button", { name: "Next" }).click();
    }
    await card(page).locator(".link").first().click();
    await expect(page.getByRole("region", { name: /^Code of / })).toBeVisible();
  });

  test("a saved file is on the map at once, and what was selected stays selected", async ({ page }) => {
    test.skip(fakeGraphify(), "the stand-in graphify always gives the same graph");
    test.setTimeout(2 * 60_000);
    const file = join(scratch!, "rust-notes", "src/validate.rs");
    const title = page.getByRole("heading", { level: 1, name: "validate.rs" });
    await page.goto(`${base}#/atlas`);
    await page.getByRole("tab", { name: "Files" }).click();
    await page.getByRole("searchbox", { name: "Find a file" }).fill("validate");
    await page.getByRole("button", { name: /validate\.rs/ }).click();
    await expect(title).toBeVisible();
    appendFileSync(file, "\n/// Added while the app is open.\npub fn check_body(body: &str) -> bool {\n    !body.is_empty()\n}\n");
    await expect(page.getByRole("button", { name: /check_body/ }).first()).toBeVisible({ timeout: 90_000 });
    await expect(title).toBeVisible();
  });
});
