// Milestone 1 gate: against a real `cairn serve` of fixtures/repos/rust-notes,
// with graphify and no agent, a newcomer can start, search any symbol, read
// it, find it on the map and trace how the request flow reaches it.
//
// Flow in the fixture: main -> handle_request -> dispatch -> create_note ->
// NoteService::create -> MemoryStore::save -> check_title.
import { expect, test, type APIRequestContext, type Page } from "@playwright/test";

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

// No request may leave the machine: the UI is embedded and offline. Any
// request to another host is blocked and fails the test.
let offHost: string[] = [];

test.beforeEach(async ({ page }) => {
  offHost = [];
  // The first-run welcome is a dialog; these tests start past it (ui/e2e/shell.spec.ts covers it).
  await page.addInitScript(() => localStorage.setItem("cairn.welcome", "seen"));
  await page.route(
    (u) => u.hostname !== "127.0.0.1",
    (route) => {
      offHost.push(route.request().url());
      return route.abort();
    },
  );
});

test.afterEach(() => {
  expect(offHost, "requests that left 127.0.0.1").toEqual([]);
});

test("Start here shows the repository, its areas and entry points", async ({ page }) => {
  await page.goto(url("#/start"));
  await expect(page.getByRole("heading", { name: "Start here" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "rust-notes" })).toBeVisible();
  await expect(page.getByText(/\d+ nodes, \d+ edges, \d+ files\. graphify 0\.9\./)).toBeVisible();
  await expect(page.locator("ul.areas li").first()).toBeVisible();
  // Area names come from paths inside the repository, never its own name.
  await expect(page.locator("ul.areas")).not.toContainText("rust-notes/");

  // The binary's main is an entry point, and it opens in the node panel.
  const entry = page.locator("ul.symbols").first().getByRole("link", { name: /^main/ });
  await expect(entry).toBeVisible();
  await entry.click();
  await currentNodeId(page);
  await expect(page.getByRole("heading", { level: 2, name: /^main/ })).toBeVisible();
  await expect(page.locator(".where code")).toHaveText("src/main.rs");
});

test("search finds a symbol and the node panel shows its code and callers", async ({ page, request }) => {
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

  // graphify writes a file-less stub named `handle_request` for the import
  // through the crate's name (`use notes_fixture::app::handle_request`);
  // Cairn points the import at the real function and drops the stub (#69).
  const found = await request.get(url("api/search?q=handle_request"));
  expect(found.ok()).toBe(true);
  const { nodes } = (await found.json()) as { nodes: { id: string; file: string | null }[] };
  expect(nodes.filter((n) => n.id.includes("handle_request")).map((n) => n.file)).toEqual(["src/app.rs"]);
  await search(page, "handle_request");
  await expect(page.locator(".where code")).toHaveText("src/app.rs");
});

type SymbolNode = { id: string; label: string; file: string | null };

const api = (path: string) => url("api/" + path);

/** Every symbol of the repository, by walking the hierarchy from the root down. */
async function allSymbols(request: APIRequestContext): Promise<SymbolNode[]> {
  type Item = { id: string; level: string; children: string[]; node: string | null };
  const symbols = new Map<string, SymbolNode>();
  const queue = [""];
  while (queue.length) {
    const id = queue.shift()!;
    const res = await request.get(api("hierarchy" + (id ? "?id=" + encodeURIComponent(id) : "")));
    expect(res.ok(), `hierarchy ${id}`).toBe(true);
    const view = (await res.json()) as { children: Item[]; nodes: SymbolNode[] };
    const byId = new Map(view.nodes.map((n) => [n.id, n]));
    for (const c of view.children) {
      if (c.level === "symbol" && c.node) symbols.set(c.node, byId.get(c.node)!);
      if (c.children.length) queue.push(c.id);
    }
  }
  expect(symbols.size).toBeGreaterThan(20);
  return [...symbols.values()];
}

test("every symbol in the hierarchy is found by its name and opens", async ({ request }) => {
  for (const n of await allSymbols(request)) {
    const found = await request.get(api(`search?q=${encodeURIComponent(n.label)}&limit=100`));
    expect(found.ok(), `search for ${n.label}`).toBe(true);
    const ids = ((await found.json()) as { nodes: SymbolNode[] }).nodes.map((m) => m.id);
    expect(ids, `search for ${n.label}`).toContain(n.id);
    for (const what of ["node", "neighbours"]) {
      const res = await request.get(api(`${what}?id=${encodeURIComponent(n.id)}`));
      expect(res.status(), `${what} ${n.id}`).toBe(200);
    }
  }
});

test("every symbol can be traced from the entry point", async ({ request }) => {
  const repo = (await (await request.get(api("repo"))).json()) as { entry_points: string[] };
  const main = repo.entry_points[0];
  expect(main).toBeTruthy();
  const trace = async (to: string, directed: boolean) => {
    const res = await request.get(
      api(`trace?from=${encodeURIComponent(main)}&to=${encodeURIComponent(to)}&directed=${directed}`),
    );
    expect(res.status(), `trace to ${to}, directed ${directed}`).toBe(200);
    return ((await res.json()) as { nodes: SymbolNode[] }).nodes.map((n) => n.id);
  };
  let inSource = 0;
  for (const n of await allSymbols(request)) {
    if (n.id === main) continue;
    // Following edge direction, the answer is a chain or an explicit "no
    // path" (empty), never an error: graphify records no call for a method
    // called on a value (#69), so not every symbol is downstream of main.
    const directed = await trace(n.id, true);
    if (directed.length) expect([directed[0], directed.at(-1)], `directed to ${n.label}`).toEqual([main, n.id]);
    // In either direction, every symbol defined in a source file connects to
    // the entry point. (The package node of Cargo.toml has no edge to code.)
    if (!n.file?.endsWith(".rs")) continue;
    inSource += 1;
    const chain = await trace(n.id, false);
    expect([chain[0], chain.at(-1)], `trace to ${n.label}`).toEqual([main, n.id]);
  }
  expect(inSource).toBeGreaterThan(20);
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

/** Picks a node in one trace picker: search `q`, choose the match in `file`. */
async function pick(page: Page, label: "From" | "To", q: string, file: string) {
  const box = page.getByRole("searchbox", { name: label, exact: true });
  const picker = page.locator("form.picker").filter({ has: box });
  await box.fill(q);
  await picker.getByRole("button", { name: "Search" }).click();
  await page
    .getByRole("list", { name: `${label} candidates` })
    .getByRole("button")
    .filter({ hasText: new RegExp(`^\\.?${q}\\b`) })
    .filter({ hasText: file })
    .first()
    .click();
  await expect(picker.getByText("Picked:")).toBeVisible();
  await expect(picker.locator("strong")).toContainText(q);
}

test("trace follows the calls from main into the handler", async ({ page }) => {
  await page.goto(url("#/trace"));
  await expect(page.getByRole("heading", { name: "Trace" })).toBeVisible();
  await pick(page, "From", "main", "src/main.rs");
  await pick(page, "To", "create_note", "src/handler.rs");

  const hops = page.getByRole("list", { name: "Trace" }).locator("li.hop > a");
  await expect(hops).toHaveText([/^main/, /^handle_request/, /^dispatch/, /^create_note/]);
  await expect(page.getByRole("list", { name: "Trace" }).locator(".edge")).toHaveText([/calls/, /calls/, /calls/]);

  // Every hop opens in the node panel.
  await hops.nth(1).click();
  await expect(page.getByRole("heading", { level: 2, name: /handle_request/ })).toBeVisible();
});

test("trace reaches the leaf of the flow", async ({ page }) => {
  await page.goto(url("#/trace"));
  await pick(page, "From", "save", "src/store.rs");
  await pick(page, "To", "check_title", "src/validate.rs");
  const chain = page.getByRole("list", { name: "Trace" });
  await expect(chain.locator("li.hop > a")).toHaveText([/save/, /^check_title/]);

  // From the entry point, following edge direction, through the whole flow.
  // graphify 0.9.128 records no call for a method called on a value
  // (`svc.create(..)`, `self.store.save(..)`); Cairn infers those two hops
  // from the source (#69) and says so under each.
  await pick(page, "From", "main", "src/main.rs");
  await expect(chain.locator("li.hop > a")).toHaveText([
    /^main/,
    /^handle_request/,
    /^dispatch/,
    /^create_note/,
    /create/,
    /save/,
    /^check_title/,
  ]);
  const hops = chain.locator(".edge");
  await expect(hops).toHaveCount(6);
  for (const i of [0, 1, 2, 5]) {
    await expect(hops.nth(i)).toContainText("calls · INFERRED (0.85)");
    await expect(hops.nth(i)).not.toContainText("cairn:");
  }
  for (const i of [3, 4]) {
    await expect(hops.nth(i)).toContainText("calls · INFERRED (0.80)");
    await expect(hops.nth(i)).toContainText("cairn: call inferred from the receiver's type");
  }
  await expect(chain.locator(".edge.weakest")).toContainText("cairn:");
});
