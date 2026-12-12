import { describe, expect, it } from "vitest";
import { cardMark, crossesRepos, edgeMark, hopLines, makeRoute, type Trace } from "./marks";

const node = (id: string) => ({ id, label: id }) as Trace["nodes"][number];
const edge = (source: string, target: string, confidence: "EXTRACTED" | "INFERRED" = "EXTRACTED") =>
  ({ source, target, relation: "calls", confidence, score: null }) as Trace["edges"][number];

// a -> b -> c, the second hop the weakest.
const trace: Trace = { nodes: [node("a"), node("b"), node("c")], edges: [edge("a", "b"), edge("c", "b", "INFERRED")], weakest: 1 };
const route = makeRoute(
  trace,
  [new Set(["file:a", "area:1"]), new Set(["file:b", "area:1"]), new Set(["file:c", "area:2"])],
  ["file:a", "file:b", "file:c"],
);

describe("route marks", () => {
  it("badges the ends and the hops between, and fades the rest", () => {
    expect(cardMark(route, { id: "file:a" })).toEqual({ tone: "accent", badge: "from" });
    expect(cardMark(route, { id: "file:b" })).toEqual({ tone: "accent", badge: "hop 1" });
    // The hop at the end of the weakest link is amber.
    expect(cardMark(route, { id: "file:c" })).toEqual({ tone: "warn", badge: "to" });
    expect(cardMark(route, { id: "file:z" })).toEqual({ dim: true });
    expect(cardMark(route, { id: "more:x", folded: [] })).toEqual({ dim: true });
  });

  it("lights a container the route runs through, without a badge", () => {
    expect(cardMark(route, { id: "area:1" })).toEqual({ tone: "accent" });
  });

  it("marks the edge of each hop, either way round, and the weakest in amber", () => {
    expect(edgeMark(route, { source: "file:a", target: "file:b" })).toEqual({ tone: "accent" });
    expect(edgeMark(route, { source: "file:b", target: "file:c" })).toEqual({ tone: "warn" });
    expect(edgeMark(route, { source: "file:c", target: "file:b" })).toEqual({ tone: "warn" });
    expect(edgeMark(route, { source: "file:a", target: "file:c" })).toEqual({ dim: true });
    // Between areas: the route crosses from area 1 to area 2.
    expect(edgeMark(route, { source: "area:1", target: "area:2" })).toEqual({ tone: "warn" });
  });

  it("joins the hops either side of one the hierarchy does not hold", () => {
    // a -> external -> c, the first hop the weakest.
    const t: Trace = { nodes: [node("a"), node("x"), node("c")], edges: [edge("a", "x", "INFERRED"), edge("x", "c")], weakest: 0 };
    const r = makeRoute(t, [new Set(["file:a"]), new Set(), new Set(["file:c"])], ["file:a", null, "file:c"]);
    expect(edgeMark(r, { source: "file:a", target: "file:c" })).toEqual({ tone: "warn" });
    expect(cardMark(r, { id: "file:c" })).toEqual({ tone: "warn", badge: "to" });
  });

  it("describes each hop with its direction", () => {
    const lines = hopLines(trace);
    expect(lines.map((l) => [l.from.id, l.to.id, l.forward, l.weakest])).toEqual([
      ["a", "b", true, false],
      ["b", "c", false, true],
    ]);
  });
});

describe("crossesRepos", () => {
  const repos = [
    { name: "cli", item: "repo:cli", readme: null, areas: [], entry_points: [] },
    { name: "core", item: "repo:core", readme: null, areas: [], entry_points: [] },
  ];
  it("is true when the ends lie in different repositories", () => {
    expect(crossesRepos(repos, { file: "cli/src/main.rs" }, { file: "core/src/lib.rs" })).toBe(true);
  });
  it("is false inside one repository, outside a system and for an external end", () => {
    expect(crossesRepos(repos, { file: "cli/a.rs" }, { file: "cli/b.rs" })).toBe(false);
    expect(crossesRepos([], { file: "src/a.rs" }, { file: "src/b.rs" })).toBe(false);
    expect(crossesRepos(repos, { file: "cli/a.rs" }, { file: null })).toBe(false);
  });
});
