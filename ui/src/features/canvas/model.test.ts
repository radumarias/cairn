import { describe, expect, it } from "vitest";
import {
  MAX_CARDS,
  areaCard,
  edgeLabel,
  foldLevel,
  isHidden,
  isMore,
  itemCard,
  keepMostConnected,
  moreId,
  repoCard,
  rollUp,
  sumCounts,
  type Card,
  type HierarchyItem,
  type LevelSource,
  type Link,
  type Node,
} from "./model";

function card(id: string, over: Partial<Card> = {}): Card {
  return {
    id,
    level: "file",
    kind: "file",
    label: id,
    node: id,
    summary: null,
    detail: null,
    complexity: null,
    category: "code",
    counts: [],
    children: 0,
    ...over,
  };
}

function link(source: string, target: string, count = 1, relation = "calls", confidence: Link["confidence"] = "EXTRACTED"): Link {
  return { source, target, relation, count, confidence };
}

function source(n: number, links: Link[] = [], inner?: (i: number) => LevelSource["items"][number]["inner"]): LevelSource {
  return {
    key: "mod:src",
    title: "src",
    noun: "items",
    items: Array.from({ length: n }, (_, i) => ({ card: card(`c${i}`), inner: inner?.(i) ?? null })),
    links,
  };
}

const cardsOnScreen = (lv: ReturnType<typeof foldLevel>) => lv.blocks.reduce((n, b) => n + (b.inner.length || 1), 0);

describe("rollUp", () => {
  it("merges links per direction, keeps the weakest confidence and counts by relation", () => {
    const edges = rollUp(
      [link("a", "b", 2, "calls"), link("a", "b", 3, "imports_from", "INFERRED"), link("b", "a", 1), link("a", "a", 9), link("a", "x", 1)],
      (id) => (id === "x" ? null : id),
    );
    expect(edges).toHaveLength(2);
    const ab = edges.find((e) => e.source === "a")!;
    expect(ab.count).toBe(5);
    expect(ab.confidence).toBe("INFERRED");
    expect(ab.relations.map((r) => [r.relation, r.count])).toEqual([
      ["imports_from", 3],
      ["calls", 2],
    ]);
    expect(edgeLabel(ab)).toBe("imports_from 3 · calls 2");
  });

  it("marks an edge that crosses repositories, and one that is only same_type_as", () => {
    const repo = (id: string) => (id.startsWith("x") ? "x" : "y");
    const crosses = (l: Link) => repo(l.source) !== repo(l.target);
    const edges = rollUp([link("x1", "y1"), link("x1", "x2"), link("x1", "y2", 1, "same_type_as")], (id) => id, crosses);
    expect(edges.find((e) => e.target === "y1")).toMatchObject({ crossing: true });
    expect(edges.find((e) => e.target === "y1")!.association).toBeUndefined();
    expect(edges.find((e) => e.target === "x2")!.crossing).toBeUndefined();
    expect(edges.find((e) => e.target === "y2")).toMatchObject({ crossing: true, association: true });
    // The mark is only set where the level asks for it.
    expect(rollUp([link("x1", "y1")], (id) => id)[0]!.crossing).toBeUndefined();
  });

  it("routes links to an alias, and drops what the alias makes a loop", () => {
    const edges = rollUp([link("a", "b"), link("a", "c"), link("b", "c")], (id) => (id === "a" ? "a" : "more"));
    expect(edges.map((e) => [e.source, e.target, e.count])).toEqual([["a", "more", 2]]);
  });
});

describe("keepMostConnected", () => {
  it("keeps the most connected, ties in display order, and returns them in display order", () => {
    const ids = ["a", "b", "c", "d"];
    expect(keepMostConnected(ids, [link("d", "c", 5), link("b", "c")], 2)).toEqual(["c", "d"]);
    expect(keepMostConnected(ids, [], 2)).toEqual(["a", "b"]);
    expect(keepMostConnected(ids, [], 9)).toEqual(ids);
  });
});

describe("foldLevel", () => {
  it("keeps a small level whole", () => {
    const lv = foldLevel(source(5, [link("c0", "c1")]));
    expect(lv.blocks).toHaveLength(5);
    expect(lv.folded).toBe(false);
    expect(lv.edges).toHaveLength(1);
    expect(lv.total).toBe(5);
  });

  it(`shows at most ${MAX_CARDS} cards: the most connected, the rest in one +N more card`, () => {
    const links = [link("c70", "c71", 4), link("c0", "c70")];
    const lv = foldLevel(source(100, links));
    expect(lv.cards).toBe(MAX_CARDS);
    expect(cardsOnScreen(lv)).toBe(MAX_CARDS);
    const more = lv.blocks.at(-1)!.card;
    expect(isMore(more)).toBe(true);
    expect(more.id).toBe(moreId("mod:src"));
    expect(more.label).toBe(`+${100 - (MAX_CARDS - 1)} more`);
    const kept = lv.blocks.map((b) => b.card.id);
    expect(kept).toContain("c70");
    expect(kept).toContain("c71");
    // A link to a folded card now reaches the +N more card.
    const pairs = Array.from({ length: 30 }, (_, i) => link(`c${2 * i + 1}`, `c${2 * i + 2}`, 2));
    const folded = foldLevel(source(100, [...pairs, link("c1", "c99")]));
    expect(folded.edges.find((e) => e.source === "c1" && e.target !== "c2")).toMatchObject({ target: moreId("mod:src") });
  });

  it("unfolds a level the reader opened", () => {
    const lv = foldLevel(source(100), { expanded: new Set(["mod:src"]) });
    expect(lv.blocks).toHaveLength(100);
    expect(lv.folded).toBe(false);
  });

  it("shares the cards left among containers and folds each into its own +N more", () => {
    const inner = (i: number) => ({
      cards: Array.from({ length: 30 }, (_, k) => card(`c${i}/k${k}`)),
      links: [link(`c${i}/k29`, `c${i}/k28`)],
    });
    const lv = foldLevel(source(3, [], inner));
    expect(cardsOnScreen(lv)).toBeLessThanOrEqual(MAX_CARDS);
    expect(lv.cards).toBe(cardsOnScreen(lv));
    for (const b of lv.blocks) {
      expect(b.inner.length).toBe(Math.floor((MAX_CARDS - 3) / 3));
      expect(isMore(b.inner.at(-1)!)).toBe(true);
      // The connected pair is kept.
      expect(b.inner.map((c) => c.id)).toContain(`${b.card.id}/k29`);
      expect(b.innerEdges).toHaveLength(1);
      expect(b.innerTotal).toBe(30);
    }
    // An unfolded container shows everything.
    const open = foldLevel(source(3, [], inner), { expanded: new Set(["c1"]) });
    expect(open.blocks[1]!.inner).toHaveLength(30);
  });

  it("gives a container its first two cards together, so none is spent on a plain card", () => {
    const inner = (i: number) => ({ cards: Array.from({ length: 5 }, (_, k) => card(`c${i}/k${k}`)), links: [] });
    // Three items and four cards left: two containers drawn, not one and two wasted singles.
    const lv = foldLevel(source(3, [], inner), { budget: 7 });
    expect(lv.blocks.map((b) => b.inner.length)).toEqual([2, 2, 0]);
  });

  it("draws a container with fewer than two cards as a plain card", () => {
    const lv = foldLevel(source(1, [], () => ({ cards: [card("only")], links: [] })));
    expect(lv.blocks[0]!.inner).toEqual([]);
  });

  it("leaves out hidden categories", () => {
    const src = source(2);
    src.items[1]!.card.category = "test";
    src.items.push({ card: card("mixed", { category: null, counts: [{ category: "test", files: 2, symbols: 3 }, { category: "code", files: 1, symbols: 1 }] }) });
    const lv = foldLevel(src, { hidden: ["test"] });
    expect(lv.blocks.map((b) => b.card.id)).toEqual(["c0", "mixed"]);
    expect(isHidden(card("t", { category: null, counts: [{ category: "test", files: 1, symbols: 0 }] }), ["test"])).toBe(true);
    expect(isHidden(card("t"), [])).toBe(false);
  });

  it("is the same for the same input", () => {
    const links = Array.from({ length: 80 }, (_, i) => link(`c${(i * 7) % 90}`, `c${(i * 13) % 90}`, (i % 4) + 1));
    expect(JSON.stringify(foldLevel(source(90, links)))).toBe(JSON.stringify(foldLevel(source(90, links))));
  });
});

describe("cards", () => {
  const item = (over: Partial<HierarchyItem> = {}): HierarchyItem => ({
    id: "sym:a",
    level: "symbol",
    label: "create()",
    parent: "file:a.rs",
    children: [],
    node: "a_create",
    counts: [],
    ...over,
  });
  const node = (over: Partial<Node> = {}): Node => ({
    id: "a_create",
    label: "create()",
    kind: "method",
    file: "src/a.rs",
    span: { start: 3, end: 9 },
    signature: "pub fn create(\n    &self,\n) -> Note",
    doc: "Makes a note.\n\nMore text.",
    community: 0,
    content_hash: null,
    category: "code",
    complexity: "moderate",
    summary: null,
    ...over,
  });

  it("names a symbol by its node kind, with the summary, else the doc's first line, and the signature", () => {
    const c = itemCard(item(), node());
    expect(c).toMatchObject({ kind: "method", level: "symbol", summary: "Makes a note.", complexity: "moderate", category: "code" });
    expect(c.detail).toBe("pub fn create( &self, ) -> Note");
    expect(itemCard(item(), node({ summary: { text: "Creates a note.", source: "agent" } })).summary).toBe("Creates a note.");
    expect(itemCard(item(), node({ doc: null, signature: null })).detail).toBe("line 3");
    expect(itemCard(item(), null)).toMatchObject({ kind: "symbol", summary: null, complexity: null, category: null });
    expect(itemCard(item(), node({ kind: "unknown" })).kind).toBe("symbol");
  });

  it("gives a file its path and a module its size", () => {
    expect(itemCard(item({ id: "file:a.rs", level: "file", children: ["x"] }), node({ kind: "file", file: "src/a.rs" })).detail).toBe("src/a.rs");
    expect(itemCard(item({ id: "mod:src", level: "module", children: ["a", "b"], node: null }), null)).toMatchObject({ kind: "module", detail: "2 items", children: 2 });
    expect(itemCard(item({ id: "pkg", level: "repo", node: null }), null).level).toBe("package");
    // A repository of a system has its own card (`repoCard`); the generic item card still reads it as a package.
    expect(itemCard(item({ id: "system", level: "system", node: null }), null).level).toBe("package");
  });

  it("sums an area's counts over its members, in category order", () => {
    const members = [
      item({ counts: [{ category: "test", files: 1, symbols: 2 }] }),
      item({ counts: [{ category: "code", files: 3, symbols: 9 }, { category: "test", files: 1, symbols: 1 }] }),
    ];
    const a = areaCard({ id: "area:x", name: "x", members: ["a", "b"], size: 1200, cohesion: 0.5, hubs: [], summary: null, complexity: "complex" }, members);
    expect(a.counts).toEqual([
      { category: "code", files: 3, symbols: 9 },
      { category: "test", files: 2, symbols: 3 },
    ]);
    expect(a).toMatchObject({ kind: "area", level: "area", detail: "1,200 nodes in 2 parts", complexity: "complex" });
    expect(sumCounts([])).toEqual([]);
  });
});

describe("repoCard", () => {
  it("is a repository card: README opening as the summary, its areas as the children", () => {
    const it: HierarchyItem = { id: "repo:core", level: "repo", label: "core", parent: "system", children: ["pkg:core"], node: null, counts: [{ category: "code", files: 3, symbols: 12 }] };
    expect(repoCard(it, "\n\nnotes-core is the core.\nMore.", 3)).toMatchObject({
      id: "repo:core",
      level: "repo",
      kind: "repository",
      summary: "notes-core is the core.",
      detail: "3 areas",
      children: 3,
    });
    expect(repoCard(it, null, 1)).toMatchObject({ summary: null, detail: "1 area" });
  });
});
