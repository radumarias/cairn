// The map against a synthetic repository of about 1,600 nodes, served by
// intercepting the API. Saves one screenshot per level and measures frame timing.
import { writeFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";
import { synthetic, syntheticResponse } from "../src/features/map/testing/synthetic.ts";

const API = /\/api\/(repo|hierarchy|node)(\?.*)?$/;

test.beforeEach(async ({ page }) => {
  // The first-run welcome is a dialog; these tests start past it.
  await page.addInitScript(() => localStorage.setItem("cairn.welcome", "seen"));
  const s = synthetic();
  await page.route(API, (route) => {
    const r = syntheticResponse(s, new URL(route.request().url()));
    return route.fulfill({ status: r.status, contentType: "application/json", body: r.body });
  });
  await page.setViewportSize({ width: 1280, height: 800 });
});

const level = (page: Page) => page.getByTestId("map-level");
const options = (page: Page) => page.getByRole("listbox").getByRole("option");
const selected = (page: Page) => page.getByRole("listbox").getByRole("option", { selected: true });

/**
 * Where the first item of a frame sits: the layout puts it at the top of its
 * circle, so on every level here the pointer is over an item that opens.
 */
async function firstItem(page: Page) {
  const box = (await page.locator(".canvas").boundingBox())!;
  return { x: box.x + box.width / 2, y: box.y + 64 };
}

/** Zoom with the wheel over the first item until the level changes. */
async function wheelUntil(page: Page, deltaY: number, text: RegExp) {
  const p = await firstItem(page);
  await page.mouse.move(p.x, p.y);
  for (let i = 0; i < 12; i++) {
    if (text.test((await level(page).textContent()) ?? "")) return;
    await page.mouse.wheel(0, deltaY);
    await page.waitForTimeout(250);
  }
  await expect(level(page)).toHaveText(text);
}

async function settle(page: Page) {
  // Let the transition animation finish before a screenshot.
  await page.waitForTimeout(700);
}

test("zooming in walks the four levels, starting from at most nine areas", async ({ page }, info) => {
  await page.goto("/#/map");
  await expect(level(page)).toHaveText(/Level 1 of 4: Areas/);
  expect(await options(page).count()).toBeLessThanOrEqual(9);
  await expect(options(page)).toHaveCount(9);
  await settle(page);
  await page.screenshot({ path: info.outputPath("level-1-areas.png") });

  await wheelUntil(page, -400, /Level 2 of 4: Modules/);
  await settle(page);
  await page.screenshot({ path: info.outputPath("level-2-modules.png") });

  await wheelUntil(page, -400, /Level 3 of 4: Files/);
  await settle(page);
  await page.screenshot({ path: info.outputPath("level-3-files.png") });

  await wheelUntil(page, -400, /Level 4 of 4: Symbols/);
  await settle(page);
  await page.screenshot({ path: info.outputPath("level-4-symbols.png") });

  await wheelUntil(page, 400, /Level 3 of 4: Files/);
  await expect(selected(page)).toHaveCount(1);
});

test("a deep link restores the level and the selection", async ({ page }) => {
  await page.goto("/#/map?node=m03_f2_s5");
  await expect(level(page)).toHaveText(/Level 4 of 4: Symbols/);
  await expect(selected(page)).toHaveText(/s5\(\)/);
  await expect(page).toHaveURL(/in=file%3Am03%2Ff2.rs&node=m03_f2_s5/);
  await expect(page.getByRole("navigation", { name: "Map levels" })).toContainText("m02 and m03");

  await page.reload();
  await expect(level(page)).toHaveText(/Level 4 of 4: Symbols/);
  await expect(selected(page)).toHaveText(/s5\(\)/);
});

test("siblings are reached with the keyboard", async ({ page }) => {
  await page.goto("/#/map?in=mod%3Am03");
  await expect(level(page)).toHaveText(/Files/);
  await page.getByRole("listbox").focus();
  await page.keyboard.press("ArrowDown");
  await expect(selected(page)).toHaveText(/f0\.rs/);
  await page.keyboard.press("ArrowDown");
  await expect(selected(page)).toHaveText(/f1\.rs/);
  await expect(page).toHaveURL(/node=m03_f1/);
  await page.keyboard.press("End");
  await expect(selected(page)).toHaveText(/f7\.rs/);
  await page.keyboard.press("Enter");
  await expect(level(page)).toHaveText(/Symbols/);
  await page.keyboard.press("Escape");
  await expect(level(page)).toHaveText(/Files/);
  await expect(selected(page)).toHaveText(/f7\.rs/);
  await page.goBack();
  await expect(level(page)).toHaveText(/Symbols/);
});

test("hover shows edge counts by relation", async ({ page }) => {
  await page.goto("/#/map?in=file%3Am03%2Ff2.rs");
  await expect(level(page)).toHaveText(/Symbols/);
  await settle(page);
  // The first symbol sits at the top of the circle... or the spiral; find it by sweeping.
  const box = (await page.locator(".canvas").boundingBox())!;
  const tip = page.getByRole("tooltip");
  for (let y = box.y + 20; y < box.y + box.height && !(await tip.isVisible()); y += 6) {
    await page.mouse.move(box.x + box.width / 2, y);
  }
  await expect(tip).toContainText("calls");
});

interface Timing {
  frames: number;
  mean: number;
  p50: number;
  p95: number;
  max: number;
  over33ms: number;
}

/** Record requestAnimationFrame intervals while `action` runs. */
async function sample(page: Page, action: () => Promise<void>): Promise<Timing> {
  await page.evaluate(() => {
    const w = window as unknown as { __frames: number[]; __stop: boolean };
    w.__frames = [];
    w.__stop = false;
    let last = performance.now();
    const tick = (t: number) => {
      w.__frames.push(t - last);
      last = t;
      if (!w.__stop) requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  await action();
  const frames = await page.evaluate(() => {
    const w = window as unknown as { __frames: number[]; __stop: boolean };
    w.__stop = true;
    return w.__frames.slice(1);
  });
  const sorted = [...frames].sort((a, b) => a - b);
  const pct = (p: number) => sorted[Math.min(sorted.length - 1, Math.floor((p / 100) * sorted.length))]!;
  const r = (v: number) => Math.round(v * 10) / 10;
  return {
    frames: frames.length,
    mean: r(frames.reduce((a, b) => a + b, 0) / frames.length),
    p50: r(pct(50)),
    p95: r(pct(95)),
    max: r(sorted.at(-1)!),
    over33ms: frames.filter((f) => f > 33.4).length,
  };
}

async function wheel(page: Page, steps: number[]) {
  const p = await firstItem(page);
  await page.mouse.move(p.x, p.y);
  for (const dy of steps) {
    await page.mouse.wheel(0, dy);
    await page.waitForTimeout(200);
  }
}

// One wheel step zooms by Sigma's 1.7: out then in stays inside the level.
const WITHIN = Array.from({ length: 12 }, (_, i) => (i % 2 ? -100 : 100));

test("frame timing while zooming", async ({ page }, info) => {
  const results: Record<string, Timing> = {};

  await page.goto("/#/map");
  await expect(options(page)).toHaveCount(9);
  await settle(page);
  results["idle, top level"] = await sample(page, () => page.waitForTimeout(1500));
  results["zoom within the top level (9 areas)"] = await sample(page, () => wheel(page, WITHIN));
  results["zoom in through all four levels and back out"] = await sample(page, async () => {
    for (const l of [/Modules/, /Files/, /Symbols/]) await wheelUntil(page, -150, l);
    for (const l of [/Files/, /Modules/, /Areas/]) await wheelUntil(page, 150, l);
  });
  await page.waitForTimeout(1500);
  await page.goto("/#/map?in=file%3Am03%2Ff2.rs");
  await expect(level(page)).toHaveText(/Symbols/);
  await settle(page);
  results["zoom within a file (13 symbols)"] = await sample(page, () => wheel(page, WITHIN));

  // A dense frame: one module of 400 files, drawn on the spiral.
  const dense = synthetic({ modules: 2, files: 400, symbols: 2, areas: 2 });
  await page.unroute(API);
  await page.route(API, (route) => {
    const r = syntheticResponse(dense, new URL(route.request().url()));
    return route.fulfill({ status: r.status, contentType: "application/json", body: r.body });
  });
  await page.goto("about:blank");
  await page.goto("/#/map?in=mod%3Am00");
  await expect(options(page)).toHaveCount(400);
  await settle(page);
  results["zoom within a 400-file module"] = await sample(page, () => wheel(page, WITHIN));
  await page.screenshot({ path: info.outputPath("dense-400-files.png") });

  console.log(`map frame timing (ms between frames):\n${JSON.stringify(results, null, 2)}`);
  writeFileSync(info.outputPath("frame-timing.json"), JSON.stringify(results, null, 2));
  await info.attach("frame-timing.json", { body: JSON.stringify(results, null, 2), contentType: "application/json" });
  for (const t of Object.values(results)) expect(t.frames).toBeGreaterThan(30);
});
