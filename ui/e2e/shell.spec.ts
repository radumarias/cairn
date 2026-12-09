import { expect, test } from "@playwright/test";

test("shell loads the repository summary from mocks", async ({ page }) => {
  await page.goto("/#/start");
  await expect(page.getByRole("heading", { name: "pebble" })).toBeVisible();
  await page.getByRole("link", { name: "Map" }).click();
  await expect(page).toHaveURL(/#\/map$/);
});
