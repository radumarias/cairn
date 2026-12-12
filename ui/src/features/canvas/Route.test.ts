import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Workspace, rootTrail } from "../../lib/workspace";
import { addCanvasOverlay, focusCanvas } from "./hooks.svelte";
import type { HierarchyItem, HierarchyView } from "./model";
import Route from "./Route.svelte";
import { fixtureApi, systemApi } from "./testing";

/** A card on screen by its card id; xyflow keeps nodes hidden until measured, which jsdom never does. */
const cardEl = (id: string) => document.querySelector<HTMLElement>(`[data-card="${CSS.escape(id)}"]`);
const groupEl = (id: string) => document.querySelector<HTMLElement>(`[data-group="${CSS.escape(id)}"] .head`);
const level = () => screen.getByTestId("canvas-level");

function setup(api = fixtureApi()) {
  const ws = new Workspace({ view: "explore", trail: rootTrail({ name: "pebble", root: "repo" }) });
  render(Route, { workspace: ws, api });
  return ws;
}

beforeEach(() => history.replaceState(null, "", location.pathname));
let removeOverlay: (() => void) | null = null;
afterEach(() => {
  removeOverlay?.();
  removeOverlay = null;
  focusCanvas(null);
});

describe("card canvas", () => {
  it("opens at the areas, an area of several parts drawn as a container of its parts", async () => {
    setup();
    await waitFor(() => expect(level()).toHaveTextContent("pebble 2 areas"));
    expect(groupEl("area:serving")).toHaveAccessibleName("Open area server and router");
    for (const f of ["lib.rs", "main.rs", "router.rs", "server.rs"]) {
      expect(document.querySelector(`[data-card="file:src/${f}"]`)).not.toBeNull();
    }
    expect(groupEl("area:storage")).toHaveAccessibleName("Open area store and tests");
    expect(cardEl("mod:tests")).toHaveAccessibleName("Open module tests");
    // The legend names the confidence styles.
    expect(screen.getByRole("list", { name: "Edge confidence", hidden: true })).toHaveTextContent(/extracted.*inferred.*ambiguous/);
  });

  it("drills into a container, then into a file, then selects a symbol; the URL follows", async () => {
    const ws = setup();
    await waitFor(() => expect(groupEl("area:serving")).not.toBeNull());
    await fireEvent.click(groupEl("area:serving")!);
    expect(ws.trail.map((c) => c.id)).toEqual(["repo", "area:serving"]);
    expect(ws.selection).toBeNull();
    await waitFor(() => expect(level()).toHaveTextContent("server and router 4 parts"));

    await fireEvent.click(cardEl("file:src/server.rs")!);
    expect(ws.trail.map((c) => c.level)).toEqual(["repo", "area", "file"]);
    expect(ws.selection).toBe("server_rs");
    expect(location.hash).toBe("#/node?id=server_rs");
    await waitFor(() => expect(level()).toHaveTextContent("server.rs 2 symbols"));

    await fireEvent.click(cardEl("sym:server_handle")!);
    expect(ws.trail.map((c) => c.level)).toEqual(["repo", "area", "file", "symbol"]);
    expect(ws.selection).toBe("server_handle");
    expect(location.hash).toBe("#/node?id=server_handle");
    // A symbol keeps its file's level on screen, with the symbol marked.
    await waitFor(() => expect(cardEl("sym:server_handle")).toHaveClass("selected"));
    expect(level()).toHaveTextContent("server.rs");

    // Another symbol replaces the first on the breadcrumb.
    await fireEvent.click(cardEl("sym:server_run")!);
    expect(ws.trail.map((c) => c.id).at(-1)).toBe("sym:server_run");
    expect(ws.trail).toHaveLength(4);
  });

  it("goes back up with the breadcrumb", async () => {
    const ws = setup();
    await waitFor(() => expect(groupEl("area:serving")).not.toBeNull());
    await fireEvent.click(groupEl("area:serving")!);
    await waitFor(() => expect(level()).toHaveTextContent("server and router"));
    ws.up();
    await waitFor(() => expect(level()).toHaveTextContent("pebble 2 areas"));
  });

  it("keeps a level with no node in the URL, so Back returns to it", async () => {
    const ws = setup();
    await waitFor(() => expect(groupEl("area:serving")).not.toBeNull());
    await fireEvent.click(groupEl("area:serving")!);
    expect(location.hash).toBe("#/explore?in=area%3Aserving");
    await waitFor(() => expect(level()).toHaveTextContent("server and router 4 parts"));
    await fireEvent.click(cardEl("file:src/server.rs")!);
    expect(location.hash).toBe("#/node?id=server_rs");
    // What Back does: the fragment goes back to the area.
    location.hash = "#/explore?in=area%3Aserving";
    await waitFor(() => expect(ws.trail.map((c) => c.id)).toEqual(["repo", "area:serving"]));
    expect(ws.selection).toBeNull();
    await waitFor(() => expect(level()).toHaveTextContent("server and router 4 parts"));
    // And to the top, which the first drill wrote into the entry it left.
    location.hash = "#/explore?in=repo";
    await waitFor(() => expect(ws.trail.map((c) => c.id)).toEqual(["repo"]));
  });

  it("opens the level a URL names on load, building the breadcrumb to it", async () => {
    history.replaceState(null, "", "#/explore?in=mod%3Asrc");
    const ws = setup();
    await waitFor(() => expect(ws.trail.at(-1)?.id).toBe("mod:src"));
    expect(ws.trail[0]!.id).toBe("repo");
    await waitFor(() => expect(level()).toHaveTextContent("src 5 items"));
  });

  it("opens an area a URL names, and ignores one the graph does not have", async () => {
    history.replaceState(null, "", "#/explore?in=area%3Astorage");
    const ws = setup();
    await waitFor(() => expect(ws.trail.map((c) => c.id)).toEqual(["repo", "area:storage"]));
    location.hash = "#/explore?in=nowhere";
    await new Promise((r) => setTimeout(r, 50));
    expect(ws.trail.map((c) => c.id)).toEqual(["repo", "area:storage"]);
  });

  it("opens a card from the level on screen even when the breadcrumb has moved on", async () => {
    const ws = setup();
    await waitFor(() => expect(groupEl("area:serving")).not.toBeNull());
    await fireEvent.click(groupEl("area:serving")!);
    await waitFor(() => expect(level()).toHaveTextContent("server and router 4 parts"));
    // A selection whose breadcrumb is still loading cuts it to the root; the area stays on screen.
    ws.select("somewhere_else");
    expect(ws.trail.map((c) => c.id)).toEqual(["repo"]);
    await fireEvent.click(cardEl("file:src/router.rs")!);
    expect(ws.trail.map((c) => c.id)).toEqual(["repo", "area:serving", "file:src/router.rs"]);
  });

  it("opens cards when the selection is a node outside the hierarchy (no breadcrumb below the root)", async () => {
    // A node with no place in the hierarchy: the breadcrumb is never more than the root.
    const ws = new Workspace({ view: "explore", selection: "ref_outside", trail: [] });
    render(Route, { workspace: ws, api: fixtureApi() });
    await waitFor(() => expect(groupEl("area:serving")).not.toBeNull());
    await fireEvent.click(groupEl("area:serving")!);
    expect(ws.trail.map((c) => c.id)).toEqual(["repo", "area:serving"]);
    await waitFor(() => expect(level()).toHaveTextContent("server and router 4 parts"));
  });

  it("a URL naming the top clears a selection that has no step of its own", async () => {
    const ws = new Workspace({ view: "explore", selection: "ref_outside", trail: rootTrail({ name: "pebble", root: "repo" }) });
    render(Route, { workspace: ws, api: fixtureApi() });
    location.hash = "#/explore?in=repo";
    await waitFor(() => expect(ws.selection).toBeNull());
    expect(ws.trail.map((c) => c.id)).toEqual(["repo"]);
  });

  it("drills through the container when a card inside it is opened", async () => {
    const ws = setup();
    await waitFor(() => expect(cardEl("file:src/server.rs")).not.toBeNull());
    await fireEvent.click(cardEl("file:src/server.rs")!);
    expect(ws.trail.map((c) => c.id)).toEqual(["repo", "area:serving", "file:src/server.rs"]);
  });

  it("shows a leaf's own level when the breadcrumb ends at a file with nothing inside", async () => {
    const ws = setup();
    await waitFor(() => expect(cardEl("file:src/lib.rs")).not.toBeNull());
    await fireEvent.click(cardEl("file:src/lib.rs")!);
    expect(ws.trail.at(-1)!.id).toBe("file:src/lib.rs");
    // lib.rs has no symbols: the area it sits in stays on screen, lib.rs selected.
    await waitFor(() => expect(level()).toHaveTextContent("server and router"));
    await waitFor(() => expect(cardEl("file:src/lib.rs")).toHaveClass("selected"));
  });

  it("lights a hovered card's neighbours and fades the rest", async () => {
    setup();
    await waitFor(() => expect(groupEl("area:serving")).not.toBeNull());
    await fireEvent.click(groupEl("area:serving")!);
    await waitFor(() => expect(cardEl("file:src/router.rs")).not.toBeNull());
    await fireEvent.pointerEnter(cardEl("file:src/server.rs")!);
    expect(cardEl("file:src/server.rs")).toHaveClass("hovered");
    expect(cardEl("file:src/router.rs")).toHaveClass("lit");
    expect(cardEl("file:src/lib.rs")).toHaveClass("dim");
    await fireEvent.pointerLeave(cardEl("file:src/server.rs")!);
    expect(cardEl("file:src/lib.rs")).not.toHaveClass("dim");
  });

  it("folds a crowded level into a +N more card and unfolds it on demand", async () => {
    const kids: HierarchyItem[] = Array.from({ length: 75 }, (_, i) => ({
      id: `file:big/f${i}.rs`,
      level: "file",
      label: `f${i}.rs`,
      parent: "mod:big",
      children: [],
      node: null,
      counts: [],
    }));
    const big: HierarchyView = {
      item: { id: "mod:big", level: "module", label: "big", parent: "repo", children: kids.map((k) => k.id), node: null, counts: [] },
      children: kids,
      links: [],
      nodes: [],
    };
    const ws = new Workspace({
      view: "explore",
      trail: [...rootTrail({ name: "pebble", root: "repo" }), { id: "mod:big", level: "module", label: "big", node: null }],
    });
    render(Route, { workspace: ws, api: fixtureApi([big]) });
    await waitFor(() => expect(level()).toHaveTextContent("big 75 items · 60 cards shown"));
    expect(document.querySelectorAll("[data-card]")).toHaveLength(60);
    const more = cardEl("more:mod:big")!;
    expect(more).toHaveAccessibleName("Show all more +16 more");
    await fireEvent.click(more);
    await waitFor(() => expect(document.querySelectorAll("[data-card]")).toHaveLength(75));
    await fireEvent.click(screen.getByRole("button", { name: "Fold to 60 cards", hidden: true }));
    await waitFor(() => expect(document.querySelectorAll("[data-card]")).toHaveLength(60));
  });

  it("leaves out the categories the workspace hides", async () => {
    const ws = setup();
    await waitFor(() => expect(groupEl("area:serving")).not.toBeNull());
    await fireEvent.click(groupEl("area:serving")!);
    await waitFor(() => expect(cardEl("file:src/main.rs")).not.toBeNull());
    ws.toggleCategory("code");
    await waitFor(() => expect(cardEl("file:src/main.rs")).toBeNull());
  });

  it("draws overlay marks and rings the cards a tour focuses", async () => {
    setup();
    await waitFor(() => expect(groupEl("area:serving")).not.toBeNull());
    removeOverlay = addCanvasOverlay({ id: "test", card: (c) => (c.node === "router_rs" ? { tone: "warn", badge: "changed" } : null) });
    await waitFor(() => expect(cardEl("file:src/router.rs")).toHaveAttribute("data-tone", "warn"));
    expect(cardEl("file:src/router.rs")).toHaveTextContent("router.rs");
    focusCanvas(["main_rs"]);
    await waitFor(() => expect(cardEl("file:src/main.rs")).toHaveClass("focused"));
    focusCanvas(null);
    await waitFor(() => expect(cardEl("file:src/main.rs")).not.toHaveClass("focused"));
  });

  it("says when a level cannot be read, and tries again", async () => {
    const api = fixtureApi();
    let fail = true;
    const flaky = { ...api, repo: () => (fail ? Promise.reject(new Error("server down")) : api.repo()) };
    setup(flaky);
    expect(await screen.findByRole("alert")).toHaveTextContent("server down");
    fail = false;
    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(level()).toHaveTextContent("pebble"));
  });
});

describe("system", () => {
  it("opens at one container per repository holding its areas, and drills into a repository", async () => {
    const ws = new Workspace({ view: "explore", trail: rootTrail({ name: "notes", root: "system", repos: [{}] }) });
    render(Route, { workspace: ws, api: systemApi() });
    await waitFor(() => expect(level()).toHaveTextContent("notes 2 repositories"));
    expect(groupEl("repo:cli")).toHaveAccessibleName("Open repository cli");
    expect(groupEl("repo:core")).toHaveAccessibleName("Open repository core");
    expect(cardEl("area:file:core/src/store.rs")).not.toBeNull();
    await fireEvent.click(groupEl("repo:core")!);
    await waitFor(() => expect(level()).toHaveTextContent("core 3 areas"));
    expect(ws.trail.map((c) => c.level)).toEqual(["system", "repo"]);
    expect(cardEl("area:file:cli/src/main.rs")).toBeNull();
  });
});
