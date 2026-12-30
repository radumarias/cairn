// The domain view's shapes, worked out from a `DomainView` answer with no DOM:
// where each flow crosses from one domain to the next, and where the domain
// cards sit on the canvas.
import dagre from "@dagrejs/dagre";
import type { Schemas } from "../../api/client";

export type DomainView = Schemas["DomainView"];
export type Domain = Schemas["Domain"];
export type DomainFlow = Schemas["DomainFlow"];
export type Node = Schemas["Node"];

/** Card size in canvas pixels. Fixed, so nothing is measured in the DOM. */
export const DOMAIN_CARD = { width: 264, height: 204 } as const;
const GAP = { rank: 120, node: 56, margin: 24 } as const;

/** Where a flow goes from one domain to another: one per pair, with the flows that do it. */
export interface Crossing {
  from: string;
  to: string;
  /** The ids of the flows that cross here, in the view's order. */
  flows: string[];
}

/** Every crossing of every flow: two steps in a row in different domains. */
export function crossings(view: Pick<DomainView, "flows">): Crossing[] {
  const out = new Map<string, Crossing>();
  for (const f of view.flows) {
    for (const { from, to } of hops(f)) {
      const key = `${from}\u0000${to}`;
      const c = out.get(key) ?? { from, to, flows: [] };
      if (c.flows.at(-1) !== f.id) c.flows.push(f.id);
      out.set(key, c);
    }
  }
  return [...out.values()];
}

/** One move of a flow from one domain to another: step `step` happens in `to`, the step before in `from`. */
export interface Hop {
  from: string;
  to: string;
  /** Index of the step that lands in `to`. */
  step: number;
}

/** Where a flow moves between domains, in step order. */
export function hops(flow: DomainFlow): Hop[] {
  const out: Hop[] = [];
  for (let i = 1; i < flow.steps.length; i++) {
    const from = flow.steps[i - 1]!.within;
    const to = flow.steps[i]!.within;
    if (from !== to) out.push({ from, to, step: i });
  }
  return out;
}

/** The domains a flow passes through, in the order it first reaches them. */
export function domainsOf(flow: DomainFlow): string[] {
  const seen: string[] = [];
  for (const s of flow.steps) if (!seen.includes(s.within)) seen.push(s.within);
  return seen;
}

export interface Point {
  x: number;
  y: number;
}

export interface Placed {
  /** Top-left corner of each domain card. */
  positions: Record<string, { x: number; y: number }>;
  /** Each crossing as a curve between two cards, with its flows. */
  edges: (Crossing & Route)[];
  /** Too many cards and arrows to draw every arrow at once. */
  many: boolean;
  width: number;
  height: number;
}

/** How much a layout must shrink to fit a box of `width` by `height` (1 when it fits). */
export function fitScale(p: Pick<Placed, "width" | "height">, width: number, height: number): number {
  if (p.width <= 0 || p.height <= 0 || width <= 0 || height <= 0) return 1;
  return Math.min(1, width / p.width, height / p.height);
}

/** More than this is laid out in plain rows: `dagre` would take seconds, and its line of cards is no longer a picture. */
const MOST = { domains: 40, crossings: 120 } as const;
/** The smallest scale that the view draws at. */
export const LEAST_SCALE = 0.75;

/** The domains flow by flow, so that those of one flow stand together. */
function alongFlows(view: Pick<DomainView, "domains" | "flows">): string[] {
  const known = new Set(view.domains.map((d) => d.id));
  return [...new Set([...view.flows.flatMap(domainsOf).filter((id) => known.has(id)), ...known])];
}

/**
 * Lay the domain cards out along the flows, left to right or top to bottom,
 * whichever fits a stage of `stage` pixels at the larger scale (left to right on a tie
 * or with no stage).
 */
export function place(view: Pick<DomainView, "domains" | "flows">, stage?: { width: number; height: number }): Placed {
  const crossed = crossings(view);
  if (view.domains.length > MOST.domains || crossed.length > MOST.crossings) {
    const wide = (stage?.width ?? 1200) / LEAST_SCALE - 2 * GAP.margin;
    const cols = Math.max(1, Math.floor((wide + ROWS.x) / (DOMAIN_CARD.width + ROWS.x)));
    return { ...placeRows(crossed, alongFlows(view), cols), many: true };
  }
  const lr = placeDir(view.domains, crossed, "LR");
  if (!stage) return { ...lr, many: false };
  // Left to right reads best, then top to bottom, then rows: each must fit clearly better to win.
  let best = lr;
  const order = Object.entries(lr.positions)
    .sort(([, a], [, b]) => a.x - b.x || a.y - b.y)
    .map(([id]) => id);
  for (const c of [placeDir(view.domains, crossed, "TB"), ...[2, 3, 4].filter((n) => n < order.length).map((n) => placeRows(crossed, order, n))]) {
    if (fitScale(c, stage.width, stage.height) > fitScale(best, stage.width, stage.height) * 1.05) best = c;
  }
  return { ...best, many: false };
}

type Laid = Omit<Placed, "many">;

/** The space between cards in rows. */
const ROWS = { x: 80, y: GAP.node * 1.2 } as const;

/** Cards in rows of `cols`, in `order` (the left-to-right order along the flows). */
function placeRows(crossed: readonly Crossing[], order: string[], cols: number): Laid {
  const { width: W, height: H } = DOMAIN_CARD;
  const positions: Placed["positions"] = {};
  order.forEach((id, i) => {
    positions[id] = { x: GAP.margin + (i % cols) * (W + ROWS.x), y: GAP.margin + Math.floor(i / cols) * (H + ROWS.y) };
  });
  const rows = Math.ceil(order.length / cols);
  const width = GAP.margin * 2 + cols * W + (cols - 1) * ROWS.x;
  const height = GAP.margin * 2 + rows * H + (rows - 1) * ROWS.y;
  return { positions, edges: edgesFor(crossed, positions), width, height };
}

/** The crossings between placed cards, routed. */
function edgesFor(crossed: readonly Crossing[], positions: Placed["positions"]): Placed["edges"] {
  const all = crossed.filter((c) => positions[c.from] && positions[c.to]);
  const pairs = new Set(all.map((c) => `${c.from}\u0000${c.to}`));
  // A pair crossed both ways gets two curves side by side, not one drawn twice.
  return all.map((c) => ({ ...c, ...route(positions[c.from]!, positions[c.to]!, pairs.has(`${c.to}\u0000${c.from}`)) }));
}

function placeDir(domains: readonly Domain[], crossed: readonly Crossing[], rankdir: "LR" | "TB"): Laid {
  const { width: W, height: H } = DOMAIN_CARD;
  const g = new dagre.graphlib.Graph();
  g.setGraph({ rankdir, ranksep: rankdir === "LR" ? GAP.rank : GAP.rank * 0.6, nodesep: GAP.node, marginx: GAP.margin, marginy: GAP.margin });
  g.setDefaultEdgeLabel(() => ({}));
  const ids = new Set(domains.map((d) => d.id));
  for (const d of domains) g.setNode(d.id, { width: W, height: H });
  for (const c of crossed) if (ids.has(c.from) && ids.has(c.to)) g.setEdge(c.from, c.to);
  dagre.layout(g);

  const positions: Placed["positions"] = {};
  let width = 0;
  let height = 0;
  for (const d of domains) {
    const n = g.node(d.id);
    const x = Math.round(n.x - W / 2);
    const y = Math.round(n.y - H / 2);
    positions[d.id] = { x, y };
    width = Math.max(width, x + W + GAP.margin);
    height = Math.max(height, y + H + GAP.margin);
  }

  const edges = edgesFor(crossed, positions);
  return { positions, edges, width, height };
}

/** A curve between two cards: the points of the Bézier curve, the same as an SVG path, and its middle. */
interface Route {
  curve: [Point, Point, Point, Point];
  path: string;
  mid: Point;
}

function curved(curve: Route["curve"]): Route {
  const [a, b, c, d] = curve.map((p) => `${p.x},${p.y}`);
  return { curve, path: `M${a} C${b} ${c} ${d}`, mid: along(curve, 0.5) };
}

/** The point at `t` (0 to 1) of a cubic Bézier curve. */
function along([a, b, c, d]: Route["curve"], t: number): Point {
  const u = 1 - t;
  const at = (k: "x" | "y") => u * u * u * a[k] + 3 * u * u * t * b[k] + 3 * u * t * t * c[k] + t * t * t * d[k];
  return { x: at("x"), y: at("y") };
}

/** Radius of the numbered circle that marks a move of the open flow. */
export const BADGE = 11;
/** The step numbers on a card's top edge stand out this far above it. */
const DOTS = 12;
/** Places to try along a curve: the middle first, then towards both ends. */
const ALONG = Array.from({ length: 19 }, (_, i) => 0.5 + (i % 2 ? 1 : -1) * Math.ceil(i / 2) * 0.05);
/** The points of a curve, close enough together to see what lies on it. */
const DENSE = Array.from({ length: 65 }, (_, i) => i / 64);
/** How far beside its curve a number may go, when the curve itself has no room. */
const ASIDE = Array.from({ length: 13 }, (_, i) => (i % 2 ? 1 : -1) * Math.ceil(i / 2) * (BADGE * 2 + 2));

/**
 * Where the number of each move goes: on its curve, as near the middle as it can
 * without lying on a card, on another number or on the arrow of another move, else
 * beside the curve. With no such place left, it may lie on another arrow.
 */
export function badges(placed: Placed, moves: Hop[]): (Hop & Point)[] {
  const { width: W, height: H } = DOMAIN_CARD;
  const cards = Object.values(placed.positions);
  const out: (Hop & Point)[] = [];
  const free = ({ x, y }: Point) =>
    x >= BADGE && y >= BADGE && x <= placed.width - BADGE && y <= placed.height - BADGE &&
    cards.every((c) => x <= c.x - BADGE || x >= c.x + W + BADGE || y <= c.y - DOTS - BADGE || y >= c.y + H + BADGE) &&
    out.every((b) => Math.hypot(b.x - x, b.y - y) >= BADGE * 2);
  const edgeOf = (m: Hop) => placed.edges.find((e) => e.from === m.from && e.to === m.to);
  const arrows = [...new Set(moves.flatMap((m) => edgeOf(m) ?? []))].map((edge) => ({ edge, points: DENSE.map((t) => along(edge.curve, t)) }));
  for (const m of moves) {
    const edge = edgeOf(m);
    if (!edge) continue;
    const others = arrows.filter((o) => o.edge !== edge).flatMap((o) => o.points);
    const ownArrow = (p: Point) => others.every((o) => Math.hypot(o.x - p.x, o.y - p.y) >= BADGE);
    const [a, , , d] = edge.curve;
    const length = Math.hypot(d.x - a.x, d.y - a.y) || 1;
    const beside = (p: Point, by: number) => ({ x: p.x - ((d.y - a.y) / length) * by, y: p.y + ((d.x - a.x) / length) * by });
    const spots = ASIDE.flatMap((by) => ALONG.map((t) => beside(along(edge.curve, t), by))).filter(free);
    out.push({ ...m, ...(spots.find(ownArrow) ?? spots[0] ?? edge.mid) });
  }
  return out;
}

/** How far apart the two curves of a pair crossed both ways are drawn. */
const TWO_WAY = 14;

/**
 * A curve from the side of card `a` that faces card `b`, to the facing side of `b`.
 * `twoWay` moves it aside, so the curve from `b` back to `a` does not cover it.
 */
function route(a: Point, b: Point, twoWay = false): Route {
  const { width: W, height: H } = DOMAIN_CARD;
  const aside = twoWay ? TWO_WAY / 2 : 0;
  const forward = b.x > a.x + W / 2;
  const back = b.x + W / 2 < a.x;
  if (forward || back) {
    // Left to right (or back): leave from the right (left) edge, bend horizontally.
    const sx = forward ? a.x + W : a.x;
    const tx = forward ? b.x : b.x + W;
    const shift = forward ? -aside : aside;
    const sy = a.y + H / 2 + shift;
    const ty = b.y + H / 2 + shift;
    const bend = Math.max(40, Math.abs(tx - sx) / 2) * (forward ? 1 : -1);
    return curved([{ x: sx, y: sy }, { x: sx + bend, y: sy }, { x: tx - bend, y: ty }, { x: tx, y: ty }]);
  }
  // Same column: leave from the bottom (top) edge, bend vertically.
  const down = b.y > a.y;
  const shift = down ? -aside : aside;
  const sx = a.x + W / 2 + 18 + shift;
  const tx = b.x + W / 2 + 18 + shift;
  const sy = down ? a.y + H : a.y;
  const ty = down ? b.y : b.y + H;
  const bend = Math.max(30, Math.abs(ty - sy) / 2) * (down ? 1 : -1);
  return curved([{ x: sx, y: sy }, { x: sx, y: sy + bend }, { x: tx, y: ty - bend }, { x: tx, y: ty }]);
}

/** How many flows of the view pass through each domain. */
export function flowCounts(view: Pick<DomainView, "flows">): Map<string, number> {
  const out = new Map<string, number>();
  for (const f of view.flows) for (const id of domainsOf(f)) out.set(id, (out.get(id) ?? 0) + 1);
  return out;
}

/** How many steps of the view happen in each domain. */
export function stepCounts(view: Pick<DomainView, "flows">): Map<string, number> {
  const out = new Map<string, number>();
  for (const f of view.flows) for (const s of f.steps) out.set(s.within, (out.get(s.within) ?? 0) + 1);
  return out;
}

type Step = DomainFlow["steps"][number];
const sameStep = (a: Step, b: Step) => a.text === b.text && a.within === b.within;

/** How many steps two lists have in common, in the same order. */
function common(a: Step[], b: Step[]): number {
  let row = new Array<number>(b.length + 1).fill(0);
  for (const s of a) {
    const next = [0];
    b.forEach((t, j) => next.push(sameStep(s, t) ? row[j]! + 1 : Math.max(row[j + 1]!, next[j]!)));
    row = next;
  }
  return row[b.length]!;
}

/**
 * Where step `at` of a flow is once the flow has changed from `old` to `next`. If it
 * is gone: the first step after it that is left, else the last one before it. Among
 * steps with the same words, the one whose surroundings fit best.
 */
export function stepNow(old: Step[], at: number, next: Step[]): number {
  const order = [...old.keys()].slice(at).concat([...old.keys()].slice(0, at).reverse());
  for (const k of order) {
    let best = -1;
    let fits = -1;
    next.forEach((s, i) => {
      if (!sameStep(s, old[k]!)) return;
      const fit = common(old.slice(0, k), next.slice(0, i)) + common(old.slice(k + 1), next.slice(i + 1));
      if (fit > fits) [best, fits] = [i, fit];
    });
    if (best >= 0) return best;
  }
  return Math.max(0, Math.min(at, next.length - 1));
}
