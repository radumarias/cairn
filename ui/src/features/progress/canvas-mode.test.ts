import { render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import paths from "../../../../fixtures/api/listPaths.json";
import report from "../../../../fixtures/api/getProgress.json";
import { post } from "../../api/client";
import { live } from "../../lib/live";
import { addCanvasOverlay, canvasHooks } from "../canvas/hooks.svelte";
import { ProgressMode, progressMode } from "./canvas-mode.svelte";
import type { ProgressData } from "./model";
import ProgressToggle from "./ProgressToggle.svelte";

const data = { report, paths } as unknown as ProgressData;
const card = (level: string, id: string, node: string | null) => ({ level, id, node }) as never;
const markOf = (node: string) => canvasHooks.cardMark(card("symbol", node, node));
const hasOverlay = () => canvasHooks.overlays.some((o) => o.id === "progress");

afterEach(() => {
  progressMode.set(false);
  vi.unstubAllGlobals();
});

describe("progress mode", () => {
  it("adds the progress overlay when on and removes it when off", async () => {
    const mode = new ProgressMode(async () => data);
    mode.set(true);
    await waitFor(() => expect(hasOverlay()).toBe(true));
    expect(markOf("main_main")).toMatchObject({ badge: "read" });
    mode.set(false);
    expect(hasOverlay()).toBe(false);
  });

  it("reads progress again after a step is recorded, and not when off", async () => {
    const load = vi.fn(async () => data);
    const mode = new ProgressMode(load);
    vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 200 })));
    mode.set(true);
    await waitFor(() => expect(load).toHaveBeenCalledTimes(1));
    await post("/api/progress", { step: "s" } as never);
    await waitFor(() => expect(load).toHaveBeenCalledTimes(2));
    await post("/api/checkpoint", { step: "s", answer: ["a"] } as never);
    await waitFor(() => expect(load).toHaveBeenCalledTimes(3));
    mode.set(false);
    await post("/api/progress", { step: "s" } as never);
    await new Promise((r) => setTimeout(r, 10));
    expect(load).toHaveBeenCalledTimes(3);
  });

  it("drops its marks and says why when a reload fails", async () => {
    let fail = false;
    const mode = new ProgressMode(async () => {
      if (fail) throw new Error("down");
      return data;
    });
    mode.set(true);
    await waitFor(() => expect(markOf("main_main")).toMatchObject({ badge: "read" }));
    fail = true;
    await mode.load();
    expect(markOf("main_main")).toBeNull();
    expect(mode.error).toBe("down");
    mode.set(false);
  });

  it("keeps its place in the overlay list on reload, so a later overlay's badge still wins", async () => {
    const load = vi.fn(async () => data);
    const mode = new ProgressMode(load);
    mode.set(true);
    await waitFor(() => expect(markOf("main_main")).toMatchObject({ badge: "read" }));
    const stop = addCanvasOverlay({ id: "tour", card: (c) => (c.node === "main_main" ? { tone: "accent", badge: "step 1" } : null) });
    await mode.load();
    expect(load).toHaveBeenCalledTimes(2);
    expect(markOf("main_main")).toMatchObject({ badge: "step 1" });
    stop();
    mode.set(false);
  });
});

const serveProgress = () => {
  const f = vi.fn(async (url: URL) => new Response(JSON.stringify(String(url).includes("/api/progress") ? report : paths), { status: 200 }));
  vi.stubGlobal("fetch", f);
  return () => f.mock.calls.filter(([u]) => String(u).includes("/api/progress")).length;
};

describe("Progress switch", () => {
  it("reads progress again after a live refresh, and when it is shown again", async () => {
    const reads = serveProgress();
    const first = render(ProgressToggle);
    screen.getByRole("button", { name: "Progress" }).click();
    await waitFor(() => expect(reads()).toBe(1));
    live.version += 1;
    await waitFor(() => expect(reads()).toBe(2));
    // Away from Explore the switch is not shown; coming back reads again.
    first.unmount();
    render(ProgressToggle);
    await waitFor(() => expect(reads()).toBe(3));
  });

  it("is a pressed toggle that turns the canvas marks on", async () => {
    serveProgress();
    render(ProgressToggle);
    const button = screen.getByRole("button", { name: "Progress" });
    expect(button).toHaveAttribute("aria-pressed", "false");
    button.click();
    await waitFor(() => expect(button).toHaveAttribute("aria-pressed", "true"));
    await waitFor(() => expect(hasOverlay()).toBe(true));
    button.click();
    await waitFor(() => expect(hasOverlay()).toBe(false));
  });
});
