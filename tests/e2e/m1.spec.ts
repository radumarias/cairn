// Milestone 1 gate: against a real `cairn serve` of fixtures/repos/rust-notes,
// with graphify and no agent, a newcomer can start, search any symbol, read
// it, find it on the map and trace how the request flow reaches it.
//
// Flow in the fixture: main -> handle_request -> dispatch -> create_note ->
// NoteService::create -> MemoryStore::save -> check_title.
import { expect, test, type Page } from "@playwright/test";

function url(hash: string): string {
  const base = process.env.CAIRN_URL;
  if (!base) throw new Error("CAIRN_URL is not set; global-setup.ts starts the server");
  return base + hash;
}

/** The node id the current `#/node?id=` URL names. */
async function currentNodeId(page: Page): Promise<string> {
  await expect(page).toHaveURL(/#\/node\?id=/);
  const hash = new URL(page.url()).hash;
  const id = new URLSearchParams(hash.split("?")[1] ?? "").get("id");
  expect(id).toBeTruthy();
  return id!;
}

/** Ctrl+K, type `q`, Enter: opens the first match. */
async function search(page: Page, q: string): Promise<string> {
  await page.keyboard.press("Control+k");
  const box = page.getByLabel("Search by name or path");
  await expect(box).toBeFocused();
  await box.fill(q);
  await expect(page.locator("#palette-results").getByRole("option").first()).toContainText(q);
  await box.press("Enter");
  return currentNodeId(page);
}

test.beforeEach(async ({ page }) => {
  // No request may leave the machine: the UI is embedded and offline.
  await page.route(/^https?:\/\/(?!127\.0\.0\.1[:/])/, (route) => route.abort());
});

test("Start here shows the repository, its areas and entry points", async ({ page }) => {
  await page.goto(url("#/start"));
  await expect(page.getByRole("heading", { name: "Start here" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "rust-notes" })).toBeVisible();
  await expect(page.getByText(/\d+ nodes, \d+ edges, \d+ files\. graphify 0\.9\./)).toBeVisible();
  await expect(page.locator("ul.areas li").first()).toBeVisible();

  // The binary's main is an entry point, and it opens in the node panel.
  const entry = page.locator("ul.symbols").first().getByRole("link", { name: /^main/ });
  await expect(entry).toBeVisible();
  await entry.click();
  await currentNodeId(page);
  await expect(page.getByRole("heading", { level: 2, name: /^main/ })).toBeVisible();
  await expect(page.locator(".where code")).toHaveText("src/main.rs");
});

test("search finds a symbol and the node panel shows its code and callers", async ({ page }) => {
  await page.goto(url("#/start"));
  await expect(page.getByRole("heading", { name: "rust-notes" })).toBeVisible();
  await search(page, "check_title");

  await expect(page.getByRole("heading", { level: 2, name: /check_title/ })).toBeVisible();
  await expect(page.locator(".where code")).toHaveText("src/validate.rs");
  await expect(page.locator(".cm-content")).toContainText("pub fn check_title(title: &str)");

  // MemoryStore::save calls it; follow that link to the caller.
  const caller = page.locator("li").filter({ hasText: /^from/ }).getByRole("link", { name: /save/ });
  await expect(caller.first()).toBeVisible();
  await caller.first().click();
  await expect(page.getByRole("heading", { level: 2, name: /save/ })).toBeVisible();
  await expect(page.locator(".where code")).toHaveText("src/store.rs");
});

test("the map opens at the areas and a deep link lands on a symbol", async ({ page }) => {
  await page.goto(url("#/start"));
  await expect(page.getByRole("heading", { name: "rust-notes" })).toBeVisible();
  const id = await search(page, "check_title");

  await page.goto(url("#/map"));
  const level = page.getByTestId("map-level");
  await expect(level).toHaveText(/Level 1 of 4: Areas/);
  const options = page.getByRole("listbox").getByRole("option");
  await expect(options.first()).toBeVisible();
  expect(await options.count()).toBeLessThanOrEqual(9);

  await page.goto(url("#/map?node=" + encodeURIComponent(id)));
  await expect(level).toHaveText(/Level 4 of 4: Symbols/);
  await expect(page.getByRole("listbox").getByRole("option", { selected: true })).toContainText("check_title");
});

test("trace follows the request from main to check_title", async ({ page }) => {
  await page.goto(url("#/trace"));
  await expect(page.getByRole("heading", { name: "Trace" })).toBeVisible();

  for (const [label, q, file] of [
    ["From", "main", "src/main.rs"],
    ["To", "check_title", "src/validate.rs"],
  ] as const) {
    const picker = page.locator("form.picker").filter({ hasText: label });
    await picker.getByRole("searchbox").fill(q);
    await picker.getByRole("button", { name: "Search" }).click();
    const candidate = page
      .getByRole("list", { name: `${label} candidates` })
      .getByRole("button")
      .filter({ hasText: new RegExp(`^${q}\\b`) })
      .filter({ hasText: file });
    await candidate.first().click();
    await expect(picker).toContainText("Picked:");
  }

  const chain = page.getByRole("list", { name: "Trace" });
  await expect(chain).toBeVisible();
  const hops = chain.locator("li.hop > a");
  await expect(hops.first()).toHaveText(/^main/);
  await expect(hops.last()).toHaveText(/check_title/);
  const labels = await hops.allTextContents();
  for (const step of ["handle_request", "dispatch", "create_note", "create", "save"]) {
    expect(labels.some((l) => l.includes(step)), `${step} in ${labels.join(" -> ")}`).toBe(true);
  }

  // Every hop opens in the node panel.
  await hops.nth(1).click();
  await expect(page.getByRole("heading", { level: 2, name: /handle_request/ })).toBeVisible();
});
