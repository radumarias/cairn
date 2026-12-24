/**
 * Where everything is on the map. Every file has a fixed place, so what the
 * reader learns about where things are stays true: a filter fades files where
 * they stand, and a lesson moves the view, never the files.
 */
import type { CodeFile, Codebase, Group, Layer } from "./codebase";

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}
export interface Size {
  w: number;
  h: number;
}
export interface Layout {
  layer: (Rect | undefined)[];
  group: (Rect | undefined)[];
  file: (Rect | undefined)[];
  symbol: (Rect | undefined)[];
  w: number;
  h: number;
  /** The height of a layer's title. */
  head: number;
}

/** The size of a file's tile, and the space around it. */
const TILE_W = 150;
export const TILE_H = 30;
const GAP_X = 6;
const GAP_Y = 6;
const UNIT = TILE_W + GAP_X;
/** The height of a symbol's row. */
export const SYMBOL_H = 19;
const LAYER_PAD = 12;
const LAYER_GAP = 16;
const ROW_GAP = 18;
const GROUP_PAD = 5;
/** The height of a group's title. */
export const GROUP_HEAD = 21;
const HEAD = 50;

/** One file, `span` columns wide; `per` symbols in a row. */
interface Tile {
  file: CodeFile;
  span: number;
  h: number;
  per: number;
}
interface Packed {
  /** Column, top and width in columns of each item. */
  at: [column: number, top: number, span: number][];
  h: number;
}
interface GroupBox {
  group: Group;
  tiles: Tile[];
  /** The width it would like, in columns. */
  want: number;
}
interface GroupFit extends GroupBox {
  span: number;
  packed: Packed;
  h: number;
}
interface LayerFit {
  groups: GroupFit[];
  packed: Packed;
  h: number;
}

/** Puts each item on the lowest free spot, left to right. */
function pack(items: { span: number; h: number }[], columns: number, gap: number): Packed {
  const top = new Array<number>(columns).fill(0);
  const at: Packed["at"] = [];
  for (const it of items) {
    const span = Math.min(it.span, columns);
    let column = 0;
    let y = Infinity;
    for (let k = 0; k + span <= columns; k++) {
      let t = 0;
      for (let j = k; j < k + span; j++) t = Math.max(t, top[j]!);
      if (t < y - 0.01) {
        y = t;
        column = k;
      }
    }
    at.push([column, y, span]);
    for (let j = column; j < column + span; j++) top[j] = y + it.h + gap;
  }
  return { at, h: Math.max(0, ...top) - gap };
}

function tile(file: CodeFile, symbols: boolean): Tile {
  const n = symbols ? file.symbols.length : 0;
  if (!n) return { file, span: 1, h: TILE_H, per: 0 };
  const span = Math.min(4, Math.max(1, Math.round(Math.sqrt(n / 16))));
  const per = span * 2;
  return { file, span, h: TILE_H + 3 + Math.ceil(n / per) * SYMBOL_H + 3, per };
}

class Planner {
  readonly #groups: GroupBox[][];
  readonly #fits = new Map<string, LayerFit>();
  readonly #layers: Layer[];

  constructor(cb: Codebase, symbols: boolean) {
    // A handful of files reads better side by side than in one tall column.
    const broad = cb.files.length < 60 ? 6 : 1.25;
    this.#groups = cb.layers.map(() => []);
    for (const group of cb.groups) {
      if (!group.files.length) continue;
      const tiles = group.files.map((f) => tile(f, symbols));
      if (symbols) tiles.sort((a, b) => b.h * b.span - a.h * a.span);
      const area = tiles.reduce((n, b) => n + b.span * UNIT * (b.h + GAP_Y), 0);
      const widest = Math.max(...tiles.map((b) => b.span));
      const all = tiles.reduce((n, b) => n + b.span, 0);
      const want = Math.max(widest, Math.min(Math.round(Math.sqrt(area * broad) / UNIT) || 1, all));
      this.#groups[group.layer]!.push({ group, tiles, want });
    }
    this.#layers = cb.layers.filter((l) => l.files.length);
  }

  /** A layer's groups, packed into so many columns. */
  #fit(l: Layer, columns: number): LayerFit {
    const key = `${l.i}|${columns}`;
    let r = this.#fits.get(key);
    if (r) return r;
    const groups = this.#groups[l.i]!.map((b): GroupFit => {
      const span = Math.min(b.want, columns);
      const packed = pack(b.tiles, span, GAP_Y);
      return { ...b, span, packed, h: packed.h + GROUP_HEAD + 2 * GROUP_PAD };
    }).sort((a, b) => b.span * b.h - a.span * a.h);
    const packed = pack(groups, columns, 8);
    r = { groups, packed, h: packed.h };
    this.#fits.set(key, r);
    return r;
  }

  /** The layers, row by row; a row that is too full becomes several. */
  #rows(columns: number, least: number): Layer[][] {
    const by = new Map<number, Layer[]>();
    for (const l of this.#layers) by.set(l.row, [...(by.get(l.row) ?? []), l]);
    const most = Math.max(1, Math.floor(columns / least));
    const out: Layer[][] = [];
    for (const [, row] of [...by].sort((a, b) => a[0] - b[0])) {
      const n = Math.ceil(row.length / Math.ceil(row.length / most));
      for (let i = 0; i < row.length; i += n) out.push(row.slice(i, i + n));
    }
    return out;
  }

  /** `place`: say where everything is. To compare sizes, `w` and `h` are enough, and much quicker. */
  plan(columns: number, head: number, least: number, place = true): Layout {
    const w = columns * UNIT + 2 * LAYER_PAD;
    const out: Layout = { layer: [], group: [], file: [], symbol: [], w, h: 0, head };
    let y = 0;
    for (const row of this.#rows(columns, least)) {
      const unit = (w - row.length * 2 * LAYER_PAD - (row.length - 1) * LAYER_GAP) / columns;
      const cols = row.map(() => Math.min(least, columns));
      // The columns that are left go, one by one, to the tallest layer of the row.
      for (let left = columns - cols.reduce((a, b) => a + b, 0); left > 0; left--) {
        let k = 0;
        row.forEach((l, i) => {
          if (this.#fit(l, cols[i]!).h > this.#fit(row[k]!, cols[k]!).h) k = i;
        });
        cols[k]!++;
      }
      const h = Math.max(...row.map((l, i) => this.#fit(l, cols[i]!).h)) + head + LAYER_PAD;
      let x = 0;
      if (place) row.forEach((l, i) => {
        const lw = cols[i]! * unit + 2 * LAYER_PAD;
        out.layer[l.i] = { x, y, w: lw, h };
        this.#place(out, this.#fit(l, cols[i]!), x + LAYER_PAD, y + head, unit);
        x += lw + LAYER_GAP;
      });
      y += h + ROW_GAP;
    }
    out.h = Math.max(0, y - ROW_GAP);
    return out;
  }

  #place(out: Layout, fit: LayerFit, x0: number, y0: number, unit: number): void {
    fit.groups.forEach((b, j) => {
      const [column, top, span] = fit.packed.at[j]!;
      const gx = x0 + column * unit;
      const gy = y0 + top;
      const gw = span * unit - 8;
      out.group[b.group.i] = { x: gx, y: gy, w: gw, h: b.h };
      const tw = (gw - 2 * GROUP_PAD - (span - 1) * GAP_X) / span;
      b.tiles.forEach((t, k) => {
        const [c, ty, s] = b.packed.at[k]!;
        const x = gx + GROUP_PAD + c * (tw + GAP_X);
        const y = gy + GROUP_HEAD + GROUP_PAD + ty;
        const w = s * tw + (s - 1) * GAP_X;
        out.file[t.file.i] = { x, y, w, h: t.h };
        if (!t.per) return;
        const cw = (w - 4) / t.per;
        t.file.symbols.forEach((q, n) => {
          out.symbol[q.i] = { x: x + 3 + (n % t.per) * cw, y: y + TILE_H + 3 + Math.floor(n / t.per) * SYMBOL_H, w: cw - 2, h: SYMBOL_H - 2 };
        });
      });
    });
  }
}

/** Whether a stage is as narrow as a phone. */
export const isSmall = (stage: Size): boolean => stage.w < 620;
const aspectOf = (stage: Size) => Math.min(2.6, Math.max(0.45, stage.w / Math.max(1, stage.h)));

/** The same key means the same layout: the map does not jump while a window is dragged by a few pixels. */
export const layoutKey = (symbols: boolean, stage: Size): string => `${symbols ? 1 : 0}|${Math.round(Math.log2(aspectOf(stage)) * 3)}|${isSmall(stage) ? 1 : 0}`;

const plans = new WeakMap<Codebase, Map<string, Layout>>();

/** The layout whose shape is closest to the stage's. */
export function layoutOf(cb: Codebase, symbols: boolean, stage: Size): Layout {
  let mine = plans.get(cb);
  if (!mine) plans.set(cb, (mine = new Map()));
  const key = layoutKey(symbols, stage);
  const had = mine.get(key);
  if (had) return had;
  const planner = new Planner(cb, symbols);
  const aspect = aspectOf(stage);
  const least = isSmall(stage) ? 2 : 3;
  // The more there is, the more columns it takes: on a large codebase the search starts near the answer.
  const area = cb.files.reduce((n, f) => n + tile(f, symbols).span * UNIT * tile(f, symbols).h, 0);
  const guess = Math.sqrt(area * aspect) / UNIT;
  const from = guess > 40 ? Math.floor(guess * 0.6) : least;
  const to = Math.max(symbols ? 60 : 34, Math.ceil(guess * 1.8));
  let best = from;
  let score = Infinity;
  for (let c = from; c <= to; c++) {
    const l = planner.plan(c, HEAD, least, false);
    const d = Math.abs(Math.log(l.w / l.h / aspect));
    if (d < score - 0.02) {
      score = d;
      best = c;
    }
  }
  let out = planner.plan(best, HEAD, least);
  // A title is about as high on the screen however far out the view is.
  for (let i = 0; i < 2; i++) {
    const s = Math.min(1.7, (stage.w - 24) / out.w, (stage.h - 24) / out.h);
    out = planner.plan(best, Math.max(24, 27 / s), least);
  }
  mine.set(key, out);
  return out;
}
