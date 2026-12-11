import { describe, expect, it } from "vitest";
import { addCanvasOverlay, canvasHooks } from "./hooks.svelte";
import type { Card } from "./model";

const card = { id: "a", node: "a" } as Card;

describe("canvas overlays", () => {
  it("removes an overlay with the function add returned", () => {
    const remove = addCanvasOverlay({ id: "t", card: () => ({ tone: "warn" }) });
    expect(canvasHooks.cardMark(card)).toEqual({ tone: "warn" });
    remove();
    expect(canvasHooks.overlays).toHaveLength(0);
    expect(canvasHooks.cardMark(card)).toBeNull();
  });

  it("lets a later overlay with the same id replace the first, and keeps it when the first is removed", () => {
    const first = addCanvasOverlay({ id: "t", card: () => ({ badge: "one" }) });
    const second = addCanvasOverlay({ id: "t", card: () => ({ badge: "two" }) });
    expect(canvasHooks.cardMark(card)).toEqual({ badge: "two" });
    first();
    expect(canvasHooks.cardMark(card)).toEqual({ badge: "two" });
    second();
    expect(canvasHooks.overlays).toHaveLength(0);
  });

  it("puts an under-layer below the others whatever the order, and does not fade what they point at", () => {
    const top = addCanvasOverlay({ id: "tour", card: () => ({ tone: "accent", badge: "step 1" }) });
    const under = addCanvasOverlay({ id: "progress", layer: "under", card: () => ({ tone: "muted", badge: "unread", dim: true }) });
    expect(canvasHooks.cardMark(card)).toEqual({ tone: "accent", badge: "step 1" });
    top();
    expect(canvasHooks.cardMark(card)).toEqual({ tone: "muted", badge: "unread", dim: true });
    // A route that only colours its cards: its colour alone, no background word.
    const route = addCanvasOverlay({ id: "path", card: () => ({ tone: "accent" }) });
    expect(canvasHooks.cardMark(card)).toEqual({ tone: "accent" });
    route();
    // A filter that only fades keeps the progress badge, faded.
    const filter = addCanvasOverlay({ id: "filter", card: () => ({ dim: true }) });
    expect(canvasHooks.cardMark(card)).toEqual({ tone: "muted", badge: "unread", dim: true });
    filter();
    under();
  });

  it("merges marks, the last overlay winning", () => {
    const a = addCanvasOverlay({ id: "a", card: () => ({ tone: "accent", badge: "step 1" }) });
    const b = addCanvasOverlay({ id: "b", card: () => ({ tone: "danger" }) });
    expect(canvasHooks.cardMark(card)).toEqual({ tone: "danger", badge: "step 1" });
    a();
    b();
  });
});
