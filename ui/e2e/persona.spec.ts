import { expect, test } from "@playwright/test";

test.beforeEach(({ page }) => page.addInitScript(() => localStorage.setItem("cairn.welcome", "seen")));

// Set CAIRN_SHOTS to a folder to also write a dark screenshot of each mode.
const shots = process.env.CAIRN_SHOTS;
const MODES = [
  ["overview", "Overview", "Info"],
  ["learn", "Learn", "Tour"],
  ["deep", "Deep dive", "Info"],
] as const;

for (const [id, label, tab] of MODES) {
  test(`?persona=${id} sets the mode, its tab and survives a reload`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 860 });
    await page.goto(`/#/explore?persona=${id}`);
    const radio = page.getByRole("radio", { name: label });
    await expect(radio).toBeChecked();
    await expect(page.getByRole("tab", { selected: true })).toHaveText(tab);
    await expect(page.getByTestId("canvas-level")).toBeVisible();
    await expect.poll(() => page.evaluate(() => localStorage.getItem("cairn.persona.pebble"))).toBe(id);
    if (shots) await page.screenshot({ path: `${shots}/ux6-${id}-dark.png` });
    await page.goto("/#/explore");
    await page.reload();
    await expect(radio).toBeChecked();
  });
}
