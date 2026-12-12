// The map's pure model: frames, edge aggregation and the deterministic layout.
// Nothing here touches the DOM or the renderer, so it is tested in isolation.
import type { Schemas } from "../../api/client";
import { SAME_TYPE } from "../../lib/workspace/repos";

export type Confidence = Schemas["Confidence"];
export type Area = Schemas["Area"];
export type Link = Schemas["Link"];
export type HierarchyItem = Schemas["HierarchyItem"];
export type HierarchyView = Schemas["HierarchyView"];
export type RepoSummary = Schemas["RepoSummary"];

/** The four semantic levels, named after what a frame draws. */
export const LEVELS = ["Areas", "Modules", "Files", "Symbols"] as const;
export type Level = 0 | 1 | 2 | 3;

/** The top level never draws more areas than this. */
export const MAX_AREAS = 9;
/** The id of the node that stands for the areas folded away past `MAX_AREAS`. */
export const OTHER_AREAS = "map:other-areas";

/** One item drawn on the map: an area or a hierarchy item. */
export interface MapItem {
  /** Area id or hierarchy id; unique within a frame. */
  key: string;
  label: string;
  /** `area` or the hierarchy level (`package`, `module`, `file`, `symbol`). */
  kind: string;
  /** What to call the item: the node kind (`function`, `struct`) when known, else `kind`. */
  detail: string;
  /** The graph node the item stands for, if any. */
  node: string | null;
  /** Whether the item has children to open. */
  openable: boolean;
  /** What the node size follows: an area's node count or a container's child count. */
  weight: number;
  /** The area the item belongs to (for its colour), if any. */
  area: string | null;
  /** In a system, the repository the item lies in and its place among the repositories; absent otherwise. */
  repo?: { name: string; index: number };
}

/** One relation inside a drawn edge. */
export interface RelationCount {
  relation: string;
  count: number;
  confidence: Confidence;
}

/** One drawn edge: every link between two items in one direction, merged. */
export interface MapEdge {
  key: string;
  source: string;
  target: string;
  count: number;
  /** The weakest confidence among the merged links. */
  confidence: Confidence;
  relations: RelationCount[];
  /** The edge joins two repositories. Set only when true. */
  crossing?: true;
  /** Every relation in it is `same_type_as`: drawn without an arrow. Set only when true. */
  association?: true;
}

/** One container opened on the map. `id` null is the top level (the areas). */
export interface Frame {
  id: string | null;
  level: Level;
  title: string;
  items: MapItem[];
  edges: MapEdge[];
}

const STRENGTH: Record<Confidence, number> = { AMBIGUOUS: 0, INFERRED: 1, EXTRACTED: 2 };

export function weakest(a: Confidence, b: Confidence): Confidence {
  return STRENGTH[a] <= STRENGTH[b] ? a : b;
}

/**
 * Merge rolled-up links into one edge per directed pair. Links that leave or
 * reach an item outside `keys`, and links from an item to itself, are dropped.
 */
export function aggregate(links: readonly Link[], keys: ReadonlySet<string>): MapEdge[] {
  const byPair = new Map<string, MapEdge>();
  for (const l of links) {
    if (l.source === l.target || !keys.has(l.source) || !keys.has(l.target)) continue;
    const key = JSON.stringify([l.source, l.target]);
    let e = byPair.get(key);
    if (!e) {
      e = { key, source: l.source, target: l.target, count: 0, confidence: l.confidence, relations: [] };
      byPair.set(key, e);
    }
    e.count += l.count;
    e.confidence = weakest(e.confidence, l.confidence);
    const r = e.relations.find((x) => x.relation === l.relation);
    if (r) {
      r.count += l.count;
      r.confidence = weakest(r.confidence, l.confidence);
    } else e.relations.push({ relation: l.relation, count: l.count, confidence: l.confidence });
  }
  const edges = [...byPair.values()];
  for (const e of edges) e.relations.sort((a, b) => a.relation.localeCompare(b.relation));
  return edges;
}

/** Edge counts of one item at this level, by relation, split into outgoing and incoming. */
export function relationCounts(key: string, edges: readonly MapEdge[]) {
  const counts = new Map<string, { relation: string; out: number; in: number }>();
  for (const e of edges) {
    const dir = e.source === key ? "out" : e.target === key ? "in" : null;
    if (!dir) continue;
    for (const r of e.relations) {
      const c = counts.get(r.relation) ?? { relation: r.relation, out: 0, in: 0 };
      c[dir] += r.count;
      counts.set(r.relation, c);
    }
  }
  return [...counts.values()].sort((a, b) => a.relation.localeCompare(b.relation));
}

/** The areas drawn at the top level: at most `MAX_AREAS`, the smallest folded into one. */
export interface FoldedAreas {
  areas: Area[];
  /** Every area id (folded ones included) to the id of the node drawn for it. */
  shownAs: Map<string, string>;
  links: Link[];
}

export function foldAreas(repo: Pick<RepoSummary, "areas" | "area_links">, otherId: string = OTHER_AREAS): FoldedAreas {
  const shownAs = new Map(repo.areas.map((a) => [a.id, a.id]));
  if (repo.areas.length <= MAX_AREAS) return { areas: repo.areas, shownAs, links: repo.area_links };
  const keep = new Set(
    repo.areas
      .map((a, i) => ({ a, i }))
      .sort((x, y) => y.a.size - x.a.size || x.i - y.i)
      .slice(0, MAX_AREAS - 1)
      .map((x) => x.a.id),
  );
  const folded = repo.areas.filter((a) => !keep.has(a.id));
  const other: Area = {
    id: otherId,
    name: `${folded.length} more areas`,
    members: folded.flatMap((a) => a.members),
    size: folded.reduce((n, a) => n + a.size, 0),
    cohesion: 0,
    hubs: [],
    summary: null,
    complexity: null,
  };
  for (const a of folded) shownAs.set(a.id, otherId);
  const links = repo.area_links.map((l) => ({
    ...l,
    source: shownAs.get(l.source) ?? l.source,
    target: shownAs.get(l.target) ?? l.target,
  }));
  return { areas: [...repo.areas.filter((a) => keep.has(a.id)), other], shownAs, links };
}

const LEVEL_OF_KIND: Record<string, Level> = { repo: 0, area: 0, package: 1, module: 1, file: 2, symbol: 3 };

/** The level a frame sits at, from what it draws; the shallowest kind wins. */
export function levelOf(items: readonly MapItem[], fallback: Level): Level {
  let level: Level | null = null;
  for (const i of items) {
    const l = LEVEL_OF_KIND[i.kind] ?? 3;
    if (level === null || l < level) level = l;
  }
  return level ?? fallback;
}

/** The top level: the areas and the links between them. */
export function rootFrame(repo: Pick<RepoSummary, "name" | "areas" | "area_links">): Frame {
  return areasFrame(repo.name, foldAreas(repo));
}

/** The areas of one repository, already folded, as a frame (`id` is set by the caller for a repository of a system). */
export function areasFrame(title: string, { areas, links }: FoldedAreas, id: string | null = null): Frame {
  const items: MapItem[] = areas.map((a) => ({
    key: a.id,
    label: a.name,
    kind: "area",
    detail: "area",
    node: null,
    openable: a.members.length > 0,
    weight: Math.max(a.size, 1),
    area: a.id,
  }));
  return { id, level: 0, title, items, edges: aggregate(links, new Set(items.map((i) => i.key))) };
}

/**
 * The top of a system: one item per repository and the links between them,
 * which all cross repositories. `MapItem.area` holds the repository item, which gets its own colour.
 */
export function systemFrame(
  title: string,
  repos: readonly Pick<Schemas["RepoEntry"], "name" | "item">[],
  view: Pick<HierarchyView, "children" | "links">,
): Frame {
  const byItem = new Map(view.children.map((c) => [c.id, c]));
  const items: MapItem[] = repos.map((r) => ({
    key: r.item,
    label: r.name,
    kind: "repo",
    detail: "repository",
    node: null,
    openable: true,
    weight: Math.max((byItem.get(r.item)?.counts ?? []).reduce((n, c) => n + c.files, 0), 1),
    area: r.item,
  }));
  const edges = aggregate(view.links, new Set(items.map((i) => i.key))).map((e) => ({
    ...e,
    crossing: true as const,
    ...(e.relations.length > 0 && e.relations.every((r) => r.relation === SAME_TYPE) ? { association: true as const } : {}),
  }));
  return { id: null, level: 0, title, items, edges };
}

export function hierarchyItem(h: HierarchyItem, area: string | null, nodeKind?: string): MapItem {
  return {
    key: h.id,
    label: h.label,
    kind: h.level,
    detail: h.level === "symbol" && nodeKind ? nodeKind : h.level,
    node: h.node,
    openable: h.children.length > 0,
    weight: Math.max(h.children.length, 1),
    area,
  };
}

/** One area opened: its members, and the links between them found in `links`. */
export function areaFrame(area: Area, members: readonly HierarchyItem[], links: readonly Link[]): Frame {
  const items = members.map((m) => hierarchyItem(m, area.id));
  return {
    id: area.id,
    level: levelOf(items, 1),
    title: area.name,
    items,
    edges: aggregate(links, new Set(items.map((i) => i.key))),
  };
}

/**
 * One hierarchy item opened: its children and the links between them. `areaOf`
 * gives a child's area; above the areas, children can lie in different ones.
 */
export function hierarchyFrame(view: HierarchyView, areaOf: (child: string) => string | null): Frame {
  const kinds = new Map(view.nodes.map((n) => [n.id, n.kind]));
  const items = view.children.map((c) => hierarchyItem(c, areaOf(c.id), c.node ? kinds.get(c.node) : undefined));
  const fallback: Level = view.item.level === "file" || view.item.level === "symbol" ? 3 : 2;
  return {
    id: view.item.id,
    level: levelOf(items, fallback),
    title: view.item.label,
    items,
    edges: aggregate(view.links, new Set(items.map((i) => i.key))),
  };
}

export interface Point {
  x: number;
  y: number;
}

const GOLDEN_ANGLE = Math.PI * (3 - Math.sqrt(5));
/** Up to this many items sit on a circle; more go on a spiral. A file's symbols usually fit. */
export const CIRCLE_MAX = 16;

/**
 * Positions for a frame's items, in a unit disc. Deterministic: the same items
 * and edges always give the same positions. Small frames are a circle in
 * display order; larger ones a sunflower spiral with the most connected items
 * in the middle.
 */
export function layout(items: readonly MapItem[], edges: readonly MapEdge[]): Map<string, Point> {
  const pos = new Map<string, Point>();
  const n = items.length;
  if (n === 0) return pos;
  if (n === 1) {
    pos.set(items[0]!.key, { x: 0, y: 0 });
    return pos;
  }
  if (n <= CIRCLE_MAX) {
    items.forEach((it, i) => {
      const a = Math.PI / 2 - (2 * Math.PI * i) / n;
      pos.set(it.key, { x: round(Math.cos(a)), y: round(Math.sin(a)) });
    });
    return pos;
  }
  const degree = new Map<string, number>();
  for (const e of edges) {
    degree.set(e.source, (degree.get(e.source) ?? 0) + e.count);
    degree.set(e.target, (degree.get(e.target) ?? 0) + e.count);
  }
  const order = items
    .map((it, i) => ({ key: it.key, i, d: degree.get(it.key) ?? 0 }))
    .sort((a, b) => b.d - a.d || a.i - b.i);
  order.forEach((o, i) => {
    const r = Math.sqrt((i + 0.5) / n);
    const a = Math.PI / 2 - i * GOLDEN_ANGLE;
    pos.set(o.key, { x: round(r * Math.cos(a)), y: round(r * Math.sin(a)) });
  });
  return pos;
}

function round(v: number): number {
  return Math.round(v * 1e6) / 1e6;
}

/**
 * Node size in screen pixels, by the square root of the weight relative to the
 * frame's largest, shrunk on dense frames so nodes on the spiral do not overlap.
 */
export function sizes(items: readonly MapItem[]): Map<string, number> {
  const max = Math.max(1, ...items.map((i) => i.weight));
  const [lo, hi] = items.some((i) => i.kind === "area") ? [10, 30] : [6, 20];
  const all1 = items.every((i) => i.weight === 1);
  const density = Math.min(1, 160 / (hi * Math.sqrt(Math.max(1, items.length))));
  return new Map(items.map((i) => [i.key, density * (all1 ? 9 : lo + (hi - lo) * Math.sqrt(i.weight / max))]));
}
