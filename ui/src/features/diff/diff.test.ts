import { afterEach, describe, expect, it, vi } from "vitest";
import diffReady from "../../../../fixtures/api/getDiff.json";
import diffNone from "../../../../fixtures/api/getDiff.no-git.json";
import { canvasHooks } from "../canvas/hooks.svelte";
import type { Card } from "../canvas/model";
import { diffMode, markFor, type DiffOverlay } from "./diff.svelte";

const card = (id: string, node: string | null = null) => ({ id, node }) as Card;

describe("markFor", () => {
  const mark = markFor(diffReady as DiffOverlay, new Map([["area:storage", ["store_rs"]]]));

  it("marks changed nodes danger and affected ones warn", () => {
    expect(mark(card("sym:store_memorystore_get", "store_memorystore_get"))).toEqual({ tone: "danger", badge: "changed" });
    expect(mark(card("sym:server_run", "server_run"))).toEqual({ tone: "warn", badge: "affected" });
    expect(mark(card("sym:other", "other"))).toBeNull();
  });

  it("marks a card with no node by its hierarchy item or its area members", () => {
    expect(mark(card("mod:src"))).toEqual({ tone: "danger", badge: "changed" });
    expect(mark(card("mod:tests"))).toEqual({ tone: "warn", badge: "affected" });
    expect(mark(card("area:storage"))).toEqual({ tone: "danger", badge: "changed" });
  });
});

describe("diffMode", () => {
  afterEach(() => {
    diffMode.set(false);
    vi.unstubAllGlobals();
  });

  function serve(diff: unknown) {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: URL) => {
        const body = String(url).includes("/api/diff") ? diff : { areas: [] };
        return new Response(JSON.stringify(body), { status: 200, headers: { "content-type": "application/json" } });
      }),
    );
  }

  it("adds the overlay when on and removes it when off", async () => {
    serve(diffReady);
    diffMode.set(true);
    await vi.waitFor(() => expect(canvasHooks.overlays.map((o) => o.id)).toEqual(["diff"]));
    diffMode.set(false);
    expect(canvasHooks.overlays).toHaveLength(0);
    expect(diffMode.overlay).toBeNull();
  });

  it("marks nothing outside a git repository", async () => {
    serve(diffNone);
    diffMode.set(true);
    await vi.waitFor(() => expect(diffMode.overlay?.status).toBe("git_required"));
    expect(canvasHooks.overlays).toHaveLength(0);
  });
});
