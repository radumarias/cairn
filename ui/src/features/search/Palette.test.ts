import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import search from "../../../../fixtures/api/searchNodes.json?raw";
import Palette from "./Palette.svelte";

beforeEach(() => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response(search, { status: 200 })));
  location.hash = "";
});
afterEach(() => vi.unstubAllGlobals());

const lastUrl = () => new URL(String((vi.mocked(fetch).mock.calls.at(-1) as unknown[])[0]));

async function openAndType(text: string, modifier: "ctrlKey" | "metaKey" = "ctrlKey") {
  render(Palette);
  await fireEvent.keyDown(window, { key: "k", [modifier]: true });
  const box = await screen.findByLabelText("Search by name or path");
  await fireEvent.input(box, { target: { value: text } });
  return box;
}

it("opens on Ctrl+K and opens the first match on Enter, even before the debounce", async () => {
  const box = await openAndType("stor");
  await fireEvent.keyDown(box, { key: "Enter" });
  await waitFor(() => expect(location.hash).toBe("#/node?id=store_store"));
  expect(lastUrl().searchParams.get("q")).toBe("stor");
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it("lists an ambiguous name, filters by kind and navigates with the arrows", async () => {
  const box = await openAndType("get", "metaKey");
  await fireEvent.change(screen.getByLabelText("Filter by kind"), { target: { value: "method" } });
  await waitFor(() => expect(lastUrl().searchParams.get("kind")).toBe("method"));
  expect(await within(screen.getByRole("listbox")).findAllByRole("option")).toHaveLength(5);
  await fireEvent.keyDown(box, { key: "ArrowDown" });
  await fireEvent.keyDown(box, { key: "Enter" });
  await waitFor(() => expect(location.hash).toBe("#/node?id=store_rs"));
});

it("closes on Escape", async () => {
  const box = await openAndType("x");
  await fireEvent.keyDown(box, { key: "Escape" });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it("closes on Escape when focus has left it", async () => {
  await openAndType("x");
  await fireEvent.keyDown(document.body, { key: "Escape" });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it("renders labels as text", async () => {
  const evil = JSON.stringify({ nodes: [{ ...JSON.parse(search).nodes[0], label: "<img src=x onerror=alert(1)>" }] });
  vi.mocked(fetch).mockImplementation(async () => new Response(evil));
  await openAndType("x");
  expect(await screen.findByText("<img src=x onerror=alert(1)>")).toBeInTheDocument();
  expect(document.querySelector("img")).toBeNull();
});

it("Enter after a further keystroke opens the match for what is typed, not the stale list", async () => {
  const box = await openAndType("stor");
  await waitFor(() => expect(screen.getAllByRole("option").length).toBeGreaterThan(0));
  await fireEvent.input(box, { target: { value: "storx" } });
  await fireEvent.keyDown(box, { key: "Enter" });
  await waitFor(() => expect(location.hash).toMatch(/^#\/node\?id=/));
  expect(lastUrl().searchParams.get("q")).toBe("storx");
});
