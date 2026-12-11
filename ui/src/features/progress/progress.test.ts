import { render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import paths from "../../../../fixtures/api/listPaths.json";
import report from "../../../../fixtures/api/getProgress.json";
import { collectOverlays } from "../map/overlay-registry";
import progressOverlay, {
  PROGRESS_COLORS,
  setProgressData,
} from "../map/overlays/progress";
import type { MapItem } from "../map/model";
import { styleFrame } from "../map/style";
import { progressCanvasOverlay } from "./canvas-overlay";
import {
  continueStep,
  nodeStates,
  staleSteps,
  stepHref,
  type ProgressData,
} from "./model";
import Route from "./Route.svelte";

const data = { report, paths } as unknown as ProgressData;

const item = (key: string, kind: string, node: string | null): MapItem => ({
  key,
  label: key,
  kind,
  detail: kind,
  node,
  openable: false,
  weight: 1,
  area: null,
});

describe("progress model", () => {
  it("links a stale step to the path player", () => {
    const s = staleSteps(data);
    expect(s.map((x) => x.href)).toEqual(["#/paths?id=follow-request&step=1"]);
    expect(stepHref("a b", 0)).toBe("#/paths?id=a%20b&step=0");
  });
  it("continues at the stale step first", () => {
    expect(continueStep(data)?.stepId).toBe("follow-request/2");
  });
  it("continues at an unread step when nothing is stale", () => {
    const d = {
      ...data,
      report: { ...report, progress: [] },
    } as unknown as ProgressData;
    expect(continueStep(d)?.stepId).toBe("orientation/1");
  });
  it("treats a failed checkpoint as not done", () => {
    const r = {
      ...report,
      progress: [
        {
          learner: "local",
          step: "orientation/1",
          state: "failed",
          content_hash: null,
        },
      ],
    };
    const d = { ...data, report: r } as unknown as ProgressData;
    expect(continueStep(d)?.stepId).toBe("orientation/1");
  });
  it("says stale over read for a node", () => {
    const n = nodeStates(data);
    expect(n.get("server_handle")).toBe("stale");
    expect(n.get("main_main")).toBe("read");
    expect(n.get("store_memorystore_get")).toBe("unread");
  });
});

describe("progress page", () => {
  it("shows coverage, stale lessons with links, and Continue", async () => {
    render(Route, { load: async () => data });
    await waitFor(() => screen.getByText("area:serving"));
    expect(screen.getByText("2 of 9 read, 2 stale")).toBeTruthy();
    const link = screen.getByRole("link", {
      name: "The server reads a request",
    });
    expect(link.getAttribute("href")).toBe("#/paths?id=follow-request&step=1");
    expect(
      screen.getByRole("link", { name: /^Continue/ }).getAttribute("href"),
    ).toBe("#/paths?id=follow-request&step=1");
  });
  it("shows area names from the repository summary, not ids (#133)", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({ areas: [{ id: "area:serving", name: "serving" }] }), { status: 200 })));
    try {
      render(Route, { load: async () => data });
      await waitFor(() => screen.getByText("serving"));
      expect(screen.queryByText("area:serving")).toBeNull();
    } finally {
      vi.unstubAllGlobals();
    }
  });
  it("shows an error", async () => {
    render(Route, { load: async () => Promise.reject(new Error("down")) });
    await waitFor(() => screen.getByRole("alert"));
  });
});

describe("progress overlay colours", () => {
  afterEach(() => {
    document.documentElement.removeAttribute("style");
    document.documentElement.removeAttribute("data-theme");
  });
  it("follow the theme tokens, and the theme when it changes (#133)", () => {
    const root = document.documentElement;
    root.style.setProperty("--accent", "#111111");
    root.style.setProperty("--warn", "#222222");
    root.style.setProperty("--faint", "#333333");
    expect(PROGRESS_COLORS.read).toBe("#111111");
    expect(PROGRESS_COLORS.stale).toBe("#222222");
    expect(PROGRESS_COLORS.unread).toBe("#333333");
    root.dataset.theme = "light";
    root.style.setProperty("--accent", "#444444");
    expect(PROGRESS_COLORS.read).toBe("#444444");
  });
});

describe("progress overlay", () => {
  const frame = {
    id: null,
    level: 0 as const,
    title: "t",
    edges: [],
    items: [
      item("area:serving", "area", null),
      item("area:storage", "area", null),
      item("n1", "symbol", "main_main"),
      item("n2", "symbol", "store_memorystore_get"),
    ],
  };
  const style = () =>
    styleFrame(frame, {
      selected: null,
      overlays: [progressOverlay],
      areaColor: () => "#000000",
    });

  it("is found by the registry and recolours without moving nodes", () => {
    expect(
      collectOverlays({
        "./overlays/progress.ts": { default: progressOverlay },
      }),
    ).toHaveLength(1);
    setProgressData(data);
    const plain = styleFrame(frame, {
      selected: null,
      overlays: [],
      areaColor: () => "#000000",
    });
    const on = style();
    for (const [k, n] of on.nodes) {
      expect([n.x, n.y]).toEqual([
        plain.nodes.get(k)!.x,
        plain.nodes.get(k)!.y,
      ]);
    }
    expect(on.nodes.get("area:serving")!.color).toBe(PROGRESS_COLORS.stale);
    expect(on.nodes.get("area:storage")!.color).toBe(PROGRESS_COLORS.unread);
    expect(on.nodes.get("n1")!.color).toBe(PROGRESS_COLORS.read);
    expect(on.nodes.get("n2")!.color).toBe(PROGRESS_COLORS.unread);
  });
  it("marks canvas cards", () => {
    const o = progressCanvasOverlay(data);
    const card = (level: string, id: string, node: string | null) =>
      ({ level, id, node }) as never;
    expect(o.card!(card("area", "area:serving", null))?.badge).toBe("stale");
    expect(o.card!(card("file", "f", "main_main"))?.badge).toBe("read");
    expect(o.card!(card("file", "g", null))).toBeNull();
  });
});
