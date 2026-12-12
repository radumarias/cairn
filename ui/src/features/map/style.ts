// How a frame looks: base style, then active overlays, then selection emphasis.
// Pure, so tests check it without a renderer.
import type { Confidence, Frame, MapEdge, MapItem } from "./model";
import { layout, sizes } from "./model";

/** Straight for edges read from the syntax, curved for inferred and ambiguous ones. */
export type EdgeShape = "straight" | "curved";

export interface NodeStyle {
  color: string;
  size: number;
  opacity: number;
  hidden: boolean;
  /** Draw the label whatever the label density. */
  forceLabel: boolean;
  /** Drawn with a halo, as the selection is. */
  highlighted: boolean;
}

export interface EdgeStyle {
  color: string;
  size: number;
  opacity: number;
  hidden: boolean;
  shape: EdgeShape;
  /** Ambiguous edges have no single target, so they get no arrowhead. */
  arrow: boolean;
}

/** A map overlay. Each lives in its own file under `overlays/` and is found without a central list. */
export interface Overlay {
  id: string;
  label: string;
  description: string;
  legend?: { label: string; color: string; shape?: EdgeShape; arrow?: boolean }[];
  /** A legend that depends on the frame on screen; it replaces `legend`. */
  legendFor?(frame: Frame): { label: string; color: string; shape?: EdgeShape; arrow?: boolean }[];
  /** Called before a frame is styled with this overlay on; load what the hooks need here. */
  prepare?(frame: Frame): void | Promise<void>;
  node?(item: MapItem, base: NodeStyle, frame: Frame): Partial<NodeStyle> | void;
  edge?(edge: MapEdge, base: EdgeStyle, frame: Frame): Partial<EdgeStyle> | void;
  /** Offered only when the summary is a system. */
  systemOnly?: boolean;
}

/** Identity helper so an overlay file gets type checking: `export default defineOverlay({...})`. */
export function defineOverlay(o: Overlay): Overlay {
  return o;
}

/** Categorical colours for areas, readable on light and dark backgrounds. None is `NO_AREA_COLOR`. */
export const PALETTE = ["#2563eb", "#d97706", "#059669", "#db2777", "#7c3aed", "#0891b2", "#65a30d", "#dc2626", "#78716c"];
export const EDGE_COLOR = "#8a8580";
export const NO_AREA_COLOR = "#a8a29e";

export const SHAPE_OF: Record<Confidence, { shape: EdgeShape; arrow: boolean }> = {
  EXTRACTED: { shape: "straight", arrow: true },
  INFERRED: { shape: "curved", arrow: true },
  AMBIGUOUS: { shape: "curved", arrow: false },
};

export interface StyledNode extends NodeStyle {
  openable: boolean;
  x: number;
  y: number;
  label: string;
}

export interface StyledEdge extends EdgeStyle {
  source: string;
  target: string;
}

export interface StyledFrame {
  nodes: Map<string, StyledNode>;
  edges: Map<string, StyledEdge>;
  /** Curved edges were drawn straight because the frame is dense. */
  straightened: boolean;
}

export interface StyleContext {
  selected: string | null;
  overlays: readonly Overlay[];
  /** The colour of an area, by id. */
  areaColor: (area: string | null) => string;
}

/**
 * `#rgb` or `#rrggbb` and an opacity to `rgba(...)`; Sigma has no separate
 * opacity. Other colour notations are drawn opaque, so overlays use hex.
 */
export function withOpacity(color: string, opacity: number): string {
  const short = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/i.exec(color);
  const hex = short ? `#${short.slice(1).map((c) => c + c).join("")}` : color;
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex);
  if (!m || opacity >= 1) return color;
  const [r, g, b] = m.slice(1).map((h) => parseInt(h, 16));
  return `rgba(${r}, ${g}, ${b}, ${Math.max(0, opacity).toFixed(3)})`;
}

/**
 * Above this many curved edges a frame draws them straight: curved edges cost
 * far more to draw, and without a GPU 400 of them drop the map to 15 frames a
 * second. The map then says so beside the canvas.
 */
export const CURVED_MAX = 60;

export function edgeSize(count: number): number {
  return Math.min(6, 1 + Math.log2(count));
}

export function styleFrame(frame: Frame, ctx: StyleContext): StyledFrame {
  const pos = layout(frame.items, frame.edges);
  const size = sizes(frame.items);
  const nodes = new Map<string, StyledNode>();
  for (const it of frame.items) {
    let s: NodeStyle = {
      color: ctx.areaColor(it.area),
      size: size.get(it.key) ?? 9,
      opacity: 1,
      hidden: false,
      forceLabel: frame.items.length <= 40,
      highlighted: false,
    };
    for (const o of ctx.overlays) s = { ...s, ...(o.node?.(it, s, frame) ?? {}) };
    if (it.key === ctx.selected) s = { ...s, size: s.size * 1.35, forceLabel: true, highlighted: true };
    const p = pos.get(it.key) ?? { x: 0, y: 0 };
    nodes.set(it.key, { ...s, openable: it.openable, x: p.x, y: p.y, label: it.label });
  }
  const edges = new Map<string, StyledEdge>();
  for (const e of frame.edges) {
    let s: EdgeStyle = {
      color: EDGE_COLOR,
      size: edgeSize(e.count),
      opacity: 0.8,
      hidden: false,
      ...SHAPE_OF[e.confidence],
      // `same_type_as` is a plain association: no arrow.
      ...(e.association ? { arrow: false } : {}),
    };
    for (const o of ctx.overlays) s = { ...s, ...(o.edge?.(e, s, frame) ?? {}) };
    if (ctx.selected && e.source !== ctx.selected && e.target !== ctx.selected) s = { ...s, opacity: s.opacity * 0.25 };
    edges.set(e.key, { ...s, source: e.source, target: e.target });
  }
  let curved = 0;
  for (const e of edges.values()) if (e.shape === "curved") curved++;
  const straightened = curved > CURVED_MAX;
  if (straightened) for (const e of edges.values()) e.shape = "straight";
  return { nodes, edges, straightened };
}
