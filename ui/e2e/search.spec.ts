import { expect, test } from "@playwright/test";

// The first-run welcome is a dialog; these tests start past it.
test.beforeEach(({ page }) => page.addInitScript(() => localStorage.setItem("cairn.welcome", "seen")));

test("Ctrl+K, type, Enter opens the first symbol", async ({ page }) => {
  await page.goto("/#/start");
  await expect(page.getByRole("heading", { name: "pebble" })).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.getByLabel("Search by name or path").fill("stor");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/#\/node\?id=store_store$/);
});
