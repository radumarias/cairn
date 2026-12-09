import { expect, test } from "@playwright/test";

test("Ctrl+K, type, Enter opens the first symbol", async ({ page }) => {
  await page.goto("/#/start");
  await expect(page.getByRole("heading", { name: "pebble" })).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.getByLabel("Search by name or path").fill("stor");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/#\/node\?id=store_store$/);
});
