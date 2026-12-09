import { describe, expect, it, vi } from "vitest";
import moduleFixture from "../../../../fixtures/api/getHierarchy.module.json";
import { hierarchyFrame, type HierarchyView } from "./model";
import { collectOverlays, overlays } from "./overlay-registry";
import confidence, { CONFIDENCE_COLORS } from "./overlays/confidence";
import { CURVED_MAX, defineOverlay, EDGE_COLOR, styleFrame, withOpacity } from "./style";

const frame = hierarchyFrame(moduleFixture as HierarchyView, () => "area:serving");
const ctx = { selected: null, overlays: [], areaColor: () => "#2563eb" };
const edge = (s: ReturnType<typeof styleFrame>, from: string, to: string) =>
  [...s.edges.values()].find((e) => e.source === from && e.target === to)!;

describe("styleFrame", () => {
  it("draws extracted edges straight and inferred ones curved", () => {
    const s = styleFrame(frame, ctx);
    expect(edge(s, "file:src/main.rs", "file:src/server.rs")).toMatchObject({ shape: "straight", arrow: true, color: EDGE_COLOR });
    expect(edge(s, "file:src/router.rs", "file:src/store.rs")).toMatchObject({ shape: "curved", arrow: true });
  });

  it("emphasises the selection and fades edges that do not touch it", () => {
    const base = styleFrame(frame, ctx);
    const s = styleFrame(frame, { ...ctx, selected: "file:src/main.rs" });
    const main = s.nodes.get("file:src/main.rs")!;
    expect(main).toMatchObject({ highlighted: true, forceLabel: true });
    expect(main.size).toBeGreaterThan(base.nodes.get("file:src/main.rs")!.size);
    expect(edge(s, "file:src/main.rs", "file:src/server.rs").opacity).toBe(0.8);
    expect(edge(s, "file:src/server.rs", "file:src/router.rs").opacity).toBeCloseTo(0.2);
  });

  it("applies overlays in order on top of the base style", () => {
    const hideFiles = defineOverlay({ id: "t", label: "t", description: "", node: () => ({ hidden: true }) });
    const s = styleFrame(frame, { ...ctx, overlays: [confidence, hideFiles] });
    expect(edge(s, "file:src/router.rs", "file:src/store.rs").color).toBe(CONFIDENCE_COLORS.INFERRED);
    expect(edge(s, "file:src/main.rs", "file:src/server.rs").opacity).toBe(0.35);
    expect([...s.nodes.values()].every((n) => n.hidden)).toBe(true);
  });

  it("draws curved edges straight on a dense frame and says so", () => {
    const n = CURVED_MAX + 1;
    const items = Array.from({ length: n + 1 }, (_, i) => ({ ...frame.items[0]!, key: `f${i}` }));
    const edges = Array.from({ length: n }, (_, i) => ({
      key: `e${i}`,
      source: `f${i}`,
      target: `f${i + 1}`,
      count: 1,
      confidence: "INFERRED" as const,
      relations: [{ relation: "calls", count: 1, confidence: "INFERRED" as const }],
    }));
    const s = styleFrame({ ...frame, items, edges }, ctx);
    expect(s.straightened).toBe(true);
    expect([...s.edges.values()].every((e) => e.shape === "straight" && e.arrow)).toBe(true);
    expect(styleFrame(frame, ctx).straightened).toBe(false);
  });

  it("is deterministic", () => {
    expect([...styleFrame(frame, ctx).nodes]).toEqual([...styleFrame(frame, ctx).nodes]);
  });
});

describe("overlay registry", () => {
  it("finds the overlays in overlays/ without a list", () => {
    expect(overlays.map((o) => o.id)).toContain("confidence");
  });

  it("orders by file and skips files without a unique overlay", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const a = defineOverlay({ id: "a", label: "A", description: "" });
    const found = collectOverlays({ "./overlays/z.ts": { default: a }, "./overlays/b.ts": {}, "./overlays/a.ts": { default: confidence }, "./overlays/y.ts": { default: a } });
    expect(found.map((o) => o.id)).toEqual(["confidence", "a"]);
    expect(warn).toHaveBeenCalledTimes(2);
    warn.mockRestore();
  });
});

describe("withOpacity", () => {
  it("turns a hex colour and an opacity into rgba", () => {
    expect(withOpacity("#ff8000", 0.5)).toBe("rgba(255, 128, 0, 0.500)");
    expect(withOpacity("#ff8000", 1)).toBe("#ff8000");
    expect(withOpacity("#f80", 0.5)).toBe("rgba(255, 136, 0, 0.500)");
    expect(withOpacity("red", 0.5)).toBe("red");
  });
});
