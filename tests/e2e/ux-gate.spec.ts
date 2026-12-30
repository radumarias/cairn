// The UX milestone gate (#86): the explorer workspace end to end, with the real
// graphify and no agent, on two repositories: the rust-notes fixture and a copy
// of Cairn's own checkout. Each is a scratch git repository on a `feature`
// branch with one committed change, so diff mode has something to show.
//
// On each: drill area -> file -> symbol, filter, the path tool, export, the
// persona switch, diff mode, the guided tour (Follow a request, a checkpoint
// answered) and the Domain switch's no-agent state.
//
// CAIRN_SELF_GRAPHIFY_OUT may name an existing graphify-out of this repository
// to reuse for the Cairn copy; unset, graphify extracts it (seconds).
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { cleanup, commitAll, copyCairn, copyFixture, fakeGraphify, git, here, noAgentEnv, scratchDir, serve, type Running } from "./serve";

interface Target {
  name: string;
  /** Copies the repository into `dir` and returns its path. */
  copy: (dir: string) => string;
  /** The change committed on the `feature` branch: one line in one file. */
  change: { file: string; find: string; replace: string };
  /** The changed symbol, as its card and the Diff panel label it. */
  changed: RegExp;
  /** The symbol the drill-down ends on. */
  symbol: string;
  /** The path tool's ends: what to type, and the candidate to pick. */
  from: { q: string; pick: RegExp };
  to: { q: string; pick: RegExp };
  /** What the directed route between them says. */
  route: { hops: number; weakest: number; weakestText: RegExp };
  /** Gate findings filed as issues: the assertion they break is recorded, not run. */
  knownIssue?: { tourRing?: string };
}

const TARGETS: Target[] = [
  {
    name: "rust-notes",
    copy: (dir) => copyFixture("rust-notes", dir),
    change: { file: "src/validate.rs", find: "n == 0", replace: "n < 1" },
    changed: /^function check_title\(\)/,
    symbol: "src_handler_create_note",
    from: { q: "main", pick: /^main\(\)/ },
    to: { q: "check_title", pick: /^check_title\(\)/ },
    // Hops 4 and 5 are calls Cairn inferred (#69), scored 0.80 below graphify's 0.85.
    route: { hops: 6, weakest: 4, weakestText: /inferred 0\.80/ },
  },
  {
    name: "cairn",
    copy: copyCairn,
    change: {
      file: "crates/cairn-graph/src/load/mod.rs",
      find: "pub fn load_graph(out_dir: &Path) -> Result<Graph> {",
      replace: "pub fn load_graph(out_dir: &Path) -> Result<Graph> {\n    // Edited on the feature branch.",
    },
    changed: /^function load_graph\(\)/,
    symbol: "crates_cairn_cli_src_main_main",
    from: { q: "prepare", pick: /^prepare\(\).*commands\/build\.rs/ },
    to: { q: "load_graph", pick: /^load_graph\(\).*load\/mod\.rs/ },
    // prepare -> load (extracted) -> load_graph (inferred by graphify, 0.85).
    route: { hops: 2, weakest: 2, weakestText: /inferred 0\.85/ },
  },
];

/** Hierarchy items from the root to a node, as `GET /api/node` lists them. */
interface Item {
  id: string;
  level: string;
  label: string;
  parent: string | null;
}

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

const level = (page: Page) => page.getByTestId("canvas-level");
const crumbHere = (page: Page) => page.getByRole("navigation", { name: "Breadcrumb" }).locator("[aria-current=location]");

for (const t of TARGETS) {
  test.describe(`UX gate on ${t.name}`, () => {
    test.describe.configure({ mode: "serial" });
    // The stand-in graphify only knows rust-notes' graph.
    test.skip(t.name === "cairn" && fakeGraphify(), "needs the real graphify");
    let scratch: string | undefined;
    let server: Running | undefined;
    let base = "";
    let offHost: string[] = [];

    test.beforeAll(async () => {
      test.setTimeout(6 * 60_000);
      const env = noAgentEnv();
      scratch = scratchDir(`gate-${t.name}`);
      const repo = t.copy(scratch);
      commitAll(repo);
      git(repo, "checkout", "-q", "-b", "feature");
      const file = join(repo, t.change.file);
      const text = readFileSync(file, "utf8");
      expect(text, `${t.change.file} still holds the line the gate edits`).toContain(t.change.find);
      writeFileSync(file, text.replace(t.change.find, t.change.replace));
      git(repo, "commit", "-q", "--no-verify", "-am", "the feature change");
      server = await serve(repo, { env, log: join(here, "test-results", `gate-${t.name}.log`) });
      base = server.url;
    });

    test.afterAll(async () => {
      await server?.stop();
      cleanup(scratch);
    });

    test.beforeEach(async ({ page }) => {
      offHost = [];
      await page.addInitScript(() => {
        localStorage.setItem("cairn.welcome", "seen");
        localStorage.setItem("cairn.theme", "dark");
      });
      await page.setViewportSize({ width: 1440, height: 900 });
      // Nothing leaves the machine.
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

    test("no agent is installed, and the graph is graphify's", async ({ page }) => {
      await page.goto(base + "#/explore");
      const agents = await page.evaluate(async () => (await fetch("api/agents")).json());
      expect(agents.agents.length).toBeGreaterThan(0);
      for (const a of agents.agents) expect(a.installed, `${a.id} installed`).toBe(false);
      const repo = await page.evaluate(async () => (await fetch("api/repo")).json());
      expect(repo.graphify_version).toMatch(/^0\.9\./);
      expect(repo.stats.nodes).toBeGreaterThan(t.name === "cairn" ? 1000 : 20);
    });

    test("Start here: areas and entry points on the first screen, balanced areas, the program's main first", async ({ page }) => {
      await page.goto(base + "#/start");
      await expect(page.getByRole("heading", { name: "Start here" })).toBeVisible();
      // 1440x900: the README's first paragraph only, so both lists start on screen (#73).
      await expect(page.locator("ul.areas li").first()).toBeInViewport();
      const entry = page.locator("ul.symbols").first().locator("li").first();
      await expect(entry).toBeInViewport();
      // No raw Markdown: no heading marks, no badge or link syntax.
      await expect(page.locator("section.start")).not.toContainText(/(^|\s)#+ |\]\(/);
      const repo = await page.evaluate(async () => (await fetch("api/repo")).json());
      const areas = repo.areas as { name: string; size: number }[];
      const total = areas.reduce((n, a) => n + a.size, 0);
      for (const a of areas) {
        expect(a.size * 2, `${a.name}: ${a.size} of ${total}`).toBeLessThanOrEqual(total);
        expect(a.name, "an area named after a config file").not.toMatch(/tsconfig|package\.json|Cargo\.toml|\.ya?ml|\.json/);
      }
      if (t.name === "cairn") {
        expect(repo.entry_points[0]).toBe("crates_cairn_cli_src_main_main");
        await expect(entry).toContainText("crates/cairn-cli/src/main.rs");
      }
    });

    test("drill from an area to a file to a symbol", async ({ page }) => {
      await page.goto(base + "#/explore");
      await expect(level(page)).toContainText(/\d+ areas/);
      const answer = await page.evaluate(async (id) => (await fetch(`api/node?id=${encodeURIComponent(id)}`)).json(), t.symbol);
      const chain = (answer.ancestors as Item[]).filter((i) => i.level !== "repo" && i.id !== "pkg:.");
      const repo = await page.evaluate(async () => (await fetch("api/repo")).json());
      // The area that holds the first step of the chain.
      const area = (repo.areas as { id: string; members: string[] }[]).find((a) => chain.some((i) => a.members.includes(i.id)));
      expect(area, "an area holds the symbol").toBeTruthy();
      const groupOrCard = page.locator(`[data-group="${area!.id}"] button.head, [data-card="${area!.id}"]`).first();
      await groupOrCard.click();
      await expect(page).toHaveURL(/#\/explore\?in=area/);
      await expect(level(page)).toContainText(/\d+ (parts|items)/);

      // Down the hierarchy. A level may show an item as a card, as a group
      // (with its children already inside), or folded into a "more" card.
      let i = chain.findIndex((it) => area!.members.includes(it.id));
      let unfolds = 0;
      while (i < chain.length) {
        const item = chain[i]!;
        const card = page.locator(`[data-card="${item.id}"]`);
        const head = page.locator(`[data-group="${item.id}"] button.head`);
        const more = page.locator(`[data-card="more:${item.parent}"]`);
        await expect
          .poll(async () => (await card.count()) + (await head.count()) + (await more.count()), { message: `${item.id} on the canvas` })
          .toBeGreaterThan(0);
        if (await card.count()) await card.click();
        else if (await head.count()) await head.click();
        else {
          expect(++unfolds, `${item.id} still folded after showing more`).toBeLessThanOrEqual(3);
          await more.click();
          continue;
        }
        unfolds = 0;
        if (item.level === "file") await expect(level(page)).toContainText(new RegExp(`${escape(item.label)}\\s+\\d+ symbols`));
        i++;
      }
      const last = chain[chain.length - 1]!;
      await expect(page.getByRole("heading", { level: 2, name: last.label })).toBeVisible();
      await expect(page.locator("[data-card].selected")).toContainText(last.label);
      await expect(page).toHaveURL(/#\/node\?id=/);

      // Esc walks back up.
      await page.locator("body").press("Escape");
      await expect(crumbHere(page)).not.toContainText(last.label);
    });

    test("filter by kind: live count, URL, and the canvas follows", async ({ page }) => {
      await page.goto(base + "#/explore");
      await page.getByRole("button", { name: /^Filter/ }).click();
      const panel = page.getByRole("dialog", { name: "Filter" });
      const count = panel.getByTestId("filter-count");
      await expect(count).toContainText(/\d+ nodes/);
      const all = Number((await count.textContent())!.match(/([\d,]+) nodes/)![1]!.replace(/,/g, ""));
      await panel.getByRole("checkbox", { name: "Kind function" }).click();
      // The count is live: wait for it to settle below the total.
      const shown = async () => Number(((await count.textContent())!.match(/^\s*([\d,]+) of/)?.[1] ?? "-1").replace(/,/g, ""));
      await expect.poll(async () => { const n = await shown(); return n > 0 && n < all; }, { message: "fewer nodes, but some" }).toBe(true);
      await expect.poll(() => new URL(page.url()).searchParams.get("kind")).toBe("function");
      await page.keyboard.press("Escape");
      await expect(page.getByRole("button", { name: /^Filter/ })).toHaveText(/^\s*Filter\s*1\s*$/);
      await expect(page.locator("[data-card]").first()).toBeVisible();
    });

    test("the path tool draws a directed route and marks its weakest hop", async ({ page }) => {
      await page.goto(base + "#/explore");
      await page.getByRole("button", { name: "Path", exact: true }).click();
      const panel = page.getByTestId("path-panel");
      await panel.getByRole("searchbox", { name: /From/ }).fill(t.from.q);
      await panel.getByRole("list", { name: "From candidates" }).getByRole("button", { name: t.from.pick }).first().click();
      await panel.getByRole("searchbox", { name: /To/ }).fill(t.to.q);
      await panel.getByRole("list", { name: "To candidates" }).getByRole("button", { name: t.to.pick }).first().click();
      const summary = panel.getByTestId("path-summary");
      await expect(summary).toContainText(`${t.route.hops} hop`);
      await expect(summary).toContainText(`weakest is hop ${t.route.weakest}`);
      const hop = panel.getByTestId("path-hop").nth(t.route.weakest - 1);
      await expect(hop).toContainText(t.route.weakestText);
      await expect(hop).toContainText("weakest hop");
      // The route is on the canvas: its cards stand out and the rest fades.
      const onRoute = page.locator('[data-card][data-tone="accent"], [data-card][data-tone="warn"]');
      await expect(onRoute.first()).toBeAttached();
      // The view fits the route to the space left of the panel (#115).
      await expect(async () => {
        const edge = (await panel.boundingBox())!.x;
        for (const card of await onRoute.all()) {
          const box = await card.boundingBox();
          if (box) expect(box.x + box.width, "a route card under the path panel").toBeLessThanOrEqual(edge);
        }
      }).toPass({ timeout: 5000 });
    });

    test("export saves the filtered graph as JSON", async ({ page }) => {
      await page.goto(base + "?kind=function#/explore");
      await expect(level(page)).toBeVisible();
      await page.getByRole("button", { name: "Export" }).click();
      const [json] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: /Graph as JSON/ }).click()]);
      expect(json.suggestedFilename()).toMatch(/\.json$/);
      const g = JSON.parse(readFileSync((await json.path())!, "utf8"));
      expect(g.filter.kinds).toEqual(["function"]);
      expect(g.nodes.length).toBeGreaterThan(0);
      expect(g.nodes.every((n: { kind: string }) => n.kind === "function")).toBe(true);
      const ids = new Set(g.nodes.map((n: { id: string }) => n.id));
      expect(g.edges.every((e: { source: string; target: string }) => ids.has(e.source) && ids.has(e.target))).toBe(true);
    });

    test("the persona switch sets each mode's tab and granularity", async ({ page }) => {
      await page.goto(base + "#/explore");
      const modes = [
        ["Overview", "Info", "Files"],
        ["Deep dive", "Info", "+ Symbols"],
        ["Learn", "Tour", "Files"],
      ] as const;
      for (const [mode, tab, grain] of modes) {
        await page.getByRole("radio", { name: mode }).click();
        await expect(page.getByRole("radio", { name: mode })).toBeChecked();
        await expect(page.getByRole("tab", { selected: true })).toHaveText(tab);
        await expect(page.getByRole("group", { name: "Granularity" }).getByRole("button", { name: grain })).toHaveAttribute("aria-pressed", "true");
        await expect(level(page)).toBeVisible();
      }
      await page.reload();
      await expect(page.getByRole("radio", { name: "Learn" })).toBeChecked();
    });

    test("diff mode marks the changed symbol and lists its blast radius", async ({ page }) => {
      await page.goto(base + `#/explore?in=file:${t.change.file}`);
      await expect(page.locator("[data-card]").first()).toBeVisible();
      // A card, or a group's head when the changed symbol sits inside one.
      const marked = page.locator("[data-card], [data-group]").getByText("changed", { exact: true });
      await expect(marked).toHaveCount(0);
      const toggle = page.getByRole("button", { name: /^Diff (off|on)$/ });
      await toggle.click();
      await expect(toggle).toHaveAttribute("aria-pressed", "true");
      const panel = page.getByRole("region", { name: "Diff" });
      await expect(panel.getByRole("button", { name: t.changed })).toBeVisible();
      // By its role: the names of the affected symbols can begin like it.
      const heading = panel.getByRole("heading", { name: /^Affected/i });
      await expect(heading).toBeVisible();
      const affected = Number((await heading.textContent())!.match(/\d+/)![0]);
      expect(affected).toBeGreaterThan(0);
      await expect(marked.first()).toBeVisible();
      await toggle.click();
      await expect(panel).toHaveCount(0);
    });

    test("the guided tour follows a request and grades a checkpoint against the graph", async ({ page }) => {
      await page.goto(base + "#/explore");
      await page.getByRole("tab", { name: "Tour" }).click();
      await page.getByRole("button", { name: /Follow a request/ }).click();
      const tour = page.getByRole("region", { name: /^Tour: / });
      await expect(tour.getByText(/^Step 1 of \d+/)).toBeVisible();
      // Graph-only text: no agent wrote it.
      await expect(tour.getByTestId("graph-text")).toBeVisible();
      // Step 2 is a hop: it names the call and its confidence, and the canvas rings the step.
      await tour.getByRole("button", { name: "Next" }).click();
      await expect(tour.getByText(/^Step 2 of /)).toBeVisible();
      await expect(tour).toContainText(/calls/);
      // An extracted hop shows no score; an inferred one shows its score.
      await expect(tour).toContainText(/\bextracted\b|inferred \d\.\d\d/);
      if (t.knownIssue?.tourRing) test.info().annotations.push({ type: "known issue", description: t.knownIssue.tourRing });
      else await expect(page.locator("[data-card]").getByText("step 2", { exact: true }).first()).toBeVisible();

      // Walk on to the first step that asks a question.
      const form = tour.getByRole("form");
      for (let i = 0; i < 12 && (await form.count()) === 0; i++) {
        const next = tour.getByRole("button", { name: "Next" });
        if (!(await next.isVisible())) break;
        await next.click();
      }
      await expect(form).toBeVisible();
      const submit = form.getByRole("button", { name: "Check answer" });
      await expect(submit).toBeDisabled();
      await form.getByRole("radio").first().check();
      await submit.click();
      const verdict = tour.getByTestId("verdict");
      await expect(verdict).toContainText(/Correct\.|Not quite\./);
      await expect(verdict).toContainText(/extracted|inferred/);
    });

    test("polish: canvas handles are hidden from assistive tech, search tells same-named symbols apart", async ({ page }) => {
      await page.goto(base + "#/explore");
      await expect(page.locator("[data-card]").first()).toBeVisible();
      // svelte-flow's connection handles are not announced as buttons (#115).
      await expect(page.getByRole("button", { name: "Handle", exact: true })).toHaveCount(0);
      test.skip(t.name !== "rust-notes", "the search check uses rust-notes' Store::save and MemoryStore::save");
      const results = page.locator("#palette-results");
      await page.keyboard.press("Control+k");
      const box = page.getByLabel("Search by name or path");
      await expect(box).toBeFocused();
      await box.fill("save");
      const saves = results.getByRole("option").filter({ hasText: ".save()" });
      await expect(saves).toHaveCount(2);
      const paths = await saves.locator(".path").allTextContents();
      expect(new Set(paths).size, `${paths}`).toBe(2);
      // Every word must match: `note` matches the signature (`-> Result<Note, ..>`).
      await box.fill("save note");
      await expect(results.getByRole("option").filter({ hasText: ".save()" }).first()).toBeVisible();
    });

    test("the Domain view drops the canvas's breadcrumb and Info", async ({ page }) => {
      await page.goto(base + "#/explore");
      await expect(page.locator("[data-card]").first()).toBeVisible();
      const crumbs = page.getByRole("navigation", { name: "Breadcrumb" }).getByRole("listitem");
      // Open something on the canvas first, so the trail is deeper than the repository.
      await page.locator("[data-card]").first().dblclick();
      await expect.poll(() => crumbs.count()).toBeGreaterThan(1);
      await page.goto(base + "#/domain");
      await expect(crumbs).toHaveCount(1);
    });

    test("with no agent the Domain side is disabled with one line, and the view says what the graph shows", async ({ page }) => {
      await page.goto(base + "#/explore");
      const lens = page.getByRole("radiogroup", { name: "Lens" });
      await expect(lens.getByRole("radio", { name: "Structure" })).toBeChecked();
      const domain = lens.getByRole("radio", { name: /^Domain/ });
      await expect(domain).toHaveAttribute("aria-disabled", "true");
      await expect(page.getByRole("tooltip")).toHaveText(/No domain view yet: it is built by a local agent/);
      // Playwright will not click an aria-disabled control; a reader can.
      await domain.dispatchEvent("click");
      await expect(page).toHaveURL(/#\/explore/);
      await expect(level(page)).toBeVisible();

      await page.goto(base + "#/domain");
      await expect(page.getByRole("heading", { name: "The domain view needs a local agent" })).toBeVisible();
      await expect(page.getByText(/cairn bake/)).toBeVisible();
      // Wait for the list: a bare count() does not, and raced the page's load.
      await expect(page.getByRole("list", { name: "Areas" }).getByRole("listitem").first()).toBeVisible();
    });
  });
}
