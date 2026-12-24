// The card canvas (UX2), the workspace's default view: against the real
// `cairn serve` of rust-notes for the drill-down, and against Cairn's own
// first level (recorded from `cairn serve` on Cairn itself) for its speed.
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";

function url(hash: string): string {
  const base = process.env.CAIRN_URL;
  if (!base) throw new Error("CAIRN_URL is not set; global-setup.ts starts the server");
  return base + hash;
}

const level = (page: Page) => page.getByTestId("canvas-level");
const cards = (page: Page) => page.locator("[data-card]");
const crumbs = (page: Page) => page.getByRole("navigation", { name: "Breadcrumb" });

/** Every card lies inside the canvas: the view was fitted. */
async function allInView(page: Page) {
  const box = (await page.getByTestId("card-canvas").boundingBox())!;
  const rects = await cards(page).evaluateAll((els) => els.map((e) => e.getBoundingClientRect().toJSON() as DOMRect));
  expect(rects.length).toBeGreaterThan(0);
  for (const r of rects) {
    expect(r.left).toBeGreaterThanOrEqual(box.x - 1);
    expect(r.top).toBeGreaterThanOrEqual(box.y - 1);
    expect(r.right).toBeLessThanOrEqual(box.x + box.width + 1);
    expect(r.bottom).toBeLessThanOrEqual(box.y + box.height + 1);
  }
}

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("cairn.welcome", "seen"));
  await page.setViewportSize({ width: 1440, height: 900 });
});

test("the card canvas drills from areas to a file's symbols", async ({ page }) => {
  await page.goto(url("#/explore"));
  await expect(page.getByRole("main", { name: "Cards canvas" })).toBeVisible();
  await expect(level(page)).toContainText(/rust-notes\s+\d+ areas/);
  expect(await cards(page).count()).toBeLessThanOrEqual(60);
  await allInView(page);

  // The area that holds the request flow is a container of its files.
  const area = page.getByRole("button", { name: /^Open area .*service/ });
  await area.click();
  await expect(crumbs(page).locator("[aria-current=location]")).toContainText("service");
  await expect(level(page)).toContainText(/\d+ parts/);
  await allInView(page);

  // Hovering a file lights the files it shares an edge with and fades the rest.
  const handler = page.locator('[data-card="file:src/handler.rs"]');
  await handler.hover();
  await expect(page.locator("[data-card].lit").first()).toBeVisible();
  await expect(page.locator("[data-card].dim").first()).toBeAttached();
  await expect(page.locator(".cairn-edge.lit").first()).toBeAttached();

  // A file with symbols opens its symbols; it is selected, so Info shows it.
  await handler.click();
  await expect(level(page)).toContainText(/handler\.rs\s+\d+ symbols/);
  await expect(page.getByRole("heading", { level: 2, name: /handler\.rs/ })).toBeVisible();
  await allInView(page);

  // A symbol is selected in place.
  await page.getByRole("button", { name: /^Select function create_note/ }).click();
  await expect(page.getByRole("heading", { level: 2, name: /create_note/ })).toBeVisible();
  await expect(page.locator("[data-card].selected")).toContainText("create_note");
  await expect(page).toHaveURL(/#\/node\?id=/);

  // Esc walks back up: the file, the area, the areas.
  await page.locator("body").press("Escape");
  await expect(crumbs(page).locator("[aria-current=location]")).toContainText("handler.rs");
  await page.locator("body").press("Escape");
  await expect(level(page)).toContainText(/\d+ parts/);
  await page.locator("body").press("Escape");
  await expect(level(page)).toContainText(/\d+ areas/);
});

test("Back, Forward and reload return to a level with no node (an area)", async ({ page }) => {
  await page.goto(url("#/explore"));
  await page.getByRole("button", { name: /^Open area .*service/ }).click();
  await expect(page).toHaveURL(/#\/explore\?in=area/);
  await expect(level(page)).toContainText(/\d+ parts/);
  await page.locator('[data-card="file:src/handler.rs"]').click();
  await expect(level(page)).toContainText(/handler\.rs\s+\d+ symbols/);

  await page.goBack();
  await expect(level(page)).toContainText(/\d+ parts/);
  await expect(crumbs(page).locator("[aria-current=location]")).toContainText("service");
  await page.reload();
  await expect(level(page)).toContainText(/\d+ parts/);
  await expect(crumbs(page).locator("[aria-current=location]")).toContainText("service");
  await page.goBack();
  await expect(level(page)).toContainText(/\d+ areas/);
  await page.goForward();
  await expect(level(page)).toContainText(/\d+ parts/);
});

test("zoom controls, and the minimap once the reader moves away from the whole level", async ({ page }) => {
  await page.goto(url("#/explore"));
  await expect(level(page)).toBeVisible();
  await expect(page.getByRole("img", { name: "Minimap" })).toHaveCount(0);
  await page.getByRole("button", { name: "Zoom in" }).click();
  await expect(page.locator(".svelte-flow__minimap")).toBeVisible();
  await page.getByRole("button", { name: "Fit to view" }).click();
  await expect(page.locator(".svelte-flow__minimap")).toHaveCount(0);
  await allInView(page);
});

test("the Sigma map stays reachable as the overview graph", async ({ page }) => {
  await page.goto(url("#/explore"));
  const views = page.getByRole("navigation", { name: "Views" });
  await views.getByRole("button", { name: "Cards" }).click();
  await views.getByRole("link", { name: "Overview graph" }).click();
  await expect(page).toHaveURL(/#\/map/);
  await expect(page.getByTestId("map-level")).toHaveText(/Level 1 of 4: Areas/);
});

test("the first level of Cairn's own graph (about 2,400 nodes) renders in under a second", async ({ page }) => {
  const here = dirname(fileURLToPath(import.meta.url));
  const snap = JSON.parse(readFileSync(join(here, "fixtures/cairn-self.json"), "utf8")) as {
    repo: { stats: { nodes: number } };
    hierarchy: Record<string, unknown>;
  };
  expect(snap.repo.stats.nodes).toBeGreaterThan(2000);
  await page.route(/\/api\/(repo|hierarchy)(\?.*)?$/, (route) => {
    const u = new URL(route.request().url());
    const body = u.pathname.endsWith("/repo") ? snap.repo : snap.hierarchy[u.searchParams.get("id") ?? ""];
    return body
      ? route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(body) })
      : route.fulfill({ status: 404, contentType: "application/json", body: '{"code":"not_found","message":"not recorded"}' });
  });

  await page.goto(url("#/explore"));
  // Time from navigation start to every area on screen, measured in the page, to the frame.
  const ms = await page.waitForFunction(
    () => {
      const els = [...document.querySelectorAll("[data-card], [data-group]")];
      const shown = els.filter((e) => {
        const r = e.getBoundingClientRect();
        return r.width > 0 && getComputedStyle(e).visibility !== "hidden" && !!e.closest(".svelte-flow__node") && getComputedStyle(e.closest(".svelte-flow__node")!).visibility !== "hidden";
      });
      return shown.length >= 9 ? performance.now() : null;
    },
    null,
    { polling: "raf", timeout: 10_000 },
  );
  const elapsed = (await ms.jsonValue()) as number;
  test.info().annotations.push({ type: "first level", description: `${Math.round(elapsed)} ms` });
  console.log(`card canvas, first level of Cairn's own graph: ${Math.round(elapsed)} ms`);
  await expect(level(page)).toContainText("9 areas");
  expect(elapsed).toBeLessThan(1000);
});
