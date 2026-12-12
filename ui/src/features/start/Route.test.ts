import { render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import repo from "../../../../fixtures/api/getRepo.json?raw";
import system from "../../../../fixtures/api/getRepo.system.json?raw";
import Route from "./Route.svelte";

// The repo summary for /api/repo; /api/paths and /api/progress answer from `extra`, else 503 (the card is then left out).
function serve(body: string, extra: Record<string, unknown> = {}) {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      const path = new URL(String(url), "http://x").pathname;
      if (path.endsWith("/api/repo")) return new Response(body, { status: 200 });
      if (path in extra) return new Response(JSON.stringify(extra[path]), { status: 200 });
      return new Response("{}", { status: 503 });
    }),
  );
}

beforeEach(() => serve(repo));
afterEach(() => vi.unstubAllGlobals());

it("renders the repository summary", async () => {
  render(Route);
  expect(await screen.findByRole("heading", { name: "pebble" })).toBeInTheDocument();
  expect(screen.getByText(/tiny key-value service/)).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "server and router" })).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "main()" })).toHaveAttribute("href", "#/node?id=main_main");
  expect(screen.getByRole("link", { name: ".route()" })).toBeInTheDocument();
  expect(screen.getByText("Follow a request")).toBeInTheDocument();
  // No paths or progress to show: no card, and the page still renders.
  expect(screen.queryByRole("link", { name: /Start the|Continue/ })).toBeNull();
});

const paths = {
  paths: [
    { id: "orientation", kind: "orientation", title: "Orientation", steps: [{ id: "orientation/a", title: "The api area", focus: [], minutes: 2 }, { id: "orientation/b", title: "The store area", focus: [], minutes: 2 }], problems: [] },
  ],
};
const progress = (rows: { step: string; state: string }[]) => ({ progress: rows.map((r) => ({ learner: "local", content_hash: null, ...r })), coverage: [] });

it("leads into the Orientation path before anything is read, even when it is not listed first", async () => {
  const other = { id: "follow-request", kind: "follow_request", title: "Follow a request", steps: [{ id: "follow-request/1", title: "x", focus: [], minutes: 1 }], problems: [] };
  serve(repo, { "/api/paths": { paths: [other, ...paths.paths] }, "/api/progress": progress([]) });
  render(Route);
  const link = await screen.findByRole("link", { name: "Start the Orientation path" });
  expect(link).toHaveAttribute("href", "#/paths?id=orientation&step=0");
});

it("continues at the next unread step once some are read", async () => {
  serve(repo, { "/api/paths": paths, "/api/progress": progress([{ step: "orientation/a", state: "read" }]) });
  render(Route);
  const link = await screen.findByRole("link", { name: "Continue: The store area" });
  expect(link).toHaveAttribute("href", "#/paths?id=orientation&step=1");
});

it("shows only the README's first paragraph, as text, before the areas (#73)", async () => {
  const r = JSON.parse(repo);
  r.readme = [
    "# pebble",
    "",
    "[![CI](https://x/b.svg)](https://x)",
    "",
    "pebble is a **tiny** service <img src=x onerror=alert(1)>.",
    "",
    "## Install",
    "",
    "Run `cargo install pebble` and much more text the first screen has no room for.",
  ].join("\n");
  serve(JSON.stringify(r));
  const { container } = render(Route);
  const intro = await screen.findByText("pebble is a tiny service .");
  expect(container.querySelector("img")).toBeNull();
  expect(screen.queryByText(/cargo install/)).toBeNull();
  expect(screen.queryByText(/# pebble/)).toBeNull();
  const areas = screen.getByRole("heading", { name: "Areas" });
  expect(intro.compareDocumentPosition(areas) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});

const step = (id: string) => ({ id, title: id, focus: [], minutes: 1, note: null });
const plan = (name: string, steps: string[]) => ({ id: `plan:${name}`, kind: "plan", title: name, steps: steps.map((s) => step(`plan:${name}/${s}`)), problems: [] });

it("links the first plan that has steps, after an unreadable one", async () => {
  serve(repo, { "/api/paths": { paths: [plan("broken", []), plan("onboarding", ["a"]), ...paths.paths] } });
  render(Route);
  const link = await screen.findByRole("link", { name: "Start" });
  expect(link).toHaveAttribute("href", "#/paths?id=plan%3Aonboarding");
  expect(screen.getByText(/Your team has a plan for this repository: onboarding/)).toBeInTheDocument();
  expect(screen.queryByText(/broken/)).toBeNull();
});

it("offers Continue once a step of the plan has a record", async () => {
  serve(repo, { "/api/paths": { paths: [plan("onboarding", ["a", "b"])] }, "/api/progress": progress([{ step: "plan:onboarding/a", state: "read" }]) });
  render(Route);
  const link = await screen.findByRole("link", { name: "Continue" });
  expect(link).toHaveAttribute("href", "#/paths?id=plan%3Aonboarding");
});

it("adds no plan line when no plan has steps", async () => {
  serve(repo, { "/api/paths": { paths: [plan("broken", []), ...paths.paths] }, "/api/progress": progress([]) });
  render(Route);
  await screen.findByRole("link", { name: "Start the Orientation path" });
  expect(screen.queryByText(/Your team has a plan/)).toBeNull();
});

it("in a system lists each repository with its README opening and entry points", async () => {
  serve(system);
  render(Route);
  expect(await screen.findByRole("heading", { name: "notes" })).toBeInTheDocument();
  const core = screen.getByRole("region", { name: "Repository core" });
  expect(core).toHaveTextContent("notes-core is the core of the notes system");
  expect(within(core).getByRole("link", { name: "core" })).toHaveAttribute("href", "#/explore?in=repo%3Acore");
  expect(within(core).getByText("None found.")).toBeInTheDocument();
  const cli = screen.getByRole("region", { name: "Repository cli" });
  expect(within(cli).getByRole("link", { name: "main()" })).toHaveAttribute("href", "#/node?id=cli%3A%3Asrc_main_main");
  expect(screen.queryByRole("heading", { name: "Areas" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Top hubs" })).toBeInTheDocument();
});
