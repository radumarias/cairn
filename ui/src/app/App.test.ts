import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import atlas from "../../../fixtures/api/getAtlas.json?raw";
import trail from "../../../fixtures/api/getTrail.json?raw";
import trailProgress from "../../../fixtures/api/getTrailProgress.json?raw";
import repo from "../../../fixtures/api/getRepo.json?raw";
import hierarchy from "../../../fixtures/api/getHierarchy.json?raw";
import moduleView from "../../../fixtures/api/getHierarchy.module.json?raw";
import neighbours from "../../../fixtures/api/getNeighbours.json?raw";
import node from "../../../fixtures/api/getNode.json?raw";
import search from "../../../fixtures/api/searchNodes.json?raw";
import source from "../../../fixtures/api/getSource.json?raw";
import trace from "../../../fixtures/api/getTrace.json?raw";
import { THEME_KEY, initTheme } from "../lib/theme";
import App from "./App.svelte";
import { WELCOME_KEY } from "./Welcome.svelte";

function leaf(id: string) {
  const item = { id, level: "symbol", label: id, parent: null, children: [], node: null };
  return JSON.stringify({ item, children: [], links: [], nodes: [] });
}

function serve(u: URL): [number, string] {
  const id = u.searchParams.get("id");
  switch (u.pathname.split("/").pop()) {
    case "repo":
      return [200, repo];
    case "atlas":
      return [200, atlas];
    case "trail":
      return [200, trail];
    case "progress":
      return u.pathname.endsWith("/trail/progress") ? [200, trailProgress] : [404, JSON.stringify({ code: "not_found", message: "no such endpoint" })];
    case "node": {
      // The fixture's node, or one of its ancestors when asked for by id.
      const d = JSON.parse(node) as { node: { id: string; label: string }; ancestors: { node: string | null; label: string }[] };
      const at = d.ancestors.findIndex((a) => a.node === id);
      if (at >= 0 && id !== d.node.id) {
        d.ancestors = d.ancestors.slice(0, at + 1);
        d.node = { ...d.node, id: id!, label: d.ancestors[at]!.label };
      }
      return [200, JSON.stringify(d)];
    }
    case "neighbours":
      return [200, neighbours];
    case "source":
      return [200, source];
    case "search":
      return [200, search];
    case "trace":
      return [200, trace];
    case "hierarchy":
      if (!id) return [200, hierarchy];
      if (id === "mod:src") return [200, moduleView];
      return [200, leaf(id)];
    default:
      return [404, JSON.stringify({ code: "not_found", message: "no such endpoint" })];
  }
}

const at = (hash: string) => history.replaceState(null, "", hash || location.pathname);
const go = async (hash: string) => {
  location.hash = hash;
  window.dispatchEvent(new HashChangeEvent("hashchange"));
};
const crumbs = () => within(screen.getByRole("navigation", { name: "Breadcrumb" })).getAllByRole("listitem").map((li) => li.textContent?.trim().replace(/^(Repository|Area|Module|File|Symbol)/, ""));
const nav = () => within(screen.getByRole("navigation", { name: "Views" }));
/** The link of an older view, in the menu "More" (which carries the name of the view that is open). */
async function older(name: string) {
  if (!nav().queryByRole("link", { name })) await fireEvent.click(nav().getByRole("button"));
  return nav().getByRole("link", { name });
}

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
  localStorage.setItem(WELCOME_KEY, "seen");
  vi.stubGlobal("fetch", vi.fn(async (u: URL) => {
    const [status, body] = serve(new URL(String(u)));
    return new Response(body, { status });
  }));
  // The older views and the shell around them.
  at("#/explore");
});
afterEach(() => vi.unstubAllGlobals());

describe("shell", () => {
  it("renders the toolbar, the canvas and the side panel on one route", async () => {
    render(App);
    expect(nav().getByRole("link", { name: "Learn" })).not.toHaveAttribute("aria-current");
    // The menu of the older views says which one is open.
    expect(nav().getByRole("button")).toHaveTextContent("Cards");
    expect(await older("Cards")).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("button", { name: "Search" })).toBeInTheDocument();
    expect(screen.getByRole("main", { name: "Cards canvas" })).toBeInTheDocument();
    expect(screen.getAllByRole("tab").map((t) => t.textContent?.trim())).toEqual(["Tour", "Info", "Files"]);
    expect(screen.getByRole("separator", { name: "Resize the side panel" })).toBeInTheDocument();
    expect(await screen.findByTestId("canvas-level")).toHaveTextContent("pebble");
    await fireEvent.click(screen.getByRole("tab", { name: "Info" }));
    expect(screen.getByText("Nothing selected")).toBeInTheDocument();
    await waitFor(() => expect(crumbs()).toEqual(["pebble"]));
  });

  it("keeps every older view under More", async () => {
    render(App);
    for (const label of ["Start here", "Overview graph", "Trace", "Paths", "Ask", "Change prep", "Progress", "Settings", "Domains"]) {
      expect(await older(label)).toHaveAttribute("href", expect.stringMatching(/^#\//));
    }
    await fireEvent.click(await older("Paths"));
    expect(nav().queryByRole("link", { name: "Paths" })).not.toBeInTheDocument();
    await go("#/paths");
    expect(await screen.findByRole("main", { name: "Paths canvas" })).toBeInTheDocument();
    expect(nav().getByRole("button")).toHaveTextContent("Paths");
    expect(await older("Paths")).toHaveAttribute("aria-current", "page");
  });

  it.each(["", "#/nowhere", "#/learn"])("opens Learn over the whole width for %j", async (hash) => {
    localStorage.removeItem(WELCOME_KEY);
    at(hash);
    render(App);
    expect(await screen.findByRole("heading", { level: 1, name: /^Learn / })).toBeInTheDocument();
    expect(screen.getByRole("main", { name: "Learn" })).toBeInTheDocument();
    expect(nav().getByRole("link", { name: "Learn" })).toHaveAttribute("aria-current", "page");
    // The panel, the breadcrumb and the canvas tools belong to the older views, and no welcome covers the first page.
    expect(screen.queryByRole("tab")).not.toBeInTheDocument();
    expect(screen.queryByRole("separator", { name: "Resize the side panel" })).not.toBeInTheDocument();
    expect(screen.queryByRole("navigation", { name: "Breadcrumb" })).not.toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Canvas tools" })).not.toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("an empty address becomes the one of the first page, so Back leads to it again", async () => {
    at("");
    render(App);
    await screen.findByRole("heading", { level: 1, name: /^Learn / });
    expect(location.hash).toBe("#/learn");
    await go("#/flows");
    expect(await screen.findByRole("heading", { level: 1, name: "What happens when…" })).toBeInTheDocument();
    await go("#/learn");
    expect(await screen.findByRole("heading", { level: 1, name: /^Learn / })).toBeInTheDocument();
  });

  it("an empty address with a mode in it keeps the mode", async () => {
    at("#?persona=deep");
    render(App);
    await screen.findByRole("heading", { level: 1, name: /^Learn / });
    expect(location.hash).toBe("#/learn");
    expect(screen.getByRole("main")).toHaveAttribute("data-persona", "deep");
  });

  it.each(["learn", "flows", "atlas"])("a link to a node opens the cards when the last visit was to %s", async (last) => {
    sessionStorage.setItem("cairn.view", last);
    at("#/node?id=router_router_route");
    render(App);
    expect(await screen.findByRole("main", { name: "Cards canvas" })).toBeInTheDocument();
    expect(await screen.findByRole("heading", { level: 2, name: /\.route\(\)/ })).toBeInTheDocument();
    expect(location.hash).toBe("#/node?id=router_router_route");
  });

  it("a link to a node opens the cards when Learn is on screen", async () => {
    at("#/learn");
    render(App);
    await screen.findByRole("heading", { level: 1, name: /^Learn / });
    await go("#/node?id=router_router_route");
    expect(await screen.findByRole("main", { name: "Cards canvas" })).toBeInTheDocument();
    expect(await screen.findByRole("heading", { level: 2, name: /\.route\(\)/ })).toBeInTheDocument();
  });
});

describe("deep links", () => {
  for (const hash of ["#/node?id=router_router_route", "#/node/router_router_route"]) {
    it(`${hash} opens the node in Info with its breadcrumb`, async () => {
      at(hash);
      render(App);
      expect(await screen.findByRole("heading", { level: 2, name: /\.route\(\)/ })).toBeInTheDocument();
      await waitFor(() =>
        expect(crumbs()).toEqual(["pebble", "server and router", "src", "router.rs", "Router<S>", ".route()"]),
      );
      // The canvas keeps its view.
      expect(screen.getByRole("main", { name: "Cards canvas" })).toBeInTheDocument();
    });
  }

  it("#/map?node= shows the map and selects the node", async () => {
    at("#/map?node=router_router_route");
    render(App);
    expect(await screen.findByRole("main", { name: "Overview graph canvas" })).toBeInTheDocument();
    expect(await older("Overview graph")).toHaveAttribute("aria-current", "page");
    expect(await screen.findByRole("heading", { level: 2, name: /\.route\(\)/ })).toBeInTheDocument();
  });

  it("#/trace?from=&to= opens Trace with both ends picked", async () => {
    at("#/trace?from=main_main&to=router_router_route");
    render(App);
    expect(await screen.findByRole("main", { name: "Trace canvas" })).toBeInTheDocument();
    await waitFor(() => expect(screen.getAllByText("Picked:")).toHaveLength(2));
    const chain = await screen.findByRole("list", { name: "Trace" });
    expect(within(chain).getAllByRole("link").map((a) => a.textContent)).toEqual(["main()", "run()", "handle()", ".route()", ".get()"]);
    const asked = vi.mocked(fetch).mock.calls.map((c) => new URL(String(c[0]))).filter((u) => u.pathname.endsWith("/node"));
    expect(asked.map((u) => u.searchParams.get("id"))).toEqual(expect.arrayContaining(["main_main", "router_router_route"]));
  });

  it("a map fragment with no node clears the selection, so Info follows the map", async () => {
    at("#/node?id=router_router_route");
    render(App);
    await screen.findByRole("heading", { level: 2, name: /\.route\(\)/ });
    await go("#/map?item=area%3Aserving");
    await waitFor(() => expect(screen.queryByRole("heading", { level: 2, name: /\.route\(\)/ })).not.toBeInTheDocument());
    expect(screen.getByRole("main", { name: "Overview graph canvas" })).toBeInTheDocument();
  });

  it("an area on Start here selects the area on the map, not a node", async () => {
    at("#/start");
    render(App);
    const area = await screen.findByRole("link", { name: "server and router" });
    expect(area).toHaveAttribute("href", "#/map?item=area%3Aserving");
  });

  it("a trace link with an end that does not load keeps it in the URL", async () => {
    vi.mocked(fetch).mockImplementation(async (u) => {
      const url = new URL(String(u));
      if (url.pathname.endsWith("/node") && url.searchParams.get("id") === "gone") {
        return new Response(JSON.stringify({ code: "not_found", message: "no node gone" }), { status: 404 });
      }
      const [status, body] = serve(url);
      return new Response(body, { status });
    });
    at("#/trace?from=main_main&to=gone");
    render(App);
    expect(await screen.findByRole("alert")).toHaveTextContent("could not open the linked node");
    expect(screen.getAllByText("Picked:")).toHaveLength(1);
    expect(location.hash).toBe("#/trace?from=router_router_route&to=gone");
  });

  it("a node link reopens the view of the last visit in this tab", async () => {
    sessionStorage.setItem("cairn.view", "trace");
    at("#/node?id=router_router_route");
    const first = render(App);
    expect(await screen.findByRole("main", { name: "Trace canvas" })).toBeInTheDocument();
    first.unmount();
    // The map keeps its place in the fragment: it is written before the map opens.
    sessionStorage.setItem("cairn.view", "map");
    at("#/node?id=router_router_route");
    render(App);
    expect(await screen.findByRole("main", { name: "Overview graph canvas" })).toBeInTheDocument();
    expect(location.hash).toMatch(/^#\/map\?.*node=router_router_route/);
    expect(await screen.findByRole("heading", { level: 2, name: /\.route\(\)/ })).toBeInTheDocument();
  });

  it("a fragment that repeats the selection leaves the panel on its tab", async () => {
    at("#/node?id=router_router_route");
    render(App);
    await waitFor(() => expect(crumbs()).toHaveLength(6));
    await fireEvent.click(screen.getByRole("tab", { name: "Files" }));
    await go("#/map?node=router_router_route");
    expect(screen.getByRole("tab", { name: "Files" })).toHaveAttribute("aria-selected", "true");
  });

  it("the Overview graph entry opens the map at the selection", async () => {
    at("#/node?id=router_router_route");
    render(App);
    await screen.findByRole("heading", { level: 2, name: /\.route\(\)/ });
    expect(await older("Overview graph")).toHaveAttribute("href", "#/map?node=router_router_route");
  });
});

describe("keyboard", () => {
  it("Esc goes up one breadcrumb level at a time", async () => {
    at("#/node?id=router_router_route");
    render(App);
    await waitFor(() => expect(crumbs()).toHaveLength(6));
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(location.hash).toBe("#/node?id=router_router");
    expect(crumbs().at(-1)).toBe("Router<S>");
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(location.hash).toBe("#/node?id=router_rs");
    await fireEvent.keyDown(document.body, { key: "Escape" });
    // The module stands for no node: nothing is selected and the module is the scope,
    // which the card canvas keeps in the fragment.
    expect(crumbs()).toEqual(["pebble", "server and router", "src"]);
    expect(location.hash).toBe("#/explore?in=mod%3Asrc");
    expect(await screen.findByRole("heading", { name: "src" })).toBeInTheDocument();
    // The URL no longer names the old node, so a link to it selects it again.
    await go("#/node?id=router_rs");
    await waitFor(() => expect(crumbs().at(-1)).toBe("router.rs"));
    await fireEvent.keyDown(document.body, { key: "Escape" });
    await fireEvent.keyDown(document.body, { key: "Escape" });
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(crumbs()).toEqual(["pebble"]);
    // At the root there is nowhere left to go.
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(crumbs()).toEqual(["pebble"]);
  });

  it("a breadcrumb step goes straight to that level", async () => {
    at("#/node?id=router_router_route");
    render(App);
    await waitFor(() => expect(crumbs()).toHaveLength(6));
    await fireEvent.click(screen.getByRole("button", { name: "router.rs" }));
    expect(location.hash).toBe("#/node?id=router_rs");
    expect(crumbs()).toHaveLength(4);
  });

  it("? opens the shortcut list, and Esc closes it without leaving the node", async () => {
    at("#/node?id=router_router_route");
    render(App);
    await waitFor(() => expect(crumbs()).toHaveLength(6));
    await fireEvent.keyDown(document.body, { key: "?" });
    const dialog = await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
    await fireEvent.keyDown(dialog, { key: "Escape" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(crumbs()).toHaveLength(6);
    expect(location.hash).toBe("#/node?id=router_router_route");
  });

  it("an open dialog takes the keys; Esc closes it even when focus has left it", async () => {
    localStorage.removeItem(WELCOME_KEY);
    render(App);
    await screen.findByRole("dialog", { name: /Learn this codebase/ });
    document.body.focus();
    await fireEvent.keyDown(document.body, { key: "/" });
    await fireEvent.keyDown(document.body, { key: "?" });
    expect(screen.queryByLabelText("Search by name or path")).not.toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Keyboard shortcuts" })).not.toBeInTheDocument();
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(localStorage.getItem(WELCOME_KEY)).toBe("seen");
  });

  it("/ focuses search, and so does the toolbar field", async () => {
    render(App);
    await fireEvent.keyDown(document.body, { key: "/" });
    await waitFor(() => expect(screen.getByLabelText("Search by name or path")).toHaveFocus());
    await fireEvent.keyDown(screen.getByLabelText("Search by name or path"), { key: "Escape" });
    expect(screen.queryByLabelText("Search by name or path")).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: "Search" }));
    await waitFor(() => expect(screen.getByLabelText("Search by name or path")).toHaveFocus());
  });

  it("/ and Ctrl K search the lessons too in the views that show them", async () => {
    at("#/learn");
    render(App);
    await screen.findByRole("heading", { level: 1, name: "Learn pebble" });
    await fireEvent.keyDown(document.body, { key: "/" });
    await waitFor(() => expect(screen.getByRole("combobox", { name: "Search" })).toHaveFocus());
    expect(screen.queryByLabelText("Search by name or path")).not.toBeInTheDocument();
    // Not a second one over it, and no help either.
    await fireEvent.keyDown(document.body, { key: "?" });
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    await fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: "Search" }));
    await waitFor(() => expect(screen.getByRole("combobox", { name: "Search" })).toHaveFocus());
  });

  it("/ typed into a field is just a character", async () => {
    at("#/trace");
    render(App);
    const box = await screen.findByLabelText("From");
    box.focus();
    await fireEvent.keyDown(box, { key: "/" });
    expect(screen.queryByLabelText("Search by name or path")).not.toBeInTheDocument();
  });
});

describe("side panel", () => {
  it("Files lists the folder around the selection, with the way to it open", async () => {
    at("#/node?id=router_router_route");
    render(App);
    await waitFor(() => expect(crumbs()).toHaveLength(6));
    await fireEvent.click(screen.getByRole("tab", { name: "Files" }));
    const tree = await screen.findByRole("list", { name: "Files" });
    expect(within(tree).getByRole("link", { name: "main.rs" })).toHaveAttribute("href", "#/node?id=main_rs");
    expect(within(tree).getByRole("button", { name: "Collapse router.rs" })).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("tab", { name: "Files" })).toHaveAttribute("aria-selected", "true");
  });

  it("Tour shows its empty state; arrow keys move between tabs", async () => {
    render(App);
    const tour = screen.getByRole("tab", { name: "Tour" });
    tour.focus();
    await fireEvent.keyDown(tour, { key: "ArrowRight" });
    expect(screen.getByRole("tab", { name: "Info" })).toHaveFocus();
    await fireEvent.keyDown(screen.getByRole("tab", { name: "Info" }), { key: "ArrowLeft" });
    expect(screen.getByRole("tab", { name: "Tour" })).toHaveFocus();
    expect(screen.getByRole("heading", { name: "Your tour will appear here" })).toBeInTheDocument();
  });
});

describe("theme and welcome", () => {
  it("is dark by default and the switch persists", async () => {
    initTheme();
    render(App);
    expect(document.documentElement).toHaveAttribute("data-theme", "dark");
    const themes = async () => {
      await fireEvent.click(screen.getByRole("button", { name: "Theme" }));
      return within(screen.getByRole("dialog", { name: "Theme" }));
    };
    const menu = await themes();
    expect(menu.getByRole("button", { name: "Dark" })).toHaveAttribute("aria-pressed", "true");
    await fireEvent.click(menu.getByRole("button", { name: "Light" }));
    expect(document.documentElement).toHaveAttribute("data-theme", "light");
    expect(localStorage.getItem(THEME_KEY)).toBe("light");
    await fireEvent.click((await themes()).getByRole("button", { name: "Like the system" }));
    expect(localStorage.getItem(THEME_KEY)).toBe("system");
    await fireEvent.click((await themes()).getByRole("button", { name: "Dark" }));
  });

  it("welcomes on the first run with at most four cards, then never again", async () => {
    localStorage.removeItem(WELCOME_KEY);
    const first = render(App);
    const dialog = await screen.findByRole("dialog", { name: /Learn this codebase/ });
    const cards = within(dialog).getAllByRole("listitem");
    expect(cards.length).toBeGreaterThan(0);
    expect(cards.length).toBeLessThanOrEqual(4);
    await fireEvent.click(within(dialog).getByRole("button", { name: "Start exploring" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(localStorage.getItem(WELCOME_KEY)).toBe("seen");
    first.unmount();
    render(App);
    expect(await screen.findByTestId("canvas-level")).toHaveTextContent("pebble");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    // It can still be opened from the toolbar.
    await fireEvent.click(screen.getByRole("button", { name: "Show the welcome" }));
    expect(screen.getByRole("dialog", { name: /Learn this codebase/ })).toBeInTheDocument();
  });

  it("a welcome nobody closed shows again", async () => {
    localStorage.removeItem(WELCOME_KEY);
    const first = render(App);
    await screen.findByRole("dialog", { name: /Learn this codebase/ });
    first.unmount();
    expect(localStorage.getItem(WELCOME_KEY)).toBeNull();
  });

  it("Esc closes the welcome for good without moving the breadcrumb", async () => {
    localStorage.removeItem(WELCOME_KEY);
    render(App);
    const dialog = await screen.findByRole("dialog", { name: /Learn this codebase/ });
    await fireEvent.keyDown(dialog, { key: "Escape" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(localStorage.getItem(WELCOME_KEY)).toBe("seen");
  });
});

describe("modes", () => {
  const mode = (name: string) => within(screen.getByRole("radiogroup", { name: "Mode" })).getByRole("radio", { name });
  const tabs = () => screen.getAllByRole("tab").map((t) => t.textContent?.trim());

  it("starts in Learn: the Tour tab first, with a helpful empty state", async () => {
    render(App);
    expect(mode("Learn")).toBeChecked();
    expect(tabs()).toEqual(["Tour", "Info", "Files"]);
    expect(screen.getByRole("tab", { name: "Tour" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("heading", { name: "Your tour will appear here" })).toBeInTheDocument();
    expect(screen.getByRole("main", { name: "Cards canvas" })).toHaveAttribute("data-persona", "learn");
    await screen.findByTestId("canvas-level");
  });

  it("Overview opens Info and keeps files; Deep dive shows symbols; each remembers per repository", async () => {
    render(App);
    await screen.findByTestId("canvas-level");
    await fireEvent.click(mode("Overview"));
    expect(tabs()).toEqual(["Info", "Files", "Tour"]);
    expect(screen.getByRole("tab", { name: "Info" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("main", { name: "Cards canvas" })).toHaveAttribute("data-persona", "overview");
    await waitFor(() => expect(localStorage.getItem("cairn.persona.pebble")).toBe("overview"));

    await fireEvent.click(mode("Deep dive"));
    expect(screen.getByRole("main", { name: "Cards canvas" })).toHaveAttribute("data-persona", "deep");
    expect(localStorage.getItem("cairn.persona.pebble")).toBe("deep");
  });

  it("restores the repository's last mode on load", async () => {
    localStorage.setItem("cairn.persona.pebble", "deep");
    render(App);
    await waitFor(() => expect(mode("Deep dive")).toBeChecked());
    expect(tabs()[0]).toBe("Info");
  });

  it("a link with ?persona= sets the mode and wins over the stored one", async () => {
    localStorage.setItem("cairn.persona.pebble", "deep");
    at("#/explore?persona=overview");
    render(App);
    await waitFor(() => expect(mode("Overview")).toBeChecked());
    await waitFor(() => expect(localStorage.getItem("cairn.persona.pebble")).toBe("overview"));
    await go("#/explore?persona=deep");
    await waitFor(() => expect(mode("Deep dive")).toBeChecked());
  });

  it("explains each mode in the help", async () => {
    render(App);
    const help = screen.getByRole("region", { name: "Modes", hidden: true });
    for (const t of ["Overview", "Learn", "Deep dive"]) expect(within(help).getByRole("rowheader", { name: new RegExp(t), hidden: true })).toBeInTheDocument();
  });
});

describe("mode help", () => {
  it("Esc closes the sheet without going up the breadcrumb", async () => {
    at("#/node?id=router_router_route");
    render(App);
    await waitFor(() => expect(crumbs()).toHaveLength(6));
    const summary = document.querySelector<HTMLElement>(".help summary")!;
    await fireEvent.click(summary);
    expect(document.querySelector<HTMLDetailsElement>(".help")!.open).toBe(true);
    await fireEvent.keyDown(summary, { key: "Escape" });
    expect(document.querySelector<HTMLDetailsElement>(".help")!.open).toBe(false);
    expect(crumbs()).toHaveLength(6);
  });
});

describe("domain view", () => {
  it("hides the canvas's trail and node, Esc leaves the trail alone, and a node opened there shows in Info", async () => {
    at("#/node?id=router_router_route");
    render(App);
    await waitFor(() => expect(crumbs()).toHaveLength(6));
    expect(await screen.findByRole("heading", { level: 2, name: /\.route\(\)/ })).toBeInTheDocument();
    await go("#/domain");
    await waitFor(() => expect(crumbs()).toEqual(["pebble"]));
    expect(await screen.findByRole("heading", { level: 2, name: "Nothing selected" })).toBeInTheDocument();
    // No breadcrumb is shown below the repository: Esc does not walk the hidden one.
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(location.hash).toBe("#/domain");
    // A node opened from the view (a cited chip) shows in Info.
    await go("#/node?id=router_rs");
    expect(await screen.findByRole("heading", { level: 2, name: /router\.rs/ })).toBeInTheDocument();
    expect(crumbs()).toEqual(["pebble"]);
  });
});
