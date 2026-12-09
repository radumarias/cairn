import { expect, test } from "@playwright/test";

// The first-run welcome is a dialog; these tests start past it.
test.beforeEach(({ page }) => page.addInitScript(() => localStorage.setItem("cairn.welcome", "seen")));

test("shell loads the repository summary from mocks", async ({ page }) => {
  await page.goto("/#/start");
  await expect(page.getByRole("heading", { name: "pebble" })).toBeVisible();
  await page.getByRole("link", { name: "Overview graph" }).click();
  await expect(page).toHaveURL(/#\/map$/);
});

test("a node link opens in the side panel and Esc walks up the breadcrumb", async ({ page }) => {
  await page.goto("/#/node/router_router_route");
  await expect(page.getByRole("heading", { level: 2, name: /\.route\(\)/ })).toBeVisible();
  const crumbs = page.getByRole("navigation", { name: "Breadcrumb" });
  await expect(crumbs).toContainText("server and router");
  await expect(crumbs.locator("[aria-current=location]")).toContainText(".route()");
  await page.locator("body").press("Escape");
  await expect(page).toHaveURL(/#\/node\?id=router_router$/);
  await expect(crumbs.locator("[aria-current=location]")).toContainText("Router<S>");
});

test("dark by default; the theme choice survives a reload", async ({ page }) => {
  await page.goto("/#/start");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await page.getByRole("button", { name: "Light theme" }).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
});

test("? lists the shortcuts and / opens search", async ({ page }) => {
  await page.goto("/#/start");
  await expect(page.getByRole("heading", { name: "pebble" })).toBeVisible();
  await page.keyboard.press("?");
  await expect(page.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.keyboard.press("/");
  await expect(page.getByLabel("Search by name or path")).toBeFocused();
});

test("the welcome shows once, on the first run", async ({ browser, baseURL }) => {
  const context = await browser.newContext({ baseURL });
  const page = await context.newPage();
  await page.goto("/#/start");
  const welcome = page.getByRole("dialog", { name: /Learn this codebase/ });
  await expect(welcome).toBeVisible();
  expect(await welcome.getByRole("listitem").count()).toBeLessThanOrEqual(4);
  await welcome.getByRole("button", { name: "Start exploring" }).click();
  await expect(welcome).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole("heading", { name: "pebble" })).toBeVisible();
  await expect(welcome).toHaveCount(0);
  await context.close();
});
