import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { explore } from "../../../lib/atlas/explore.svelte";
import { loader } from "../../../lib/atlas/load.svelte";
import { sample } from "../../../lib/atlas/testing";
import Search from "./Search.svelte";

const cb = sample();
let search: { show: () => Promise<void> };

beforeEach(() => {
  history.replaceState(null, "", "#/learn");
  explore.clear();
  loader.codebase = cb;
  search = render(Search).component as unknown as typeof search;
});
afterEach(() => {
  loader.codebase = null;
  vi.unstubAllGlobals();
  document.querySelectorAll("[aria-modal]").forEach((e) => e.remove());
  history.replaceState(null, "", "#");
});

const dialog = () => screen.queryByRole("dialog", { name: "Search" });
const field = () => screen.getByRole("combobox", { name: "Search" });
const type = (value: string) => fireEvent.input(field(), { target: { value } });
const press = (key: string) => fireEvent.keyDown(field(), { key });
const options = () => screen.queryAllByRole("option").map((o) => o.textContent!.replace(/\s+/g, " ").trim());
const chosen = () => screen.getByRole("option", { selected: true });
const ctrlK = (init: KeyboardEventInit = { ctrlKey: true }) => fireEvent.keyDown(window, { key: "k", ...init });

describe("Search", () => {
  it("opens and closes with Ctrl K and Cmd K, and starts empty each time", async () => {
    expect(dialog()).toBeNull();
    await ctrlK();
    await waitFor(() => expect(field()).toHaveFocus());
    expect(screen.getByText(/^Type part of a name/)).toBeInTheDocument();
    await type("store");
    await ctrlK();
    expect(dialog()).toBeNull();
    await ctrlK({ metaKey: true });
    expect(field()).toHaveValue("");
  });

  it("stays shut over another dialog, and for other keys", async () => {
    await ctrlK({ ctrlKey: true, shiftKey: true });
    await ctrlK({});
    expect(dialog()).toBeNull();
    const other = document.createElement("div");
    other.setAttribute("aria-modal", "true");
    document.body.append(other);
    await ctrlK();
    expect(dialog()).toBeNull();
  });

  it("groups lessons, files and symbols, and says where each of them is", async () => {
    await search.show();
    await type("store");
    const groups = screen.getAllByRole("group");
    expect(groups.map((g) => g.getAttribute("aria-label"))).toEqual(["Lessons", "Files", "Symbols"]);
    expect(within(groups[0]!).getAllByRole("option").map((o) => o.textContent)).toContain("The store answersThe big picture");
    expect(within(groups[1]!).getByRole("option")).toHaveTextContent("store.rs");
    expect(within(groups[1]!).getByRole("option")).toHaveTextContent("store and tests");
    expect(within(groups[2]!).getAllByRole("option")[0]).toHaveTextContent(/Store.*trait in store\.rs/i);
    await type("zzz");
    expect(options()).toEqual([]);
    expect(screen.getByRole("status")).toHaveTextContent("Nothing in pebble is called that.");
  });

  it("walks through all groups with the arrow keys, and tells assistive technology where it is", async () => {
    await search.show();
    await type("store");
    const all = screen.getAllByRole("option");
    expect(chosen()).toBe(all[0]);
    await press("ArrowUp");
    expect(chosen()).toBe(all[0]);
    for (let i = 0; i < all.length + 3; i++) await press("ArrowDown");
    expect(chosen()).toBe(all.at(-1));
    expect(field()).toHaveAttribute("aria-activedescendant", all.at(-1)!.id);
    // Another text starts at the top again.
    await type("stor");
    expect(chosen()).toBe(screen.getAllByRole("option")[0]);
  });

  it("opens a lesson at its stop", async () => {
    await search.show();
    await type("a line comes in");
    await press("Enter");
    expect(location.hash).toBe("#/learn/start-line");
    expect(dialog()).toBeNull();
  });

  it("opens a file on the map, and a symbol with its code", async () => {
    await search.show();
    await type("server.rs");
    await press("Enter");
    expect(location.hash).toBe("#/atlas");
    expect(explore.selected).toMatchObject({ type: "file", i: cb.file("src/server.rs")!.i });
    expect(explore.code).toBeNull();

    await search.show();
    await type("MemoryStore::get");
    await fireEvent.click(screen.getByRole("option"));
    expect(explore.selected).toMatchObject({ type: "symbol", i: cb.symbol("store_memorystore_get")!.i });
    expect(explore.code).toMatchObject({ file: "src/store.rs", span: { start: 17 } });
  });

  it("does nothing on Enter without a result, and waits for the graph", async () => {
    await search.show();
    await press("Enter");
    expect([dialog() !== null, location.hash]).toEqual([true, "#/learn"]);
    loader.codebase = null;
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Reading the graph…"));
  });
});
