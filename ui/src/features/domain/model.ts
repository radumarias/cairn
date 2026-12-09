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
export const DOMAIN_CARD = { width: 288, height: 188 } as const;
const GAP = { rank: 120, node: 56, margin: 32 } as const;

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

/** Lay the domain cards out left to right along the flows; domains no flow reaches go in the last column. */
export function place(view: Pick<DomainView, "domains" | "flows">): Placed {
  const { width: W, height: H } = DOMAIN_CARD;
  const g = new dagre.graphlib.Graph();
  g.setGraph({ rankdir: "LR", ranksep: GAP.rank, nodesep: GAP.node, marginx: GAP.margin, marginy: GAP.margin });
  g.setDefaultEdgeLabel(() => ({}));
  const ids = new Set(view.domains.map((d) => d.id));
  for (const d of view.domains) g.setNode(d.id, { width: W, height: H });
  const cross = crossings(view).filter((c) => ids.has(c.from) && ids.has(c.to));
  for (const c of cross) g.setEdge(c.from, c.to);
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

  const edges = cross.map((c) => {
    const a = positions[c.from]!;
    const b = positions[c.to]!;
    return { ...c, ...route(a, b) };
  });
  return { positions, edges, width, height };
}

/** A curve from the side of card `a` that faces card `b`, to the facing side of `b`. */
function route(a: { x: number; y: number }, b: { x: number; y: number }): { path: string; mid: { x: number; y: number } } {
  const { width: W, height: H } = DOMAIN_CARD;
  const forward = b.x > a.x + W / 2;
  const back = b.x + W / 2 < a.x;
  if (forward || back) {
    // Left to right (or back): leave from the right (left) edge, bend horizontally.
    const sx = forward ? a.x + W : a.x;
    const tx = forward ? b.x : b.x + W;
    const sy = a.y + H / 2;
    const ty = b.y + H / 2;
    const bend = Math.max(40, Math.abs(tx - sx) / 2) * (forward ? 1 : -1);
    return {
      path: `M${sx},${sy} C${sx + bend},${sy} ${tx - bend},${ty} ${tx},${ty}`,
      mid: { x: (sx + tx) / 2, y: (sy + ty) / 2 },
    };
  }
  // Same column: leave from the bottom (top) edge, bend vertically.
  const down = b.y > a.y;
  const sx = a.x + W / 2 + 18;
  const tx = b.x + W / 2 + 18;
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
