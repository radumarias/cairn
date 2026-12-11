import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import prepFixture from "../../../../fixtures/api/getChangePrep.json";
import searchFixture from "../../../../fixtures/api/searchNodes.json";
import { canvasHooks } from "../canvas/hooks.svelte";
import type { Card } from "../canvas/model";
import type { ChangeApi } from "./api";
import { markFor, clearBlastRadius } from "./overlay.svelte";
import { pathStorageKey, readingHref } from "./reading";
import Route from "./Route.svelte";

const prep = prepFixture as never as Awaited<ReturnType<ChangeApi["prep"]>>;
const card = (node: string | null): Card =>
  ({
    id: node ?? "dir",
    level: "symbol",
    kind: "function",
    label: "x",
    node,
    summary: null,
    detail: null,
    complexity: null,
    category: null,
    counts: [],
    children: 0,
  }) as Card;

function fake(over: Partial<ChangeApi> = {}): ChangeApi {
  return {
    search: async () => searchFixture.nodes as never,
    prep: vi.fn(async () => prep),
    ...over,
  };
}

async function findPrep(api: ChangeApi) {
  render(Route, { api });
  await fireEvent.input(screen.getByLabelText("Symbol to change"), {
    target: { value: "get" },
  });
  await fireEvent.click(screen.getByRole("button", { name: "Find" }));
  const list = await screen.findByRole("list", { name: "Matches" });
  await fireEvent.click(within(list).getAllByRole("button")[0]!);
}

beforeEach(() => {
  sessionStorage.clear();
  history.replaceState(null, "", location.pathname);
});
afterEach(() => {
  clearBlastRadius();
  canvasHooks.overlays = [];
});

describe("change prep", () => {
  it("searches, then shows the blast radius, the tests and the reading list", async () => {
    const api = fake();
    await findPrep(api);
    expect(api.prep).toHaveBeenCalledWith(searchFixture.nodes[0]!.id);
    expect(
      await screen.findByRole("heading", { name: /Before changing/ }),
    ).toBeInTheDocument();
    expect(
      within(screen.getByRole("list", { name: "Affected" })).getAllByRole(
        "link",
      ),
    ).toHaveLength(prep.affected.length);
    expect(
      within(screen.getByRole("list", { name: "Tests" })).getAllByRole("link"),
    ).toHaveLength(prep.tests.length);
  });

  it("opens the reading list in the path player and stores the path first", async () => {
    await findPrep(fake());
    const link = await screen.findByRole("link", {
      name: /Before changing \.get\(\)/,
    });
    expect(link.getAttribute("href")).toBe(
      `#/paths?id=${encodeURIComponent(prep.reading.id)}&step=0`,
    );
    expect(link.getAttribute("href")).toBe(
      readingHref("task:store_memorystore_get"),
    );
    await fireEvent.click(link);
    expect(
      JSON.parse(sessionStorage.getItem(pathStorageKey(prep.reading.id))!),
    ).toEqual(prep.reading);
    expect(
      sessionStorage.getItem("cairn.path.task:store_memorystore_get"),
    ).not.toBeNull();
  });

  it("marks the target and what depends on it through the canvas overlay hook", async () => {
    await findPrep(fake());
    await waitFor(() =>
      expect(canvasHooks.overlays.some((o) => o.id === "change-prep")).toBe(
        true,
      ),
    );
    expect(canvasHooks.cardMark(card(prep.target))).toMatchObject({
      tone: "danger",
    });
    expect(canvasHooks.cardMark(card(prep.affected[0]!))).toMatchObject({
      tone: "warn",
      badge: "affected",
    });
    expect(canvasHooks.cardMark(card("unrelated"))).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    expect(canvasHooks.overlays.some((o) => o.id === "change-prep")).toBe(
      false,
    );
  });

  it("says so when nothing matches", async () => {
    render(Route, { api: fake({ search: async () => [] }) });
    await fireEvent.input(screen.getByLabelText("Symbol to change"), {
      target: { value: "zzz" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Find" }));
    expect(
      await screen.findByText("Nothing matches that."),
    ).toBeInTheDocument();
  });

  it("shows an error when the prep fails", async () => {
    await findPrep(
      fake({ prep: async () => Promise.reject(new Error("boom")) }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent("boom");
  });
});

it("keeps the result when the user comes back, and drops it on a new search", async () => {
  const api = fake();
  const first = await findPrep(api).then(() =>
    screen.findByRole("heading", { name: /Before changing/ }),
  );
  expect(first).toBeInTheDocument();
  cleanup();
  render(Route, { api });
  expect(
    await screen.findByRole("heading", { name: /Before changing/ }),
  ).toBeInTheDocument();
  await fireEvent.input(screen.getByLabelText("Symbol to change"), {
    target: { value: "put" },
  });
  await fireEvent.click(screen.getByRole("button", { name: "Find" }));
  await screen.findByRole("list", { name: "Matches" });
  expect(screen.queryByRole("heading", { name: /Before changing/ })).toBeNull();
  expect(canvasHooks.overlays.some((o) => o.id === "change-prep")).toBe(false);
});

describe("markFor", () => {
  it("leaves cards without a node alone", () => {
    expect(markFor(prep)(card(null))).toBeNull();
  });
});
