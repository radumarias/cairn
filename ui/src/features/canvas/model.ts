// The card canvas's pure model: cards from hierarchy items and areas, edges
// rolled up per direction, and the folding that keeps a screen to 60 cards.
// Nothing here touches the DOM; tests drive it directly.
import type { Schemas } from "../../api/client";
import type { Category, CrumbLevel } from "../../lib/workspace";

export type Node = Schemas["Node"];
export type Area = Schemas["Area"];
export type Link = Schemas["Link"];
export type HierarchyItem = Schemas["HierarchyItem"];
export type HierarchyView = Schemas["HierarchyView"];
export type RepoSummary = Schemas["RepoSummary"];
export type RepoEntry = Schemas["RepoEntry"];
export type Confidence = Schemas["Confidence"];
export type Complexity = Schemas["Complexity"];
export type CategoryCount = Schemas["CategoryCount"];

/** At most this many cards on one screen, `+N more` cards included. */
export const MAX_CARDS = 60;

/** One card: a repository of a system, an area, a package, a module, a file or a symbol. */
export interface Card {
  /** The hierarchy id or area id; unique on a screen. */
  id: string;
  /** The breadcrumb level a drill into this card adds. */
  level: Exclude<CrumbLevel, "system">;
  /** What the badge says: `area`, `package`, `module`, `file`, or the node kind (`function`, `struct`). */
  kind: string;
  label: string;
  /** The graph node the card stands for, if any. */
  node: string | null;
  /** The one-line summary, when one is written. */
  summary: string | null;
  /** A factual line shown when there is no summary: a path, a signature, a size. */
  detail: string | null;
  complexity: Complexity | null;
  /** The category of the card's own node, when it has one. */
  category: Category | null;
  /** Files and symbols below the card, by category; empty until counted. */
  counts: CategoryCount[];
  /** How many children the card has; 0 is a leaf. */
  children: number;
  /** For a `+N more` card: the cards it stands for. */
  folded?: Card[];
}

/** One relation inside an edge. */
export interface RelationCount {
  relation: string;
  count: number;
  confidence: Confidence;
}

/** Every link between two cards in one direction, merged. */
export interface CanvasEdge {
  id: string;
  source: string;
  target: string;
  count: number;
  /** The weakest confidence among the merged links. */
  confidence: Confidence;
  /** By relation name. */
  relations: RelationCount[];
  /** Its ends are in different repositories of a system. Set only when true. */
  crossing?: true;
  /** Every relation in it is `same_type_as`: an association, drawn without an arrow. Set only when true. */
  association?: true;
}

/** The relation that says two things have the same shape: it has no direction. */
export const SAME_TYPE = "same_type_as";

/** An item of a level as loaded: its card, and for a container what it holds. */
export interface SourceItem {
  card: Card;
  /** The children shown inside the card; absent or null draws a plain card. */
  inner?: { cards: Card[]; links: Link[] } | null;
}

/** A level as loaded, before folding. */
export interface LevelSource {
  /** The hierarchy or area id the level opens; `repo` root for the areas. */
  key: string;
  title: string;
  /** What the level lists, for the header: `areas`, `parts`, `items`, `symbols`. */
  noun: string;
  items: SourceItem[];
  links: Link[];
  /** The top of a system: its repositories as containers of their areas. The level's step is the system. */
  system?: boolean;
  /** Whether a link joins two repositories (its ends are in different ones); links of one repository are never crossing. */
  crosses?: (link: Link) => boolean;
}

/** One top-level box: a card, or a container with cards inside. */
export interface Block {
  card: Card;
  /** Cards drawn inside; empty for a plain card. */
  inner: Card[];
  innerEdges: CanvasEdge[];
  /** How many children the container has in all, shown or not. */
  innerTotal: number;
}

/** A level ready to lay out. */
export interface Level {
  key: string;
  title: string;
  noun: string;
  blocks: Block[];
  edges: CanvasEdge[];
  /** Top-level items in the level, before folding. */
  total: number;
  /** Cards on screen, `+N more` cards and container contents included. */
  cards: number;
  /** Whether anything is folded into a `+N more` card. */
  folded: boolean;
}

export interface FoldOptions {
  /** Cards per screen; `MAX_CARDS` when not given. */
  budget?: number;
  /** Levels and containers (by key or card id) the reader unfolded: everything in them is shown. */
  expanded?: ReadonlySet<string>;
  /** Categories filtered out. */
  hidden?: readonly Category[];
}

const STRENGTH: Record<Confidence, number> = { AMBIGUOUS: 0, INFERRED: 1, EXTRACTED: 2 };

export function weakest(a: Confidence, b: Confidence): Confidence {
  return STRENGTH[a] <= STRENGTH[b] ? a : b;
}

/** The id of the `+N more` card of a level or container. */
export function moreId(owner: string): string {
  return `more:${owner}`;
}

export function isMore(card: Pick<Card, "id" | "folded">): boolean {
  return card.folded !== undefined;
}

/**
 * Merge links into one edge per direction. `alias` maps an id to the card that
 * stands for it (a folded item to its `+N more` card); links that leave or reach
 * an id with no card, and links from a card to itself, are dropped.
 */
export function rollUp(links: readonly Link[], alias: (id: string) => string | null, crosses?: (link: Link) => boolean): CanvasEdge[] {
  const byPair = new Map<string, CanvasEdge>();
  for (const l of links) {
    const source = alias(l.source);
    const target = alias(l.target);
    if (source === null || target === null || source === target) continue;
    const id = `e:${source}>${target}`;
    let e = byPair.get(id);
    if (!e) {
      e = { id, source, target, count: 0, confidence: l.confidence, relations: [] };
      byPair.set(id, e);
    }
    if (crosses?.(l)) e.crossing = true;
    e.count += l.count;
    e.confidence = weakest(e.confidence, l.confidence);
    const r = e.relations.find((x) => x.relation === l.relation);
    if (r) {
      r.count += l.count;
      r.confidence = weakest(r.confidence, l.confidence);
    } else e.relations.push({ relation: l.relation, count: l.count, confidence: l.confidence });
  }
  const edges = [...byPair.values()];
  for (const e of edges) {
    e.relations.sort((a, b) => b.count - a.count || a.relation.localeCompare(b.relation));
    if (e.relations.every((r) => r.relation === SAME_TYPE)) e.association = true;
  }
  return edges;
}

/** Edges at each id among `ids`, counting every link, for ranking. */
export function degrees(ids: readonly string[], links: readonly Link[]): Map<string, number> {
  const d = new Map(ids.map((id) => [id, 0]));
  for (const l of links) {
    if (l.source === l.target) continue;
    if (d.has(l.source) && d.has(l.target)) {
      d.set(l.source, d.get(l.source)! + l.count);
      d.set(l.target, d.get(l.target)! + l.count);
    }
  }
  return d;
}

/**
 * The `keep` most connected of `ids` (ties: display order), returned in display order.
 * Deterministic: the same ids and links always keep the same ones.
 */
export function keepMostConnected(ids: readonly string[], links: readonly Link[], keep: number): string[] {
  if (ids.length <= keep) return [...ids];
  const d = degrees(ids, links);
  const chosen = new Set(
    ids
      .map((id, i) => ({ id, i, d: d.get(id) ?? 0 }))
      .sort((a, b) => b.d - a.d || a.i - b.i)
      .slice(0, Math.max(0, keep))
      .map((x) => x.id),
  );
  return ids.filter((id) => chosen.has(id));
}

/** Whether a card is filtered out: all it holds is in hidden categories. */
export function isHidden(card: Card, hidden: readonly Category[]): boolean {
  if (!hidden.length) return false;
  if (card.counts.length) return card.counts.every((c) => hidden.includes(c.category));
  return card.category !== null && hidden.includes(card.category);
}

function moreCard(owner: string, folded: Card[]): Card {
  return {
    id: moreId(owner),
    level: "module",
    kind: "more",
    label: `+${folded.length} more`,
    node: null,
    summary: null,
    detail: null,
    complexity: null,
    category: null,
    counts: [],
    children: 0,
    folded,
  };
}

/**
 * Fold a level to the card budget. The most connected top-level items are kept,
 * the rest fold into a `+N more` card; the cards left over are shared out among
 * the containers in display order (two to start, then one per round), and each container folds what
 * does not fit into its own `+N more`. A container left with fewer than two
 * cards is drawn as a plain card.
 */
export function foldLevel(src: LevelSource, opts: FoldOptions = {}): Level {
  const budget = Math.max(2, opts.budget ?? MAX_CARDS);
  const expanded = opts.expanded ?? new Set<string>();
  const hidden = opts.hidden ?? [];

  const items = src.items.filter((it) => !isHidden(it.card, hidden));
  const ids = items.map((it) => it.card.id);
  const open = expanded.has(src.key);
  const keptIds = open || ids.length <= budget ? ids : keepMostConnected(ids, src.links, budget - 1);
  const kept = new Set(keptIds);
  const foldedTop = items.filter((it) => !kept.has(it.card.id)).map((it) => it.card);
  const top = items.filter((it) => kept.has(it.card.id));

  // Inner cards, after the filter, for each kept container.
  const innerOf = new Map<string, { cards: Card[]; links: Link[] }>();
  for (const it of top) {
    if (!it.inner) continue;
    const cards = it.inner.cards.filter((c) => !isHidden(c, hidden));
    if (cards.length >= 2) innerOf.set(it.card.id, { cards, links: it.inner.links });
  }

  // Share out what is left of the budget, one card per container per round.
  let left = budget - top.length - (foldedTop.length ? 1 : 0);
  const alloc = new Map<string, number>();
  const containers = top.filter((it) => innerOf.has(it.card.id)).map((it) => it.card.id);
  for (const id of containers) {
    // An unfolded container shows everything and takes nothing from the others.
    if (expanded.has(id)) alloc.set(id, innerOf.get(id)!.cards.length);
    else alloc.set(id, 0);
  }
  const wanting = containers.filter((id) => !expanded.has(id));
  for (let progress = true; left > 0 && progress; ) {
    progress = false;
    for (const id of wanting) {
      if (left <= 0) break;
      const n = alloc.get(id)!;
      // A container needs two cards to be drawn as one, so its first share is two.
      const step = n === 0 ? 2 : 1;
      if (n < innerOf.get(id)!.cards.length && left >= step) {
        alloc.set(id, n + step);
        left -= step;
        progress = true;
      }
    }
  }

  const blocks: Block[] = [];
  let cards = 0;
  const alias = new Map<string, string>();
  for (const it of top) {
    alias.set(it.card.id, it.card.id);
    const inner = innerOf.get(it.card.id);
    const n = alloc.get(it.card.id) ?? 0;
    if (!inner || n < 2) {
      blocks.push({ card: it.card, inner: [], innerEdges: [], innerTotal: it.card.children });
      cards += 1;
      continue;
    }
    const all = inner.cards;
    let shown: Card[];
    let foldedInner: Card[] = [];
    if (n >= all.length) shown = all;
    else {
      // One of the allotted cards becomes the `+N more` card.
      const keep = new Set(keepMostConnected(all.map((c) => c.id), inner.links, n - 1));
      shown = all.filter((c) => keep.has(c.id));
      foldedInner = all.filter((c) => !keep.has(c.id));
    }
    const innerAlias = new Map(shown.map((c) => [c.id, c.id]));
    const withMore = [...shown];
    if (foldedInner.length) {
      const more = moreCard(it.card.id, foldedInner);
      for (const c of foldedInner) innerAlias.set(c.id, more.id);
      withMore.push(more);
    }
    blocks.push({
      card: it.card,
      inner: withMore,
      innerEdges: rollUp(inner.links, (id) => innerAlias.get(id) ?? null),
      innerTotal: all.length,
    });
    cards += withMore.length;
  }
  if (foldedTop.length) {
    const more = moreCard(src.key, foldedTop);
    for (const c of foldedTop) alias.set(c.id, more.id);
    blocks.push({ card: more, inner: [], innerEdges: [], innerTotal: 0 });
    cards += 1;
  }

  return {
    key: src.key,
    title: src.title,
    noun: src.noun,
    blocks,
    edges: rollUp(src.links, (id) => alias.get(id) ?? null, src.crosses),
    total: items.length,
    cards,
    folded: foldedTop.length > 0 || blocks.some((b) => b.inner.some(isMore)),
  };
}

const CATEGORY_ORDER: readonly Category[] = ["code", "config", "docs", "infra", "data", "test"];

/** Sum category counts, in the contract's category order. */
export function sumCounts(lists: readonly (readonly CategoryCount[])[]): CategoryCount[] {
  const by = new Map<Category, CategoryCount>();
  for (const list of lists) {
    for (const c of list) {
      const t = by.get(c.category) ?? { category: c.category, files: 0, symbols: 0 };
      t.files += c.files;
      t.symbols += c.symbols;
      by.set(c.category, t);
    }
  }
  return CATEGORY_ORDER.flatMap((c) => (by.has(c) ? [by.get(c)!] : []));
}

function firstLine(text: string | null | undefined): string | null {
  const line = text?.split("\n").find((l) => l.trim())?.trim();
  return line || null;
}

/** `1 step`, `2 steps`, `1,000 steps`. */
export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n.toLocaleString("en")} ${n === 1 ? one : many}`;
}

/** The card for a hierarchy item; `node` is the node it stands for, when the response named it. */
export function itemCard(item: HierarchyItem, node?: Node | null): Card {
  // A repository inside a system (and the system itself) has no card level of its own yet: it reads as a package.
  const level = item.level === "repo" || item.level === "system" ? "package" : item.level;
  const kids = item.children.length;
  let detail: string | null;
  if (level === "symbol") {
    detail = node?.signature?.replace(/\s+/g, " ").trim() || (node?.span ? `line ${node.span.start}` : null);
  } else if (level === "file") {
    detail = node?.file ?? null;
  } else {
    detail = kids ? plural(kids, "item") : null;
  }
  return {
    id: item.id,
    level,
    // The engine says "unknown" for what it could not classify (a Svelte script's bindings): "symbol" says as much.
    kind: level === "symbol" ? (node?.kind && node.kind !== "unknown" ? node.kind : "symbol") : level,
    label: item.label,
    node: item.node,
    // The doc comment's first line stands in until a summary is written.
    summary: node?.summary?.text ?? firstLine(node?.doc),
    detail,
    complexity: node?.complexity ?? null,
    category: node ? (node.category as Category) : null,
    counts: item.counts ?? [],
    children: kids,
  };
}

/**
 * The card for a repository of a system: its README's opening for the summary, its
 * areas as the children. `item` is its hierarchy item (counts); `areas` how many areas it has.
 */
export function repoCard(item: HierarchyItem, readme: string | null, areas: number): Card {
  return {
    id: item.id,
    level: "repo",
    kind: "repository",
    label: item.label,
    node: null,
    summary: firstLine(readme),
    detail: areas ? plural(areas, "area") : null,
    complexity: null,
    category: null,
    counts: item.counts ?? [],
    children: areas,
  };
}

/** The card for an area; `members` are its members' items when known, for the counts. */
export function areaCard(area: Area, members: readonly HierarchyItem[] = []): Card {
  return {
    id: area.id,
    level: "area",
    kind: "area",
    label: area.name,
    node: null,
    summary: area.summary?.text ?? null,
    detail: `${plural(area.size, "node")} in ${plural(area.members.length, "part")}`,
    complexity: area.complexity ?? null,
    category: null,
    counts: sumCounts(members.map((m) => m.counts ?? [])),
    children: area.members.length,
  };
}

/**
 * A card's counts by category, for its footer: files for a module or an area,
 * symbols for a file or a symbol. Empty until the hierarchy is counted.
 */
export function countLine(card: Card): { category: Category; text: string }[] {
  const symbols = card.level === "file" || card.level === "symbol";
  return card.counts
    .map((c) => ({ category: c.category as Category, n: symbols ? c.symbols : c.files }))
    .filter((c) => c.n > 0)
    .map((c) => ({ category: c.category, text: `${c.n.toLocaleString("en")} ${c.category}` }));
}

/** The relations of an edge as one short label: `calls 3 · imports_from 12`. */
export function edgeLabel(e: CanvasEdge, max = 2): string {
  const parts = e.relations.slice(0, max).map((r) => (r.count > 1 ? `${r.relation} ${r.count}` : r.relation));
  const rest = e.relations.length - max;
  return rest > 0 ? `${parts.join(" · ")} · +${rest}` : parts.join(" · ");
}

/** Cards and their neighbours by edge, for hover highlighting. */
export function neighbours(edges: readonly CanvasEdge[]): Map<string, Set<string>> {
  const m = new Map<string, Set<string>>();
  const add = (a: string, b: string) => {
    let s = m.get(a);
    if (!s) m.set(a, (s = new Set()));
    s.add(b);
  };
  for (const e of edges) {
    add(e.source, e.target);
    add(e.target, e.source);
  }
  return m;
}
