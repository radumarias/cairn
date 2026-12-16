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
    for (let i = 1; i < f.steps.length; i++) {
      const from = f.steps[i - 1]!.within;
      const to = f.steps[i]!.within;
      if (from === to) continue;
      const key = `${from}\u0000${to}`;
      const c = out.get(key) ?? { from, to, flows: [] };
      if (!c.flows.includes(f.id)) c.flows.push(f.id);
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

export interface Placed {
  /** Top-left corner of each domain card. */
  positions: Record<string, { x: number; y: number }>;
  /** Each crossing as an SVG path between two cards, with its flows. */
  edges: (Crossing & { path: string; mid: { x: number; y: number } })[];
  width: number;
  height: number;
}

/** How much a layout must shrink to fit a box of `width` by `height` (1 when it fits). */
export function fitScale(p: Pick<Placed, "width" | "height">, width: number, height: number): number {
  if (p.width <= 0 || p.height <= 0 || width <= 0 || height <= 0) return 1;
  return Math.min(1, width / p.width, height / p.height);
}

/**
 * Lay the domain cards out along the flows, left to right or top to bottom,
 * whichever fits a stage of `stage` pixels at the larger scale (left to right on a tie
 * or with no stage).
 */
export function place(view: Pick<DomainView, "domains" | "flows">, stage?: { width: number; height: number }): Placed {
  const lr = placeDir(view, "LR");
  if (!stage) return lr;
  // Left to right reads best, then top to bottom, then rows: each must fit clearly better to win.
  let best = lr;
  const order = Object.entries(lr.positions)
    .sort(([, a], [, b]) => a.x - b.x || a.y - b.y)
    .map(([id]) => id);
  for (const c of [placeDir(view, "TB"), ...[2, 3, 4].filter((n) => n < order.length).map((n) => placeRows(view, order, n))]) {
    if (fitScale(c, stage.width, stage.height) > fitScale(best, stage.width, stage.height) * 1.05) best = c;
  }
  return best;
}

/** Cards in rows of `cols`, in `order` (the left-to-right order along the flows). */
function placeRows(view: Pick<DomainView, "domains" | "flows">, order: string[], cols: number): Placed {
  const { width: W, height: H } = DOMAIN_CARD;
  const gapX = 80;
  const gapY = GAP.node * 1.2;
  const positions: Placed["positions"] = {};
  order.forEach((id, i) => {
    positions[id] = { x: GAP.margin + (i % cols) * (W + gapX), y: GAP.margin + Math.floor(i / cols) * (H + gapY) };
  });
  const rows = Math.ceil(order.length / cols);
  const width = GAP.margin * 2 + cols * W + (cols - 1) * gapX;
  const height = GAP.margin * 2 + rows * H + (rows - 1) * gapY;
  return { positions, edges: edgesFor(view, positions), width, height };
}

/** The crossings between placed cards, routed. */
function edgesFor(view: Pick<DomainView, "flows">, positions: Placed["positions"]): Placed["edges"] {
  const all = crossings(view).filter((c) => positions[c.from] && positions[c.to]);
  const pairs = new Set(all.map((c) => `${c.from}\u0000${c.to}`));
  // A pair crossed both ways gets two curves side by side, not one drawn twice.
  return all.map((c) => ({ ...c, ...route(positions[c.from]!, positions[c.to]!, pairs.has(`${c.to}\u0000${c.from}`)) }));
}

function placeDir(view: Pick<DomainView, "domains" | "flows">, rankdir: "LR" | "TB"): Placed {
  const { width: W, height: H } = DOMAIN_CARD;
  const g = new dagre.graphlib.Graph();
  g.setGraph({ rankdir, ranksep: rankdir === "LR" ? GAP.rank : GAP.rank * 0.6, nodesep: GAP.node, marginx: GAP.margin, marginy: GAP.margin });
  g.setDefaultEdgeLabel(() => ({}));
  const ids = new Set(view.domains.map((d) => d.id));
  for (const d of view.domains) g.setNode(d.id, { width: W, height: H });
  for (const c of crossings(view)) if (ids.has(c.from) && ids.has(c.to)) g.setEdge(c.from, c.to);
  dagre.layout(g);

  const positions: Placed["positions"] = {};
  let width = 0;
  let height = 0;
  for (const d of view.domains) {
    const n = g.node(d.id);
    const x = Math.round(n.x - W / 2);
    const y = Math.round(n.y - H / 2);
    positions[d.id] = { x, y };
    width = Math.max(width, x + W + GAP.margin);
    height = Math.max(height, y + H + GAP.margin);
  }

  const edges = edgesFor(view, positions);
  return { positions, edges, width, height };
}

/** How far apart the two curves of a pair crossed both ways are drawn. */
const TWO_WAY = 14;

/**
 * A curve from the side of card `a` that faces card `b`, to the facing side of `b`.
 * `twoWay` moves it aside, so the curve from `b` back to `a` does not cover it.
 */
function route(a: { x: number; y: number }, b: { x: number; y: number }, twoWay = false): { path: string; mid: { x: number; y: number } } {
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
    return {
      path: `M${sx},${sy} C${sx + bend},${sy} ${tx - bend},${ty} ${tx},${ty}`,
      mid: { x: (sx + tx) / 2, y: (sy + ty) / 2 },
    };
  }
  // Same column: leave from the bottom (top) edge, bend vertically.
  const down = b.y > a.y;
  const shift = down ? -aside : aside;
  const sx = a.x + W / 2 + 18 + shift;
  const tx = b.x + W / 2 + 18 + shift;
  const sy = down ? a.y + H : a.y;
  const ty = down ? b.y : b.y + H;
  const bend = Math.max(30, Math.abs(ty - sy) / 2) * (down ? 1 : -1);
  return {
    path: `M${sx},${sy} C${sx},${sy + bend} ${tx},${ty - bend} ${tx},${ty}`,
    mid: { x: (sx + tx) / 2, y: (sy + ty) / 2 },
  };
}

/** How many steps of the view happen in each domain. */
export function stepCounts(view: Pick<DomainView, "flows">): Map<string, number> {
  const out = new Map<string, number>();
  for (const f of view.flows) for (const s of f.steps) out.set(s.within, (out.get(s.within) ?? 0) + 1);
  return out;
}
