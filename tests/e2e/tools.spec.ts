// The canvas tools (UX5): the filter panel, the export menu and the path tool,
// against the real `cairn serve` of rust-notes.
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";

function url(hash: string): string {
  const base = process.env.CAIRN_URL;
  if (!base) throw new Error("CAIRN_URL is not set; global-setup.ts starts the server");
  return base + hash;
}

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("cairn.welcome", "seen"));
  await page.setViewportSize({ width: 1440, height: 900 });
});

const filterButton = (page: Page) => page.getByRole("button", { name: /^Filter/ });

test("filters combine, show live counts and persist in the URL", async ({ page }) => {
  await page.goto(url("#/explore"));
  await filterButton(page).click();
  const panel = page.getByRole("dialog", { name: "Filter" });
  const count = panel.getByTestId("filter-count");
  await expect(count).toContainText(/\d+ nodes/);
  const all = Number((await count.textContent())!.match(/([\d,]+) nodes/)![1]!.replace(/,/g, ""));

  await panel.getByRole("checkbox", { name: "Kind function" }).click();
  await expect(count).toContainText(/of [\d,]+ nodes/);
  const withKind = Number((await count.textContent())!.match(/^\s*([\d,]+) of/)![1]!.replace(/,/g, ""));
  expect(withKind).toBeGreaterThan(0);
  expect(withKind).toBeLessThan(all);

  // A second filter narrows further, and both are in the URL.
  await panel.getByRole("checkbox", { name: "Confidence extracted" }).click();
  await expect.poll(() => new URL(page.url()).searchParams.get("conf")).toBe("EXTRACTED");
  expect(new URL(page.url()).searchParams.get("kind")).toBe("function");

  // Hiding a category is a filter too.
  await panel.getByRole("checkbox", { name: "Category docs" }).click();
  await expect.poll(() => new URL(page.url()).searchParams.get("hide")).toBe("docs");

  // A reload comes back to the same filter.
  await page.reload();
  await filterButton(page).click();
  const again = page.getByRole("dialog", { name: "Filter" });
  await expect(again.getByRole("checkbox", { name: "Kind function" })).toHaveAttribute("aria-checked", "true");
  await expect(again.getByRole("checkbox", { name: "Category docs" })).toHaveAttribute("aria-checked", "false");
  await expect(filterButton(page)).toContainText("3");

  await again.getByRole("button", { name: "Clear all" }).click();
  await expect.poll(() => new URL(page.url()).search).toBe("");
});

test("export saves the filtered graph as JSON, and the canvas as PNG and SVG", async ({ page }) => {
  await page.goto(url("#/explore"));
  await expect(page.getByTestId("canvas-level")).toBeVisible();

  await filterButton(page).click();
  await page.getByRole("dialog", { name: "Filter" }).getByRole("checkbox", { name: "Kind function" }).click();
  await page.keyboard.press("Escape");

  await page.getByRole("button", { name: "Export" }).click();
  const [json] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: /Graph as JSON/ }).click()]);
  expect(json.suggestedFilename()).toMatch(/\.json$/);
  const g = JSON.parse(readFileSync((await json.path())!, "utf8"));
  expect(g.schema_version).toBe(1);
  expect(g.filter.kinds).toEqual(["function"]);
  expect(g.nodes.length).toBeGreaterThan(0);
  expect(g.nodes.every((n: { kind: string }) => n.kind === "function")).toBe(true);
  const ids = new Set(g.nodes.map((n: { id: string }) => n.id));
  expect(g.edges.every((e: { source: string; target: string }) => ids.has(e.source) && ids.has(e.target))).toBe(true);

  await page.getByRole("button", { name: "Export" }).click();
  const [png] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: /PNG image/ }).click()]);
  expect(png.suggestedFilename()).toMatch(/\.png$/);
  const bytes = readFileSync((await png.path())!);
  expect(bytes.subarray(1, 4).toString()).toBe("PNG");
  // About the size of the canvas, at twice the pixels.
  const box = (await page.getByTestId("card-canvas").boundingBox())!;
  expect(bytes.readUInt32BE(16)).toBeGreaterThan(box.width);

  await page.getByRole("button", { name: "Export" }).click();
  const [svg] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: /SVG image/ }).click()]);
  expect(svg.suggestedFilename()).toMatch(/\.svg$/);
  expect(readFileSync((await svg.path())!, "utf8")).toContain("<svg");
});

test("the path tool draws the route on the canvas and marks the weakest hop", async ({ page }) => {
  await page.goto(url("#/explore"));
  await page.getByRole("button", { name: "Path", exact: true }).click();
  const panel = page.getByTestId("path-panel");

  // Pick the ends by search.
  await panel.getByRole("searchbox", { name: /From/ }).fill("main");
  await panel.getByRole("list", { name: "From candidates" }).getByRole("button").filter({ hasText: "main()" }).first().click();
  await panel.getByRole("searchbox", { name: /To/ }).fill("check_title");
  await panel.getByRole("list", { name: "To candidates" }).getByRole("button").first().click();

  // The directed route follows the request flow; hops 4 and 5 are calls Cairn
  // inferred (#69), scored 0.80 below graphify's 0.85, so the first is the weakest.
  await expect(panel.getByTestId("path-summary")).toContainText("6 hops");
  await expect(panel.getByTestId("path-summary")).toContainText("weakest is hop 4");
  await expect(panel.getByTestId("path-hop").nth(3)).toContainText("inferred 0.80");

  // In a low window the route scrolls, and the handle that resizes the panel stays along its whole edge.
  await page.setViewportSize({ width: 1440, height: 560 });
  await panel.getByTestId("path-hop").last().scrollIntoViewIfNeeded();
  await expect(panel.getByTestId("path-hop").first()).not.toBeInViewport({ ratio: 1 });
  const box = (await panel.boundingBox())!;
  await page.mouse.move(box.x + 1, box.y + box.height - 12);
  await page.mouse.down();
  await page.mouse.move(box.x - 79, box.y + box.height - 12);
  await page.mouse.up();
  expect((await panel.boundingBox())!.width).toBeCloseTo(box.width + 80, -1);
  await page.setViewportSize({ width: 1440, height: 900 });

  // Nothing calls back from check_title to main: the tool says so and offers the other way.
  await panel.getByRole("button", { name: "Swap ends" }).click();
  await expect(panel.getByText(/No path connects these two/)).toBeVisible();
  await panel.getByRole("button", { name: "Try undirected" }).click();

  await expect(panel.getByTestId("path-summary")).toContainText(/\d+ hops?/);
  const hops = panel.getByTestId("path-hop");
  expect(await hops.count()).toBeGreaterThan(1);
  // Each hop says its relation and confidence.
  await expect(hops.first()).toContainText(/contains|imports_from|calls|references/);
  await expect(hops.first()).toContainText(/extracted|inferred|ambiguous/);
  await expect(panel.getByText("weakest hop")).toHaveCount(1);

  // The route is on the canvas: the rest is faded, and the route's own cards stand out.
  await expect(page.locator("[data-card].dim").first()).toBeAttached();
  await expect(page.locator('[data-card][data-tone="accent"], [data-card][data-tone="warn"]').first()).toBeAttached();

  // The switch stays: back to directed asks again.
  const undirected = panel.getByRole("button", { name: "Undirected", exact: true });
  await expect(undirected).toHaveAttribute("aria-pressed", "true");
  const request = page.waitForRequest((r) => r.url().includes("/api/trace") && r.url().includes("directed=true"));
  await panel.getByRole("button", { name: "Directed", exact: true }).click();
  await request;
  await expect(panel.getByRole("button", { name: "Directed", exact: true })).toHaveAttribute("aria-pressed", "true");

  await panel.getByRole("button", { name: "Clear", exact: true }).click();
  await expect(panel.getByTestId("path-hop")).toHaveCount(0);
});

test("the path tool takes clicks on canvas cards", async ({ page }) => {
  await page.goto(url("#/explore"));
  // Down to the files of an area, before the panel opens over the canvas;
  // with the path tool on, a click on a card picks instead of opening.
  await page.getByRole("button", { name: /^Open area .*service/ }).click();
  await expect(page).toHaveURL(/#\/explore\?in=area/);
  await page.getByRole("button", { name: "Path", exact: true }).click();
  const panel = page.getByTestId("path-panel");
  await panel.getByRole("button", { name: "Undirected", exact: true }).click();
  await page.locator('[data-card="file:src/handler.rs"]').click();
  await expect(panel.locator(".picked")).toHaveCount(1);
  await page.locator('[data-card="file:src/service.rs"]').click();
  await expect(panel.locator(".picked")).toHaveCount(2);
  await expect(panel.getByTestId("path-summary")).toContainText(/\d+ hops?/);
  await expect(panel.getByText("weakest hop")).toBeVisible();
  // The route's ends are badged and a file off the route is faded.
  await expect(page.locator('[data-card="file:src/service.rs"] .badge', { hasText: "to" })).toBeVisible();
  await expect(page.locator('[data-card="file:src/main.rs"].dim')).toBeAttached();
  await expect(page.locator('[data-card="file:src/handler.rs"] .badge', { hasText: "from" })).toBeVisible();
});
