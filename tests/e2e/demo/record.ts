// Records the captioned UX demo: one walk through the workspace on a scratch git
// copy of rust-notes (real graphify, no agent while serving), as a 1440x900 dark
// video. Not a test: run it with its own config.
//
//   CAIRN_CHROMIUM=/opt/pw-browsers/chromium npx playwright test -c demo.config.ts
//
// CAIRN_DEMO_OUT is where the video and stills go (default demo-out/). With
// ffmpeg on PATH (or CAIRN_FFMPEG), the WebM is converted to H.264 MP4.
//
// The captions are a div this script injects into the page; the product has no
// demo mode. The Domain view needs a view built by a local agent: before
// serving, `cairn bake` runs once with CAIRN_CLAUDE_BIN pointing at
// demo/claude, a scripted stand-in that answers the domain prompt with
// demo/domains.json, which Cairn validates like any agent's answer. `cairn
// serve` then runs with no agent reachable; the captions say all of this.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { expect, test, type Browser, type Locator, type Page } from "@playwright/test";
import { cairnBin, cleanup, commitAll, copyFixture, git, here, noAgentEnv, scratchDir, serve, type Running } from "../serve";

const OUT = resolve(process.env.CAIRN_DEMO_OUT ?? join(here, "demo-out"));
const SIZE = { width: 1440, height: 900 };

/** Milliseconds a caption stays up: about 15 characters a second, 2.2 s to 4 s. */
const readTime = (text: string) => Math.min(4000, Math.max(2200, text.length * 65));

// --- what the script draws over the page (never part of the product) --------

function installOverlay() {
  const css = `
    #demo-caption { position: fixed; left: 504px; bottom: 28px; transform: translateX(-50%); z-index: 2147483647;
      max-width: 880px; width: max-content; padding: 12px 20px; border-radius: 10px;
      background: rgba(10, 14, 18, 0.92); border: 1px solid rgba(94, 234, 212, 0.35);
      color: #e8eef2; font: 500 19px/1.4 Inter, system-ui, sans-serif; letter-spacing: 0.005em;
      box-shadow: 0 8px 28px rgba(0,0,0,0.45); pointer-events: none; transition: opacity 220ms ease; text-align: center; }
    #demo-caption small { display: block; margin-top: 4px; font-size: 14.5px; font-weight: 400; color: #9fb0bb; }
    #demo-caption .k { color: #5eead4; font-weight: 600; margin-right: 8px; }
    #demo-caption.hidden { opacity: 0; }
    #demo-cursor { position: fixed; z-index: 2147483646; width: 18px; height: 18px; margin: -9px 0 0 -9px; border-radius: 50%;
      border: 2px solid rgba(255,255,255,0.9); background: rgba(94, 234, 212, 0.25); pointer-events: none;
      transition: transform 120ms ease; left: -40px; top: -40px; }
    #demo-cursor.down { transform: scale(0.7); background: rgba(94, 234, 212, 0.6); }`;
  const add = () => {
    if (document.getElementById("demo-caption")) return;
    const style = document.createElement("style");
    style.textContent = css;
    document.head.appendChild(style);
    const cap = document.createElement("div");
    cap.id = "demo-caption";
    cap.className = "hidden";
    document.body.appendChild(cap);
    const cur = document.createElement("div");
    cur.id = "demo-cursor";
    document.body.appendChild(cur);
    addEventListener("mousemove", (e) => {
      cur.style.left = `${e.clientX}px`;
      cur.style.top = `${e.clientY}px`;
    }, true);
    addEventListener("mousedown", () => cur.classList.add("down"), true);
    addEventListener("mouseup", () => cur.classList.remove("down"), true);
  };
  if (document.readyState === "loading") addEventListener("DOMContentLoaded", add);
  else add();
}

class Demo {
  constructor(private page: Page) {}
  private stills: string[] = [];

  /** Shows `text` (and an optional smaller second line), waits long enough to read it. */
  async say(tag: string, text: string, sub = "", hold?: number) {
    await this.page.evaluate(
      ([tag, text, sub]) => {
        const cap = document.getElementById("demo-caption")!;
        cap.replaceChildren();
        if (tag) {
          const k = document.createElement("span");
          k.className = "k";
          k.textContent = tag;
          cap.append(k);
        }
        cap.append(text);
        if (sub) {
          const s = document.createElement("small");
          s.textContent = sub;
          cap.append(s);
        }
        cap.classList.remove("hidden");
      },
      [tag, text, sub],
    );
    await this.page.waitForTimeout(hold ?? readTime(text + sub));
  }

  async hide() {
    await this.page.evaluate(() => document.getElementById("demo-caption")?.classList.add("hidden"));
    await this.page.waitForTimeout(250);
  }

  /** Moves the visible cursor to `target` in steps, then clicks it. */
  async click(target: Locator, pause = 350) {
    await target.scrollIntoViewIfNeeded();
    const box = await target.boundingBox();
    if (!box) throw new Error(`no box for ${target}`);
    await this.page.mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 18 });
    await this.page.waitForTimeout(pause);
    await target.click();
    await this.page.waitForTimeout(300);
  }

  async hover(target: Locator, pause = 900) {
    const box = await target.boundingBox();
    if (!box) throw new Error(`no box for ${target}`);
    await this.page.mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 18 });
    await this.page.waitForTimeout(pause);
  }

  async type(target: Locator, text: string) {
    await this.click(target, 200);
    await target.pressSequentially(text, { delay: 90 });
    await this.page.waitForTimeout(400);
  }

  /** A still for the record, without the caption. */
  async still(name: string) {
    await this.page.evaluate(() => {
      for (const id of ["demo-caption", "demo-cursor"]) {
        const el = document.getElementById(id);
        if (el) el.style.visibility = "hidden";
      }
    });
    const path = join(OUT, `ux-${name}.png`);
    await this.page.screenshot({ path });
    await this.page.evaluate(() => {
      for (const id of ["demo-caption", "demo-cursor"]) {
        const el = document.getElementById(id);
        if (el) el.style.visibility = "";
      }
    });
    this.stills.push(path);
  }

  get saved() {
    return this.stills;
  }
}

// --- the run -------------------------------------------------------------------

test.setTimeout(15 * 60_000);

test("record the UX demo", async ({ browser }) => {
  mkdirSync(OUT, { recursive: true });
  const mp4 = join(OUT, "cairn-ux-demo.mp4");
  rmSync(mp4, { force: true });
  const scratch = scratchDir("demo");
  let server: Running | undefined;
  let stills: string[] = [];
  try {
    // A git copy on a feature branch with one change, for diff mode.
    const repo = copyFixture("rust-notes", scratch);
    commitAll(repo);
    git(repo, "checkout", "-q", "-b", "feature");
    const file = join(repo, "src/validate.rs");
    writeFileSync(file, readFileSync(file, "utf8").replace("n == 0", "n < 1"));
    git(repo, "commit", "-q", "--no-verify", "-am", "allow titles of one space");

    // Ahead of time: the domain view, built by `cairn bake` with the scripted agent.
    const bake = execFileSync(cairnBin(), ["bake", repo], {
      env: noAgentEnv({ CAIRN_CLAUDE_BIN: join(here, "demo/claude") }),
      encoding: "utf8",
    });
    expect(bake).toContain("domain view: baked");

    server = await serve(repo, { log: join(OUT, "server.log") });
    stills = await record(browser, server.url, mp4);
  } finally {
    await server?.stop();
    cleanup(scratch);
  }
  console.log(`demo in ${OUT}: ${stills.length} stills${existsSync(mp4) ? ", MP4" : ", no MP4"}`);
  const copyTo = process.env.CAIRN_DEMO_COPY;
  if (copyTo) {
    mkdirSync(copyTo, { recursive: true });
    for (const f of [...stills, mp4]) if (existsSync(f)) copyFileSync(f, join(copyTo, basename(f)));
  }
});

/** Walks the workspace at `base` on camera; returns the stills. The MP4 is written to `mp4` when ffmpeg can. */
async function record(browser: Browser, base: string, mp4: string): Promise<string[]> {
  const context = await browser.newContext({ viewport: SIZE, recordVideo: { dir: join(OUT, "video"), size: SIZE }, acceptDownloads: true });
  let page: Page | undefined;
  try {
    await context.addInitScript(() => {
      localStorage.setItem("cairn.welcome", "seen");
      localStorage.setItem("cairn.theme", "dark");
    });
    await context.addInitScript(installOverlay);
    page = await context.newPage();
    // Nothing may leave the machine during the recording either.
    await page.route((u) => u.hostname !== "127.0.0.1", (r) => r.abort());
    const d = new Demo(page);
    const card = (id: string) => page!.locator(`[data-card="${id}"]`);
    const tour = page.getByRole("region", { name: /^Tour: / });
    const pathPanel = page.getByTestId("path-panel");

    const agents = await (await page.request.get(base + "api/agents")).json();
    expect(agents.agents.length).toBeGreaterThan(0);
    expect(agents.agents.every((a: { installed: boolean }) => !a.installed)).toBe(true);

    await page.goto(base + "#/explore");
    await expect(page.getByTestId("canvas-level")).toContainText(/\d+ areas/);
    await page.waitForTimeout(600);

    // 1. Explore canvas and drill-down.
    await d.say("Cairn", "Learn an unfamiliar codebase from its graph.", "rust-notes, real graphify output, no agent running.", 3800);
    await d.say("Explore", "The repository as areas: code that belongs together by its calls and imports.");
    await d.still("explore");
    await d.hover(card("file:src/handler.rs"), 300);
    await d.say("Explore", "Hover a file: what it shares an edge with lights up, the rest fades.", "", 2800);
    await d.click(page.getByRole("button", { name: /^Open area .*service/ }));
    await d.say("Drill down", "Open an area to see its files.", "", 2400);
    await d.click(card("file:src/handler.rs"));
    await d.say("Drill down", "Open a file to see its symbols.", "", 2400);
    await d.click(page.getByRole("button", { name: /^Select function create_note/ }));
    await expect(page.getByRole("heading", { level: 2, name: /create_note/ })).toBeVisible();
    await d.say("Info", "Select a symbol: signature, summary, source and how it connects.", "Esc walks back up the breadcrumb.", 3400);
    await d.hide();
    for (let i = 0; i < 3; i++) {
      await page.keyboard.press("Escape");
      await page.waitForTimeout(450);
    }
    await expect(page.getByTestId("canvas-level")).toContainText(/\d+ areas/);

    // 2. Categories and the filter.
    await d.click(page.getByRole("group", { name: "File categories" }).getByRole("button", { name: /^Config/ }));
    await d.say("Categories", "Chips hide whole categories: config, docs, infra, tests.", "", 2800);
    await d.click(page.getByRole("group", { name: "File categories" }).getByRole("button", { name: /^Config/ }));
    await d.click(page.getByRole("button", { name: /^Filter/ }));
    const filter = page.getByRole("dialog", { name: "Filter" });
    await d.click(filter.getByRole("checkbox", { name: "Kind function" }));
    await d.say("Filter", "Filter by kind, category or confidence; the counts update live and the URL keeps it.");
    await d.hide();
    await d.click(filter.getByRole("button", { name: "Clear all" }));
    await page.keyboard.press("Escape");
    await page.waitForTimeout(400);

    // 3. Persona switch.
    await d.click(page.getByRole("radio", { name: "Overview" }));
    await d.say("Modes", "Overview: areas and their summaries, no code.", "", 2600);
    await d.click(page.getByRole("radio", { name: "Deep dive" }));
    await d.say("Modes", "Deep dive: symbols, source, and every edge with its confidence.", "", 2800);
    await d.click(page.getByRole("radio", { name: "Learn" }));
    await d.say("Modes", "Learn: the guided tours, checkpoints and progress come first.", "", 2800);

    // 4. Guided tour: Follow a request, an inferred hop, a checkpoint.
    await d.click(page.getByRole("button", { name: /Follow a request/ }));
    await expect(tour.getByText(/^Step 1 of \d+/)).toBeVisible();
    await d.say("Tour", "Follow a request: from main to the leaf it reaches, one call at a time.");
    await d.click(tour.getByRole("button", { name: "Next" }));
    await expect(tour.getByText(/^Step 2 of /)).toBeVisible();
    await expect(tour).toContainText("main() calls handle_request()");
    await expect(tour).toContainText("inferred 0.85");
    await d.say("Tour", "Each hop names the call and how sure the graph is of it.", "graphify inferred main -> handle_request with confidence 0.85.", 3600);
    for (let i = 2; i < 5; i++) await d.click(tour.getByRole("button", { name: "Next" }), 200);
    await expect(tour.getByText(/^Step 5 of /)).toBeVisible();
    await expect(tour).toContainText("weakest hop");
    await expect(tour).toContainText("inferred 0.80");
    await d.say("Tour", "Step 5 is the weakest hop: a method call Cairn resolved from the receiver's type.", "Inferred, 0.80: shown, and marked, never hidden.", 3800);
    const form = tour.getByRole("form");
    await form.scrollIntoViewIfNeeded();
    await d.say("Checkpoint", "Check yourself: which of these calls .create()?", "", 2600);
    await d.click(form.getByRole("radio", { name: "create_note()" }));
    await d.click(form.getByRole("button", { name: "Check answer" }));
    const verdict = tour.getByTestId("verdict");
    await expect(verdict).toContainText("Correct.");
    await page.locator("[role=tabpanel]").evaluate((el) => el.scrollTo({ top: el.scrollHeight, behavior: "smooth" }));
    await page.waitForTimeout(500);
    await d.say("Checkpoint", "Graded against the graph, not by a model: the answer cites the edge and its confidence.");
    await d.still("tour-checkpoint");
    await d.hide();
    await d.click(tour.getByRole("button", { name: "All tours" }));
    // Back to the whole repository, so the route crosses the areas.
    await d.click(page.getByRole("navigation", { name: "Breadcrumb" }).getByRole("button", { name: "rust-notes" }));
    await expect(page.getByTestId("canvas-level")).toContainText(/\d+ areas/);

    // 5. Path tool and the weakest hop.
    await d.click(page.getByRole("button", { name: "Path", exact: true }));
    await d.type(pathPanel.getByRole("searchbox", { name: /From/ }), "main");
    await d.click(pathPanel.getByRole("list", { name: "From candidates" }).getByRole("button").filter({ hasText: "main()" }).first());
    await d.type(pathPanel.getByRole("searchbox", { name: /To/ }), "check_title");
    await d.click(pathPanel.getByRole("list", { name: "To candidates" }).getByRole("button", { name: /^check_title\(\)/ }).first());
    await expect(pathPanel.getByTestId("path-summary")).toContainText("6 hops");
    await expect(pathPanel.getByTestId("path-summary")).toContainText("weakest is hop 4");
    await expect(pathPanel.getByTestId("path-hop").nth(3)).toContainText("inferred 0.80");
    await d.say("Path", "The path tool draws the route between any two things: main to check_title, 6 hops.");
    await d.say("Path", "Its weakest hop is marked in amber: hop 4, a call inferred at 0.80.", "", 3200);
    await d.still("path");
    await d.hide();
    await d.click(pathPanel.getByRole("button", { name: "Clear", exact: true }));
    await d.click(page.getByRole("button", { name: "Path", exact: true }));

    // 6. Diff mode and the blast radius.
    await page.goto(base + "#/explore?in=file:src/validate.rs");
    await expect(page.locator("[data-card]").first()).toBeVisible();
    await d.click(page.getByRole("button", { name: /^Diff off$/ }));
    const diff = page.getByRole("region", { name: "Diff" });
    await expect(diff.getByRole("button", { name: /^function check_title\(\)/ })).toBeVisible();
    await expect(diff.getByText(/^Tests to run/i)).toBeVisible();
    await d.say("Diff", "Diff mode: this branch changed check_title(), and the canvas marks it.");
    await d.say("Diff", "The blast radius: every caller up to main that depends on it, and the tests to run.");
    await d.still("diff");
    await d.hide();
    await d.click(page.getByRole("button", { name: /^Diff on$/ }));

    // 7. Domain view, built ahead of time.
    await d.click(page.getByRole("radiogroup", { name: "Lens" }).getByRole("radio", { name: /^Domain/ }));
    await expect(page.getByRole("region", { name: "Domain map" })).toBeVisible();
    await d.say("Domain", "The Domain lens: what the product does, in its own words, as domains and flows.");
    await d.say(
      "Domain",
      "Built ahead of time by cairn bake with a local agent; serving needs none.",
      "For this recording the agent was a scripted stand-in. Every claim must cite real graph nodes, or it is dropped.",
      4000,
    );
    await d.click(page.getByRole("complementary", { name: "Flows" }).getByRole("button", { name: /Create a note/ }));
    await d.say("Domain", "A flow, step by step across domains; each step opens the code it cites.");
    await d.still("domain");
    await d.hide();
    await d.click(page.getByRole("radiogroup", { name: "Lens" }).getByRole("radio", { name: "Structure" }));

    // 8. Semantic search falls back to fuzzy.
    await page.keyboard.press("Control+k");
    const box = page.getByLabel("Search by name or path");
    await expect(box).toBeFocused();
    await box.pressSequentially("save", { delay: 110 });
    await expect(page.locator("#palette-results").getByRole("option").first()).toBeVisible();
    await d.hover(page.getByRole("group", { name: "Search mode" }).getByRole("button", { name: "Semantic" }), 300);
    await d.say("Search", "Semantic search ranks by meaning through a local agent. None is running here,", "so the switch says why and fuzzy search keeps working.", 3800);
    await d.still("search");
    await d.hide();
    await page.keyboard.press("Escape");
    await page.waitForTimeout(400);

    // 9. Export.
    await d.click(page.getByRole("button", { name: "Export" }));
    await d.say("Export", "Export the filtered graph as JSON, or the canvas as PNG or SVG.", "", 2800);
    const [download] = await Promise.all([page.waitForEvent("download"), d.click(page.getByRole("button", { name: /Graph as JSON/ }))]);
    expect(download.suggestedFilename()).toMatch(/\.json$/);
    await d.say("Cairn", "Local first: graphify on your machine, no API key, nothing leaves 127.0.0.1.", "", 3600);
    await d.hide();
    return d.saved;
  } finally {
    const video = page?.video();
    await context.close();
    if (video) {
      const webm = join(OUT, "cairn-ux-demo.webm");
      await video.saveAs(webm);
      await video.delete();
      const ffmpeg = process.env.CAIRN_FFMPEG ?? "ffmpeg";
      try {
        execFileSync(ffmpeg, ["-y", "-loglevel", "error", "-ss", "0.8", "-i", webm, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "slow", "-crf", "20", "-movflags", "+faststart", mp4]);
      } catch (e) {
        rmSync(mp4, { force: true });
        console.warn(`no MP4: ${(e as Error).message.split("\n")[0]}`);
      }
    }
  }
}
