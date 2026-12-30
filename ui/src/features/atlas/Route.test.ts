import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import atlas from "../../../../fixtures/api/getAtlas.json";
import trail from "../../../../fixtures/api/getTrail.written.json";
import blank from "../../../../fixtures/api/getTrailProgress.json";
import { live } from "../../lib/live";
import { wholeMap } from "../../lib/atlas/camera";
import type { Atlas } from "../../lib/atlas/codebase";
import { explore } from "../../lib/atlas/explore.svelte";
import { layoutOf } from "../../lib/atlas/layout";
import { loader } from "../../lib/atlas/load.svelte";
import { session } from "../../lib/atlas/session.svelte";
import { sized } from "../../lib/atlas/testing";
import Route from "./Route.svelte";

const STAGE = { w: 900, h: 600 };
const SOURCE = Array.from({ length: 30 }, (_, i) => `line ${i + 1}`).join("\n");
let served: Atlas;
let unsize: () => void;

beforeEach(() => {
  served = structuredClone(atlas) as Atlas;
  loader.codebase = null;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (u: URL | string) => {
      const { pathname } = new URL(String(u), "http://x");
      const body = pathname.endsWith("/atlas")
        ? served
        : pathname.endsWith("/trail/progress")
          ? blank
          : pathname.endsWith("/trail")
            ? trail
            : pathname.endsWith("/ideas")
              ? { file: "x", marks: [] }
              : { file: "x", span: { start: 1, end: 30 }, total_lines: 30, text: SOURCE };
      return new Response(JSON.stringify(body));
    }),
  );
  unsize = sized(STAGE.w, STAGE.h);
  explore.clear();
  explore.ends(null, null);
  explore.hidden = {};
  explore.symbols = false;
  explore.panel = false;
  explore.layers = true;
  explore.colour = "category";
  session.back = null;
});
afterEach(() => {
  unsize();
  vi.unstubAllGlobals();
});

async function open() {
  const r = render(Route);
  await screen.findByRole("region", { name: "Map" });
  return r;
}
const click = (e: Element) => fireEvent.click(e);
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const press = (key: string, target: Element = document.body) => fireEvent.keyDown(target, { key });
const title = () => screen.getByRole("heading", { level: 1 }).textContent;
const tab = (name: string) => screen.getByRole("tab", { name });
/** Presses the map where this file is, or this symbol of it, or beside everything. */
async function pressMap(path: string | null, symbol?: number) {
  const cb = loader.codebase!;
  const l = layoutOf(cb, explore.symbols, STAGE);
  const c = wholeMap(l, STAGE);
  const r = path === null ? { x: l.w + 5, y: -5, w: 0 } : (symbol === undefined ? l.file[cb.file(path)!.i] : l.symbol[symbol])!;
  const at = { button: 0, pointerId: 1, clientX: (r.x + r.w / 2 - c.x) * c.s, clientY: (r.y + 10 - c.y) * c.s };
  const canvas = screen.getByRole("img", { name: /^Map of/ });
  canvas.setPointerCapture = () => {};
  await fireEvent(canvas, new MouseEvent("pointerdown", { bubbles: true, ...at }));
  await fireEvent(canvas, new MouseEvent("pointerup", { bubbles: true, ...at }));
}
/** Types into one of the two fields of a path and takes the first suggestion. */
async function choose(label: string, text: string) {
  const field = screen.getByRole("combobox", { name: label });
  await fireEvent.focus(field);
  await fireEvent.input(field, { target: { value: text } });
  await press("Enter", field);
}

describe("the map page", () => {
  it("opens with the codebase as a whole", async () => {
    await open();
    expect(title()).toBe(served.name);
    expect(screen.getByText("Where it starts")).toBeInTheDocument();
    expect(button(/^main/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /The trail/ })).toHaveAttribute("href", expect.stringContaining("#/learn/"));
  });

  it("hides files by type, says how many are left, and shows everything again", async () => {
    await open();
    await click(button(/^Tests/));
    expect(button(/^Tests/)).toHaveAttribute("aria-pressed", "false");
    await click(button(/^Filter/));
    const panel = within(screen.getByRole("dialog", { name: "Filter" }));
    expect(panel.getByText(/of 7 files/).textContent).toMatch(/^6 of 7 files/);
    // A group with one value says nothing, so it is not there.
    expect(panel.getByRole("group", { name: "Type of file" })).toBeInTheDocument();
    await click(panel.getByRole("button", { name: "Only Docs" }));
    expect(panel.getByText(/of 7 files/).textContent).toMatch(/^1 of 7 files/);
    await click(panel.getByRole("button", { name: "All: Type of file" }));
    expect(panel.getByText(/of 7 files/).textContent).toMatch(/^7 of 7 files/);
  });

  it("offers a way out when the filter hides every file", async () => {
    await open();
    for (const name of [/^Code/, /^Tests/, /^Docs/]) await click(button(name));
    expect(screen.getByText("The filter hides every file.")).toBeInTheDocument();
    await click(button("Show everything"));
    expect(screen.queryByText("The filter hides every file.")).not.toBeInTheDocument();
  });

  it("does not list a filter with a single value", async () => {
    served.files.forEach((f) => (f.category = "code"));
    await open();
    expect(within(screen.getByRole("group", { name: "Types of file" })).queryAllByRole("button")).toEqual([]);
    await press("f");
    expect(screen.queryByRole("group", { name: "Type of file" })).not.toBeInTheDocument();
    expect(screen.getByRole("group", { name: "Layers" })).toBeInTheDocument();
  });

  it("finds a file by name and shows what uses it, line by line", async () => {
    await open();
    await click(tab("Files"));
    await fireEvent.input(screen.getByRole("searchbox", { name: "Find a file" }), { target: { value: "stor" } });
    await click(button("store.rs"));
    expect(title()).toBe("store.rs");
    expect(tab("Info")).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("heading", { name: "Used by 2 files" })).toBeInTheDocument();
    await click(screen.getAllByRole("button", { name: /imports/ })[0]!);
    expect(explore.code).toMatchObject({ file: "src/router.rs" });
    expect(await screen.findByRole("button", { name: "Close the code" })).toBeInTheDocument();
    // Escape takes back the code first, then the file.
    await press("Escape");
    expect(screen.queryByRole("button", { name: "Close the code" })).not.toBeInTheDocument();
    expect(title()).toBe("store.rs");
    await press("Escape");
    expect(title()).toBe(served.name);
  });

  it("keeps the keyboard in the panel when the row that was pressed is gone", async () => {
    await open();
    await pressMap("src/store.rs");
    const row = screen.getByRole("button", { name: "router.rs" });
    row.focus();
    await click(row);
    expect(title()).toBe("router.rs");
    await waitFor(() => expect(screen.getByRole("tabpanel")).toHaveFocus());
  });

  it("opens folders, and says how many files the filter hides", async () => {
    await open();
    await click(button(/^Tests/));
    await click(tab("Files"));
    expect(button(/^src/)).toHaveAttribute("aria-expanded", "false");
    await click(button(/^src/));
    expect(button("router.rs")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^tests/ })).not.toBeInTheDocument();
    expect(screen.getByText("1 file hidden by the filter.")).toBeInTheDocument();
  });

  it("shows how far a change would reach", async () => {
    await open();
    await pressMap("src/store.rs");
    expect(title()).toBe("store.rs");
    await click(button("What would a change touch?"));
    expect(screen.getByText("2 files use it directly, 2 more within two further steps.")).toBeInTheDocument();
    expect(screen.getByText("Two steps further")).toBeInTheDocument();
    await press("Escape");
    expect(button("What would a change touch?")).toBeInTheDocument();
    await pressMap(null);
    expect(title()).toBe(served.name);
  });

  it("goes from a file to a symbol in it and to what uses that", async () => {
    await open();
    await pressMap("src/router.rs");
    await click(button(/^Router::route\W*method$/));
    expect(title()).toBe("Router::route");
    expect(screen.getByRole("heading", { name: "Used by 1" })).toBeInTheDocument();
    await click(button("Open the code"));
    expect(explore.code).toMatchObject({ file: "src/router.rs" });
    // The code goes along with what is selected.
    await click(button("handle"));
    expect(explore.code).toMatchObject({ file: "src/server.rs" });
  });

  it("names the file that uses a symbol when no symbol in it does", async () => {
    const { links, files } = served;
    const names = files.flatMap((f) => f.symbols.map((s) => s.name));
    const get = names.indexOf("get");
    // An import: a link of the whole file. That of `route` tells about its own file already.
    for (const path of ["src/main.rs", "src/router.rs"]) {
      links.source.push(-1 - files.findIndex((f) => f.path === path));
      links.target.push(get);
      for (const [column, value] of [["relation", 0], ["confidence", 0], ["score", 100], ["line", 2]] as const) links[column].push(value);
    }
    await open();
    explore.symbol(loader.codebase!, loader.codebase!.symbols[get]!);
    expect(await screen.findByRole("heading", { name: "Used by 2" })).toBeInTheDocument();
    await click(button("main.rs"));
    expect(title()).toBe("main.rs");
  });

  it("finds the way between two files and walks it with the arrow keys", async () => {
    await open();
    await click(button("Path"));
    await choose("From", "main");
    expect(screen.getByText(/^You can reach 3 files from here/)).toBeInTheDocument();
    await choose("To", "store");
    const list = () => screen.getAllByRole("listitem").filter((li) => li.querySelector(".pin"));
    expect(list().map((li) => li.querySelector(".fname")!.textContent)).toEqual(["main.rs", "server.rs", "router.rs", "store.rs"]);
    await click(button("Walk it, step by step"));
    expect(screen.getByText("Step 1 of 3")).toBeInTheDocument();
    expect(explore.code).toMatchObject({ file: "src/main.rs" });
    await press("ArrowRight");
    await press("ArrowRight");
    expect(screen.getByText("Step 3 of 3")).toBeInTheDocument();
    await press("ArrowRight");
    expect(screen.getByText("You are there")).toBeInTheDocument();
    await press("ArrowRight");
    await press("ArrowLeft");
    expect(screen.getByText("Step 3 of 3")).toBeInTheDocument();
    // Out of the walk, then out of the path.
    await press("Escape");
    expect(button("Walk it, step by step")).toBeInTheDocument();
    await press("Escape");
    expect(tab("Info")).toHaveAttribute("aria-selected", "true");
  });

  it("takes the two files of a path from the map, and says when nothing joins them", async () => {
    await open();
    await click(tab("Path"));
    await pressMap("src/store.rs");
    expect(screen.getByText("No link leads from it to another file.")).toBeInTheDocument();
    await pressMap("src/main.rs");
    expect(screen.getByText(/^Nothing leads that way. The other way round, there is a path/)).toBeInTheDocument();
    // The next press starts anew.
    await pressMap("README.md");
    await pressMap("src/main.rs");
    expect(screen.getByText("No chain of uses joins them.")).toBeInTheDocument();
  });

  it("begins a path at the file of the symbol that is selected, and takes its code along when it is left", async () => {
    await open();
    await pressMap("src/server.rs");
    await click(button(/^handle\W*function$/));
    await click(tab("Path"));
    expect(explore.from).toBe(loader.codebase!.file("src/server.rs")!.i);
    await choose("To", "store");
    await click(button("Walk it, step by step"));
    expect(explore.code).toMatchObject({ file: "src/server.rs" });
    await click(tab("Info"));
    expect(explore.code).toBeNull();
    expect(title()).toBe("handle");
  });

  it("takes the file of a symbol that is pressed on the way between two files", async () => {
    await open();
    await press("s");
    await click(tab("Path"));
    const cb = loader.codebase!;
    const store = cb.file("src/store.rs")!;
    await pressMap(store.path, store.symbols[0]!.i);
    expect(explore.from).toBe(store.i);
    expect(screen.getByText("No link leads from it to another file.")).toBeInTheDocument();
  });

  it("shows only the links between two layers", async () => {
    await open();
    const layers = within(screen.getByRole("region", { name: "Layers" }));
    await click(layers.getByRole("button", { name: /^server and router/ }));
    expect(title()).toBe("server and router");
    await click(screen.getByRole("button", { name: /^\d+ links$/ }));
    expect(title()).toBe("server and router and store and tests");
    expect(screen.getByText(/you can read, test and change store and tests without knowing server and router/)).toBeInTheDocument();
    await press("Escape");
    expect(title()).toBe("server and router");
    await click(layers.getByRole("button", { name: "Hide server and router" }));
    expect(layers.getByRole("button", { name: /^server and router/ })).toHaveTextContent(/0\/4$/);
  });

  it("has a key for the symbols, and none while a name is typed", async () => {
    await open();
    await press("s");
    expect(button("+ Symbols")).toHaveAttribute("aria-pressed", "true");
    await click(tab("Files"));
    await press("s", screen.getByRole("searchbox", { name: "Find a file" }));
    expect(button("+ Symbols")).toHaveAttribute("aria-pressed", "true");
  });

  it("leads back to the lesson it was opened from", async () => {
    const stop = trail.chapters[0]!.stops[1]!;
    session.back = stop.id;
    await open();
    const back = screen.getByRole("link", { name: "Back to stop 2" });
    expect(back).toHaveAttribute("href", `#/learn/${stop.id}`);
    await click(back);
    expect(session.back).toBeNull();
  });

  it("keeps what is selected when a new graph moves the files", async () => {
    const view = await open();
    await pressMap("src/store.rs");
    explore.hidden = { layer: new Set([loader.codebase!.layers.findIndex((l) => l.title === "Everything else")]) };
    // A new file in front: every number after it changes.
    served.files.unshift({ ...structuredClone(served.files[0]!), path: "AAA.md" });
    const end = (n: number) => (n < 0 ? n - 1 : n);
    served.links.source = served.links.source.map(end);
    served.links.target = served.links.target.map(end);
    view.unmount();
    live.version++;
    await open();
    await waitFor(() => expect(loader.codebase!.files[0]!.path).toBe("AAA.md"));
    expect(title()).toBe("store.rs");
    // The map has the new places too, without being opened again.
    await pressMap("src/main.rs");
    expect(title()).toBe("main.rs");
    await pressMap("src/store.rs");
    expect(title()).toBe("store.rs");
    // And lets go of it when it is gone.
    view.unmount();
    served.files = served.files.filter((f) => f.path !== "src/store.rs" && f.path !== "tests/roundtrip.rs");
    served.links = { ...served.links, source: [], target: [], relation: [], confidence: [], score: [], line: [] };
    live.version++;
    render(Route);
    await waitFor(() => expect(explore.selected).toBeNull());
  });
});
