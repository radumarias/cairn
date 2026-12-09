// Guided tour (UX7): a real `cairn serve` of a temporary copy of rust-notes. The Tour tab
// lists the paths, walks one step by step and grades a checkpoint against the graph.
import { spawn, type ChildProcess } from "node:child_process";
import { cpSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const LEFTOVERS = new Set(["graphify-out", ".cairn", "target"]);

let scratch: string;
let child: ChildProcess;
let base: string;

test.beforeAll(async () => {
  // A real graphify extract can take a while on a cold runner.
  test.setTimeout(5 * 60_000);
  scratch = mkdtempSync(join(tmpdir(), "cairn-tour-"));
  const repo = join(scratch, "rust-notes");
  cpSync(join(root, "fixtures/repos/rust-notes"), repo, {
    recursive: true,
    filter: (src) => !LEFTOVERS.has(basename(src)),
  });

  const env = { ...process.env };
  delete env.GRAPHIFY_OUT;
  child = spawn(process.env.CAIRN_BIN ?? join(root, "target/debug/cairn"), ["serve", repo, "--no-open", "--port", "0"], {
    env,
    stdio: ["ignore", "pipe", "ignore"],
  });
  base = await new Promise<string>((ok, fail) => {
    const timer = setTimeout(() => fail(new Error("cairn serve printed no URL")), 5 * 60_000);
    createInterface({ input: child.stdout! }).on("line", (line) => {
      if (line.startsWith("http://")) {
        clearTimeout(timer);
        ok(line.trim());
      }
    });
    child.once("exit", () => fail(new Error("cairn serve exited early")));
  });
});

test.afterAll(async () => {
  if (child && child.exitCode === null) {
    const gone = new Promise((ok) => child.once("exit", ok));
    child.kill("SIGINT");
    await gone;
  }
  if (scratch) rmSync(scratch, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
});

async function openTour(page: Page) {
  await page.addInitScript(() => {
    localStorage.setItem("cairn.welcome", "seen");
    localStorage.setItem("cairn.theme", "dark");
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(base + "#/explore");
  await page.getByRole("tab", { name: "Tour" }).click();
  await page.getByRole("button", { name: /Follow a request/ }).click();
  await expect(page.getByRole("region", { name: /^Tour: / })).toBeVisible();
}

const shot = async (page: Page, name: string) => {
  const out = process.env.CAIRN_SHOT_DIR;
  if (!out) return;
  await page.waitForTimeout(600);
  await page.screenshot({ path: join(out, name) });
};

test("a 3-step tour: each step focuses the canvas, opens the node in Info and saves progress", async ({ page }) => {
  await openTour(page);
  const tour = page.getByRole("region", { name: /^Tour: / });
  await expect(tour.getByText(/^Step 1 of \d+/)).toBeVisible();
  // Graph-only text: no agent is installed.
  await expect(tour.getByTestId("graph-text")).toBeVisible();
  await expect(tour.getByRole("button", { name: "Previous" })).toBeDisabled();

  const seen: string[] = [];
  for (let i = 1; i <= 3; i++) {
    await expect(tour.getByText(new RegExp(`^Step ${i} of `))).toBeVisible();
    seen.push((await tour.getByRole("heading", { level: 3 }).textContent()) ?? "");
    // The canvas rings the step's cards.
    await expect(page.locator("[data-card]").getByText(`step ${i}`, { exact: true }).first()).toBeVisible();
    if (i < 3) await tour.getByRole("button", { name: "Next" }).click();
  }
  expect(new Set(seen).size).toBe(3);

  // The first component of the step opens in Info.
  await page.getByRole("tab", { name: "Info" }).click();
  await expect(page.locator("section.node")).toBeVisible();

  // Progress was saved: the server lists the three steps as read.
  await expect
    .poll(async () => {
      const progress = await page.evaluate(async () => (await fetch("api/progress")).json());
      return progress.progress.filter((p: { state: string }) => p.state !== "stale").length;
    })
    .toBeGreaterThanOrEqual(3);
});

test("dark screenshots of the tour and of a graded checkpoint", async ({ page }) => {
  await openTour(page);
  const tour = page.getByRole("region", { name: /^Tour: / });
  await tour.getByRole("button", { name: "Next" }).click();
  await shot(page, "ux7-tour-dark.png");

  // Walk to the first step that asks a question.
  for (let i = 0; i < 12 && (await tour.getByRole("form").count()) === 0; i++) {
    const next = tour.getByRole("button", { name: "Next" });
    if (!(await next.isVisible())) break;
    await next.click();
  }
  const form = tour.getByRole("form");
  await expect(form).toBeVisible();
  const submit = form.getByRole("button", { name: "Check answer" });
  await expect(submit).toBeDisabled();
  await form.getByRole("radio").first().check();
  await submit.click();
  const verdict = tour.getByTestId("verdict");
  await expect(verdict).toBeVisible();
  await expect(verdict).toContainText(/Correct\.|Not quite\./);
  await expect(verdict).toContainText(/extracted|inferred/);
  await page.locator("[role=tabpanel]").evaluate((el) => el.scrollTo(0, el.scrollHeight));
  await shot(page, "ux7-checkpoint-dark.png");
});
