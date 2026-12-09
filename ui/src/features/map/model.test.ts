import { describe, expect, it } from "vitest";
import repoFixture from "../../../../fixtures/api/getRepo.json";
import moduleFixture from "../../../../fixtures/api/getHierarchy.module.json";
import {
  aggregate,
  CIRCLE_MAX,
  foldAreas,
  hierarchyFrame,
  layout,
  MAX_AREAS,
  OTHER_AREAS,
  relationCounts,
  rootFrame,
  sizes,
  type Area,
  type HierarchyView,
  type Link,
  type MapItem,
  type RepoSummary,
} from "./model";
import { synthetic } from "./testing/synthetic";

const repo = repoFixture as RepoSummary;

const area = (i: number, size: number): Area => ({
  id: `area:${i}`,
  name: `a${i}`,
  members: [`mod:${i}`],
  size,
  cohesion: 0.5,
  hubs: [],
  summary: null,
  complexity: null,
});
const item = (key: string): MapItem => ({ key, label: key, kind: "file", detail: "file", node: null, openable: false, weight: 1, area: null });

describe("aggregate", () => {
  it("merges relations of one directed pair and keeps the weakest confidence", () => {
    const links: Link[] = [
      { source: "a", target: "b", relation: "calls", count: 2, confidence: "INFERRED" },
      { source: "a", target: "b", relation: "imports_from", count: 1, confidence: "EXTRACTED" },
      { source: "b", target: "a", relation: "calls", count: 1, confidence: "EXTRACTED" },
      { source: "a", target: "a", relation: "calls", count: 5, confidence: "EXTRACTED" },
      { source: "a", target: "z", relation: "calls", count: 5, confidence: "EXTRACTED" },
    ];
    const edges = aggregate(links, new Set(["a", "b"]));
    expect(edges).toHaveLength(2);
    const ab = edges.find((e) => e.source === "a")!;
    expect(ab.count).toBe(3);
    expect(ab.confidence).toBe("INFERRED");
    expect(ab.relations.map((r) => r.relation)).toEqual(["calls", "imports_from"]);
  });

  it("rolls the fixture's area links into one edge", () => {
    const f = rootFrame(repo);
    expect(f.edges).toHaveLength(1);
    expect(f.edges[0]).toMatchObject({ source: "area:serving", target: "area:storage", count: 4, confidence: "INFERRED" });
  });
});

describe("relationCounts", () => {
  it("splits counts by relation into out and in", () => {
    const f = hierarchyFrame(moduleFixture as HierarchyView, () => null);
    expect(relationCounts("file:src/router.rs", f.edges)).toEqual([
      { relation: "calls", out: 2, in: 1 },
      { relation: "imports_from", out: 1, in: 1 },
    ]);
  });
});

describe("foldAreas", () => {
  it("keeps nine areas or fewer untouched", () => {
    const r = { areas: Array.from({ length: 9 }, (_, i) => area(i, i)), area_links: [] };
    expect(foldAreas(r).areas).toHaveLength(9);
  });

  it("folds the smallest areas past nine into one node and re-points links", () => {
    const areas = Array.from({ length: 12 }, (_, i) => area(i, 100 - i));
    const f = foldAreas({
      areas,
      area_links: [{ source: "area:0", target: "area:11", relation: "calls", count: 1, confidence: "EXTRACTED" }],
    });
    expect(f.areas).toHaveLength(MAX_AREAS);
    expect(f.areas.at(-1)!.id).toBe(OTHER_AREAS);
    expect(f.areas.at(-1)!.members).toEqual(["mod:8", "mod:9", "mod:10", "mod:11"]);
    expect(f.shownAs.get("area:11")).toBe(OTHER_AREAS);
    expect(f.links[0]!.target).toBe(OTHER_AREAS);
  });

  it("keeps display order among the kept areas", () => {
    const areas = [area(0, 1), ...Array.from({ length: 10 }, (_, i) => area(i + 1, 50))];
    const ids = foldAreas({ areas, area_links: [] }).areas.map((a) => a.id);
    expect(ids).toEqual(["area:1", "area:2", "area:3", "area:4", "area:5", "area:6", "area:7", "area:8", OTHER_AREAS]);
  });
});

describe("top level on a graph of about 1,600 nodes", () => {
  it("shows at most nine areas", () => {
    const s = synthetic();
    expect(s.nodeCount).toBeGreaterThan(1500);
    expect(s.nodeCount).toBeLessThan(1700);
    expect(s.repo.areas.length).toBeGreaterThan(MAX_AREAS);
    const f = rootFrame(s.repo);
    expect(f.level).toBe(0);
    expect(f.items.length).toBeLessThanOrEqual(MAX_AREAS);
    expect(f.items.every((i) => i.kind === "area")).toBe(true);
  });
});

describe("layout", () => {
  it("is deterministic", () => {
    const items = Array.from({ length: 40 }, (_, i) => item(`n${i}`));
    const edges = aggregate([{ source: "n3", target: "n7", relation: "calls", count: 4, confidence: "EXTRACTED" }], new Set(items.map((i) => i.key)));
    expect([...layout(items, edges)]).toEqual([...layout(items, edges)]);
  });

  it("puts a small frame on a circle starting at the top", () => {
    const pos = layout([item("a"), item("b"), item("c"), item("d")], []);
    expect(pos.get("a")).toEqual({ x: 0, y: 1 });
    for (const p of pos.values()) expect(Math.hypot(p.x, p.y)).toBeCloseTo(1);
  });

  it("puts a large frame on a spiral with the most connected item in the middle", () => {
    const items = Array.from({ length: CIRCLE_MAX + 8 }, (_, i) => item(`n${i}`));
    const edges = aggregate([{ source: "n9", target: "n4", relation: "calls", count: 9, confidence: "EXTRACTED" }], new Set(items.map((i) => i.key)));
    const pos = layout(items, edges);
    const r = (k: string) => Math.hypot(pos.get(k)!.x, pos.get(k)!.y);
    const others = items.filter((i) => i.key !== "n9" && i.key !== "n4").map((i) => r(i.key));
    expect(r("n9")).toBeLessThan(Math.min(...others));
    expect(new Set([...pos.values()].map((p) => `${p.x},${p.y}`)).size).toBe(items.length);
  });

  it("sizes areas by the square root of their node count", () => {
    const f = rootFrame(repo);
    const s = sizes(f.items);
    expect(s.get("area:serving")!).toBeGreaterThan(s.get("area:storage")!);
    expect(s.get("area:serving")).toBe(30);
  });

  it("shrinks nodes on a dense frame", () => {
    const few = sizes(Array.from({ length: 10 }, (_, i) => item(`n${i}`)));
    const many = sizes(Array.from({ length: 400 }, (_, i) => item(`n${i}`)));
    expect(many.get("n0")!).toBeLessThan(few.get("n0")! / 2);
  });
});
