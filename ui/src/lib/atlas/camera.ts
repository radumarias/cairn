/** The view on the map: where to look for a lesson, how to zoom, and what is under the pointer. */
import type { Codebase } from "./codebase";
import { SYMBOL_H, type Layout, type Rect, type Size } from "./layout";
import type { Shown } from "./links";

/** A scale, and the point of the map in the upper left corner. */
export interface Camera {
  s: number;
  x: number;
  y: number;
}

/** What to look at. Nothing named: the whole map. */
export interface Aim {
  layer?: number;
  files?: readonly number[];
  symbols?: readonly number[];
  /** The scale for a single thing. */
  close?: number;
}

/** What the pointer is over, or what was clicked. */
export type Hit = { type: "file" | "symbol" | "layer"; i: number; group?: number };

const FARTHEST_IN = 2.4;

/** The smallest scale, a little under the one that shows the whole map. */
const least = (l: Layout, stage: Size) => Math.min((stage.w - 20) / l.w, (stage.h - 20) / l.h, 1.7) * 0.7;

/** The view that shows a part of the map. `inset`: how much of the lower edge something else covers. */
function fit(l: Layout, stage: Size, r: Rect, inset: number, pad: number, most: number): Camera {
  const h = stage.h - inset;
  const s = Math.max(least(l, stage), Math.min(most, (stage.w - 2 * pad) / r.w, (h - 2 * pad) / r.h));
  return { s, x: r.x + r.w / 2 - stage.w / 2 / s, y: r.y + r.h / 2 - h / 2 / s };
}

export const wholeMap = (l: Layout, stage: Size, inset = 0): Camera => fit(l, stage, { x: 0, y: 0, w: l.w, h: l.h }, inset, 10, 1.7);

export function aimAt(l: Layout, stage: Size, aim: Aim | null, inset = 0): Camera {
  const layer = aim?.layer === undefined ? undefined : l.layer[aim.layer];
  if (layer) return fit(l, stage, layer, inset, 30, 1.3);
  const symbols = (aim?.symbols ?? []).map((i) => l.symbol[i]).filter((r) => r !== undefined);
  const list = symbols.length ? symbols : (aim?.files ?? []).map((i) => l.file[i]).filter((r) => r !== undefined);
  if (!aim || !list.length) return wholeMap(l, stage, inset);
  const x = Math.min(...list.map((r) => r.x));
  const y = Math.min(...list.map((r) => r.y));
  const w = Math.max(...list.map((r) => r.x + r.w)) - x;
  const h = Math.max(...list.map((r) => r.y + r.h)) - y;
  // A single tile does not fill the stage: some of what is around it stays in view.
  const close = aim.close ?? 1.15;
  const minW = Math.min(l.w, stage.w / close);
  const minH = Math.min(l.h, stage.h / close);
  const wide = Math.max(w, minW);
  const high = Math.max(h, minH);
  return fit(l, stage, { x: x + w / 2 - wide / 2, y: y + h / 2 - high / 2, w: wide, h: high }, inset, w > minW || h > minH ? 70 : 0, 1.7);
}

/** `by` times closer, with the point at `px`, `py` of the stage staying where it is. */
export function zoomed(l: Layout, stage: Size, c: Camera, by: number, px = stage.w / 2, py = stage.h / 2): Camera {
  const s = Math.min(FARTHEST_IN, Math.max(least(l, stage), c.s * by));
  return { s, x: c.x + px / c.s - px / s, y: c.y + py / c.s - py / s };
}

/** The view at a moment of the way from one to another, `t` from 0 to 1. A long way goes up in the air. */
export function between(a: Camera, b: Camera, stage: Size, t: number): Camera {
  const e = t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2;
  const middle = (c: Camera) => [c.x + stage.w / 2 / c.s, c.y + stage.h / 2 / c.s] as const;
  const [x0, y0] = middle(a);
  const [x1, y1] = middle(b);
  const far = Math.hypot(x1 - x0, y1 - y0);
  const dip = Math.min(0.45, far / (stage.w / Math.min(a.s, b.s)) / 5);
  const s = Math.exp(Math.log(a.s) + (Math.log(b.s) - Math.log(a.s)) * e) * (1 - dip * Math.sin(Math.PI * e));
  return { s, x: x0 + (x1 - x0) * e - stage.w / 2 / s, y: y0 + (y1 - y0) * e - stage.h / 2 / s };
}

const holds = (r: Rect | undefined, x: number, y: number, m = 0) => !!r && x >= r.x - m && x <= r.x + r.w + m && y >= r.y - m && y <= r.y + r.h + m;

/** What is at a point of the stage. `any`: hidden files count too, since an answer is being looked for. */
export function hitAt(cb: Codebase, l: Layout, c: Camera, px: number, py: number, shown: Shown, symbols: boolean, any: boolean): Hit | null {
  const x = c.x + px / c.s;
  const y = c.y + py / c.s;
  const layer = cb.layers.find((k) => holds(l.layer[k.i], x, y));
  if (!layer) return null;
  // The gap between two tiles belongs to the nearer one.
  const near = (m: number) => layer.files.find((f) => holds(l.file[f.i], x, y, m));
  const file = near(0) ?? near(3);
  if (file) {
    if (symbols && c.s * SYMBOL_H > 6) {
      const s = file.symbols.find((q) => holds(l.symbol[q.i], x, y));
      if (s && shown.symbol[s.i]) return { type: "symbol", i: s.i };
    }
    return shown.file[file.i] || any ? { type: "file", i: file.i } : null;
  }
  const group = cb.groups.find((g) => g.layer === layer.i && holds(l.group[g.i], x, y));
  return { type: "layer", i: layer.i, ...(group ? { group: group.i } : {}) };
}
