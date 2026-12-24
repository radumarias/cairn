/** Paints the map on a canvas. What to show comes as a `Scene`; where things are comes from the layout. */
import type { Camera, Hit } from "./camera";
import type { Codebase, CodeFile } from "./codebase";
import { GROUP_HEAD, SYMBOL_H, TILE_H, type Layout, type Rect, type Size } from "./layout";
import { ageOf, type Chain, type Shown } from "./links";

export type Colouring = "category" | "level" | "age" | "read";

/** What the map shows, beside the files themselves. The first of these that is set decides the colours. */
export interface Scene {
  shown: Shown;
  symbols: boolean;
  colour: Colouring;
  /** The answer to a question that was asked on the map. */
  result?: { right: readonly number[] | null; wrong: number | null } | null;
  /** How far each file is from the one that changes. */
  distance?: ReadonlyMap<number, number> | null;
  /** A chain of files, and the step of it that is being looked at. */
  chain?: Chain["files"] | null;
  hop?: number | null;
  /** How many steps of use lead to each file. */
  ahead?: ReadonlyMap<number, number> | null;
  /** The links between two layers. */
  pair?: { a: number; b: number; on: ReadonlySet<number>; lines: { x: number; y: number; n: number; back: boolean }[] } | null;
  /** The files a lesson talks about. */
  focus?: readonly number[] | null;
  selected?: Hit | null;
  /** An answer is being looked for: hidden files show too, and nothing gives it away. */
  picking?: boolean;
  /** The stops that were read, for the colouring "read". */
  read?: ReadonlySet<string>;
}

// ---- colours come from the page's own variables, so the map follows the theme

const NAMES = ["bg", "surface", "surface-2", "border", "border-strong", "text", "muted", "faint", "accent", "uses", "used", "danger", "c-code", "c-test", "c-docs", "c-quiet", "panel", "ghost"] as const;
type InkName = (typeof NAMES)[number];
interface Inks {
  c: Record<InkName, string>;
  stripes: HTMLCanvasElement;
  dots: HTMLCanvasElement;
  font: string;
}
let inks: Inks | null = null;
let inksFor = "";

function pattern(colour: string, mark: (x: CanvasRenderingContext2D) => void): HTMLCanvasElement {
  const c = document.createElement("canvas");
  c.width = c.height = 8;
  const x = c.getContext("2d")!;
  x.fillStyle = x.strokeStyle = colour;
  x.globalAlpha = 0.35;
  x.fillRect(0, 0, 8, 8);
  x.globalAlpha = 1;
  mark(x);
  return c;
}

function inksOf(): Inks {
  const style = getComputedStyle(document.documentElement);
  const read = (n: string) => style.getPropertyValue(`--${n}`).trim();
  const key = read("bg") + read("c-code");
  if (inks && key === inksFor) return inks;
  const c = Object.fromEntries(NAMES.map((n) => [n, read(n)])) as Record<InkName, string>;
  inksFor = key;
  inks = {
    c,
    font: read("font") || "system-ui, sans-serif",
    stripes: pattern(c["c-quiet"], (x) => {
      x.lineWidth = 2.4;
      x.beginPath();
      x.moveTo(-2, 6);
      x.lineTo(6, -2);
      x.moveTo(2, 10);
      x.lineTo(10, 2);
      x.stroke();
    }),
    dots: pattern(c["c-quiet"], (x) => {
      x.beginPath();
      x.arc(2, 2, 1.5, 0, 7);
      x.arc(6, 6, 1.5, 0, 7);
      x.fill();
    }),
  };
  return inks;
}

/** As much of a name as fits. */
function clip(c: CanvasRenderingContext2D, text: string, w: number): string {
  if (c.measureText(text).width <= w) return text;
  let a = 0;
  let b = text.length;
  while (a < b) {
    const m = (a + b + 1) >> 1;
    if (c.measureText(text.slice(0, m) + "…").width <= w) a = m;
    else b = m - 1;
  }
  return a > 1 ? text.slice(0, a) + "…" : "";
}

// ---- what a selected symbol uses and what uses it

interface Around {
  uses: ReadonlyMap<number, { n: number }>;
  used: ReadonlyMap<number, { n: number }>;
  usesSymbols?: ReadonlySet<number>;
  usedSymbols?: ReadonlySet<number>;
}
// The last answer is kept, since a drag asks again for each frame.
let kept: { shown: Shown; i: number; around: Around } | null = null;

function aroundSymbol(cb: Codebase, shown: Shown, i: number): Around {
  if (kept && kept.shown === shown && kept.i === i) return kept.around;
  const collect = (links: Codebase["links"], end: "from" | "to") => {
    const files = new Map<number, { n: number }>();
    const symbols = new Set<number>();
    for (const e of links) {
      if (!shown.relation[e.relation] || !shown.sure[e.sure]) continue;
      const f = cb.fileOf(e[end]);
      if (!shown.file[f]) continue;
      files.set(f, { n: (files.get(f)?.n ?? 0) + 1 });
      if (e[end] >= 0) symbols.add(e[end]);
    }
    return { files, symbols };
  };
  const out = collect(cb.from[i]!, "to");
  const into = collect(cb.into[i]!, "from");
  const around = { uses: out.files, used: into.files, usesSymbols: out.symbols, usedSymbols: into.symbols };
  kept = { shown, i, around };
  return around;
}

/** The rows of symbols in as few rectangles as it takes: neighbours in a row become one, and so do full rows below each other. */
export function blocksOf(symbols: readonly Rect[]): Rect[] {
  const rows: Rect[] = [];
  for (const r of symbols) {
    const row = rows.at(-1);
    if (row && row.y === r.y && r.x - row.x - row.w < 3) row.w = r.x + r.w - row.x;
    else rows.push({ ...r, h: SYMBOL_H });
  }
  const blocks: Rect[] = [];
  for (const r of rows) {
    const block = blocks.at(-1);
    if (block && block.x === r.x && Math.abs(block.w - r.w) < 1 && Math.abs(block.y + block.h - r.y) < 1) block.h += r.h;
    else blocks.push(r);
  }
  return blocks;
}

type Tone = readonly [CanvasPattern | string, number];

/** Paints one frame. `labels` holds the numbered labels over the canvas, one element for each, with the file in `data-f`. */
export function drawMap(canvas: HTMLCanvasElement, labels: HTMLElement | null, cb: Codebase, layout: Layout, size: Size, camera: Camera, scene: Scene, hover: (Hit & { lamp?: boolean }) | null): void {
  const c = canvas.getContext("2d");
  if (!c) return;
  const { c: ink, stripes, dots, font } = inksOf();
  const { s } = camera;
  const X = (x: number) => (x - camera.x) * s;
  const Y = (y: number) => (y - camera.y) * s;
  const density = canvas.width / size.w;
  const { shown, symbols, colour, result, distance, chain, hop, ahead, pair, focus, selected, picking, read } = scene;
  const seen = (r: Rect, m = 0) => X(r.x + r.w) > -m && X(r.x) < size.w + m && Y(r.y + r.h) > -m && Y(r.y) < size.h + m;
  const round = (x: number, y: number, w: number, h: number, r: number) => {
    c.beginPath();
    // From far away a tile is thinner than the line around it.
    c.roundRect(x, y, Math.max(0, w), Math.max(0, h), Math.max(0, Math.min(r, w / 2, h / 2)));
  };
  const write = (weight: number, px: number) => {
    c.font = `${weight} ${px}px ${font}`;
  };

  c.setTransform(density, 0, 0, density, 0, 0);
  c.clearRect(0, 0, size.w, size.h);
  c.textBaseline = "middle";
  c.lineJoin = "round";

  const byCategory: Record<string, CanvasPattern | string> = {
    code: ink["c-code"],
    test: ink["c-test"],
    docs: ink["c-docs"],
    config: ink["c-quiet"],
    infra: c.createPattern(stripes, "repeat") ?? ink["c-quiet"],
    data: c.createPattern(dots, "repeat") ?? ink["c-quiet"],
  };
  const quiet = ink["c-quiet"];
  const focused = focus?.length ? new Set(focus) : null;
  const one = selected?.type === "file" ? selected.i : selected?.type === "symbol" ? cb.symbols[selected.i]!.file : null;
  const layerOn = selected?.type === "layer" ? selected.i : null;
  const around: Around | null =
    one === null || distance || chain ? null : selected!.type === "symbol" ? aroundSymbol(cb, shown, selected!.i) : { uses: shown.uses[one]!, used: shown.used[one]! };
  const inChain = chain ? new Set(chain) : null;
  const names = s * TILE_H >= 25;

  // ---- regions
  for (const l of cb.layers) {
    const r = layout.layer[l.i];
    if (!r || !seen(r)) continue;
    const on = layerOn === l.i || (hover?.type === "layer" && hover.i === l.i && !picking);
    round(X(r.x), Y(r.y), r.w * s, r.h * s, 10);
    c.fillStyle = ink.panel;
    c.fill();
    c.lineWidth = on ? 1.5 : 1;
    c.strokeStyle = layerOn === l.i ? ink.accent : on ? ink["border-strong"] : ink.border;
    c.stroke();
  }
  if (s * GROUP_HEAD > 7) {
    c.fillStyle = ink["surface-2"];
    c.globalAlpha = 0.55;
    for (const g of cb.groups) {
      const r = layout.group[g.i];
      if (!r || !seen(r)) continue;
      round(X(r.x), Y(r.y), r.w * s, r.h * s, 6);
      c.fill();
    }
    c.globalAlpha = 1;
  }

  // ---- files
  const own = (f: CodeFile): CanvasPattern | string => byCategory[f.category] ?? quiet;
  const tone = (f: CodeFile): Tone => {
    const i = f.i;
    if (result) {
      if (result.wrong === i) return [ink.danger, 1];
      if (result.right?.includes(i)) return [ink.accent, 1];
      if (result.right) return [quiet, 0.3];
    }
    if (distance) {
      const k = distance.get(i);
      return k === undefined ? [quiet, 0.22] : k === 0 ? [ink.accent, 1] : [ink.used, [0, 1, 0.55, 0.28][k] ?? 0.28];
    }
    if (chain && inChain) {
      if (!inChain.has(i)) return [quiet, 0.22];
      return [ink.accent, hop === undefined || hop === null || i === chain[hop] || i === chain[hop + 1] ? 1 : 0.45];
    }
    if (ahead) {
      const k = ahead.get(i);
      return k === undefined ? [quiet, 0.14] : k === 0 ? [ink.accent, 1] : [ink.uses, k === 1 ? 1 : k === 2 ? 0.62 : 0.34];
    }
    if (pair) return pair.on.has(i) ? [own(f), 1] : [quiet, f.layer === pair.a || f.layer === pair.b ? 0.3 : 0.14];
    if (focused) return focused.has(i) ? [own(f), 1] : [quiet, 0.24];
    if (around) return i === one ? [ink.accent, 1] : around.uses.has(i) ? [ink.uses, 1] : around.used.has(i) ? [ink.used, 1] : [quiet, 0.24];
    if (layerOn !== null && f.layer !== layerOn) return [quiet, 0.24];
    if (colour === "level") return f.level < 0 ? [quiet, 0.25] : [ink.accent, [0.25, 0.55, 1][f.level]!];
    if (colour === "age") return [ageOf(f) === 3 ? quiet : ink.accent, [1, 0.5, 0.2, 0.25][ageOf(f)]!];
    if (colour === "read") {
      const stops = cb.inTrail.get(i);
      return !stops ? [quiet, 0.25] : stops.some((id) => read?.has(id)) ? [ink.accent, 1] : [ink.accent, 0.35];
    }
    return [own(f), 1];
  };

  const named: [f: CodeFile, x: number, y: number, w: number, h: number, a: number][] = [];
  /** A corner costs time, and nobody sees one of less than a pixel. */
  const tile = (x: number, y: number, w: number, h: number, r: number) => {
    if (r < 0.7) return c.fillRect(x, y, w, h);
    round(x, y, w, h, r);
    c.fill();
  };
  const special = (i: number): string | null =>
    selected?.type === "symbol" && selected.i === i ? ink.accent : around?.usesSymbols?.has(i) ? ink.uses : around?.usedSymbols?.has(i) ? ink.used : null;
  /** From far away the rows of symbols run together: few blocks look the same, and keep a map of 50,000 symbols moving. */
  const paintBlocks = (f: CodeFile, colour: CanvasPattern | string, a: number) => {
    const seenHere = f.symbols.filter((q) => shown.symbol[q.i] && layout.symbol[q.i]);
    c.fillStyle = colour;
    c.globalAlpha = 0.87 * (0.42 * a + 0.03);
    for (const r of blocksOf(seenHere.map((q) => layout.symbol[q.i]!))) c.fillRect(X(r.x), Y(r.y), r.w * s, r.h * s);
    c.globalAlpha = 1;
    if (!around) return;
    for (const q of seenHere) {
      const mark = special(q.i);
      if (!mark) continue;
      const r = layout.symbol[q.i]!;
      c.fillStyle = mark;
      c.fillRect(X(r.x), Y(r.y), r.w * s, r.h * s);
    }
  };
  const paintSymbols = (f: CodeFile, colour: CanvasPattern | string, a: number) => {
    for (const q of f.symbols) {
      const r = layout.symbol[q.i];
      if (!r || !seen(r)) continue;
      const x = X(r.x);
      const y = Y(r.y);
      const w = r.w * s;
      const h = r.h * s;
      if (!shown.symbol[q.i]) {
        if (h <= 3) continue;
        round(x, y, w, h, 3);
        c.strokeStyle = ink.ghost;
        c.lineWidth = 1;
        c.stroke();
        continue;
      }
      const mark = special(q.i);
      c.fillStyle = mark ?? colour;
      c.globalAlpha = mark ? 1 : (h > 11 ? 0.18 : 0.42) * a + 0.03;
      tile(x, y, w, h, h < 4 ? 0 : 3);
      c.globalAlpha = 1;
      if (h > 14.5) {
        write(q.kind === "test" || q.kind === "unknown" ? 400 : 500, 13);
        c.fillStyle = mark ? ink.bg : a < 0.5 ? ink.faint : ink.text;
        c.fillText(clip(c, q.name, w - 10), x + 5, y + h / 2 + 0.5);
      }
    }
  };
  for (const f of cb.files) {
    const r = layout.file[f.i];
    if (!r || !seen(r)) continue;
    const x = X(r.x);
    const y = Y(r.y);
    const w = r.w * s;
    const h = r.h * s;
    const th = TILE_H * s;
    const corner = Math.min(5, th * 0.28);
    if (!shown.file[f.i] && !picking) {
      round(x + 0.5, y + 0.5, w - 1, h - 1, corner);
      c.strokeStyle = ink.ghost;
      c.lineWidth = 1;
      c.stroke();
      continue;
    }
    const [col, a] = tone(f);
    // The longer the file, the longer its bar.
    const long = Math.max(0.06, Math.sqrt(f.lines / cb.longest));
    c.globalAlpha = 0.2 * a + 0.04;
    c.fillStyle = col;
    tile(x, y, w, h, corner);
    c.globalAlpha = a;
    if (names) tile(x + 3, y + th - 5, Math.max(3, (w - 6) * long), 3, 1.5);
    else tile(x, y, Math.max(2.5, w * long), th, corner);
    c.globalAlpha = 1;
    if (names) named.push([f, x, y, w, th, a]);
    if (symbols) (SYMBOL_H * s < 2.2 ? paintBlocks : paintSymbols)(f, col, a);
  }

  // ---- links of what is selected
  const middle = (i: number): [number, number, number, number] | null => {
    const r = layout.file[i];
    return r ? [X(r.x + r.w / 2), Y(r.y + Math.min(r.h, TILE_H) / 2), r.w * s, TILE_H * s] : null;
  };
  const link = (a: number, b: number, col: string, w: number, alpha: number) => {
    const from = middle(a);
    const to = middle(b);
    if (!from || !to) return;
    const [x0, y0] = from;
    const [x1, y1, tw, th] = to;
    const dx = x1 - x0;
    const dy = y1 - y0;
    const far = Math.hypot(dx, dy) || 1;
    const bend = Math.min(60, far * 0.16);
    const cx = (x0 + x1) / 2 - (dy / far) * bend;
    const cy = (y0 + y1) / 2 + (dx / far) * bend;
    const ux = x1 - cx;
    const uy = y1 - cy;
    const u = Math.hypot(ux, uy) || 1;
    // The arrow ends at the edge of the tile.
    const cut = Math.min(u * 0.8, Math.min(tw / 2 / Math.max(0.01, Math.abs(ux / u)), th / 2 / Math.max(0.01, Math.abs(uy / u))) + 2);
    const ex = x1 - (ux / u) * cut;
    const ey = y1 - (uy / u) * cut;
    c.strokeStyle = c.fillStyle = col;
    c.globalAlpha = alpha;
    c.lineWidth = w;
    c.beginPath();
    c.moveTo(x0, y0);
    c.quadraticCurveTo(cx, cy, ex, ey);
    c.stroke();
    const angle = Math.atan2(uy, ux);
    const z = 4 + w * 1.4;
    c.beginPath();
    c.moveTo(ex, ey);
    c.lineTo(ex - Math.cos(angle - 0.45) * z, ey - Math.sin(angle - 0.45) * z);
    c.lineTo(ex - Math.cos(angle + 0.45) * z, ey - Math.sin(angle + 0.45) * z);
    c.fill();
    c.globalAlpha = 1;
  };
  if (around && one !== null) {
    const width = (n: number) => 1 + Math.min(2.2, Math.log2(n) * 0.45);
    const most = (m: ReadonlyMap<number, { n: number }>) => [...m].sort((a, b) => b[1].n - a[1].n).slice(0, 40);
    for (const [i, v] of most(around.used)) if (i !== one) link(i, one, ink.used, width(v.n), 0.6);
    for (const [i, v] of most(around.uses)) if (i !== one) link(one, i, ink.uses, width(v.n), 0.7);
  }
  if (chain) {
    for (let i = 1; i < chain.length; i++) {
      const whole = hop === undefined || hop === null;
      const now = whole || hop === i - 1;
      link(chain[i - 1]!, chain[i]!, ink.accent, now ? (whole ? 2.6 : 3.4) : 1.6, now ? 1 : 0.4);
    }
  }
  if (pair) for (const l of pair.lines) link(l.x, l.y, l.back ? ink.used : ink.uses, 1 + Math.min(2.6, Math.log2(l.n) * 0.5), 0.7);
  if (layerOn !== null) drawLayerLinks();

  function drawLayerLinks() {
    const at = layout.layer[layerOn!];
    if (!at) return;
    const sums = new Map<number, [uses: number, used: number]>();
    const add = (l: number, n: number, k: 0 | 1) => {
      const v = sums.get(l) ?? [0, 0];
      v[k] += n;
      sums.set(l, v);
    };
    for (const f of cb.files) {
      for (const [t, v] of shown.uses[f.i]!) {
        const to = cb.files[t]!.layer;
        if (f.layer === layerOn && to !== layerOn) add(to, v.n, 0);
        else if (to === layerOn && f.layer !== layerOn) add(f.layer, v.n, 1);
      }
    }
    const centre = (r: Rect) => [X(r.x + r.w / 2), Y(r.y + r.h / 2)] as const;
    const [x0, y0] = centre(at);
    for (const [l, [out, into]] of sums) {
      const r = layout.layer[l];
      if (!r) continue;
      const [x1, y1] = centre(r);
      const n = Math.max(out, into);
      const col = out >= into ? ink.uses : ink.used;
      c!.strokeStyle = col;
      c!.lineWidth = 1.5 + Math.min(5, Math.log2(n + 1) * 0.5);
      c!.globalAlpha = 0.8;
      c!.beginPath();
      c!.moveTo(x0, y0);
      c!.quadraticCurveTo((x0 + x1) / 2 + (y1 - y0) * 0.12, (y0 + y1) / 2, x1, y1);
      c!.stroke();
      c!.globalAlpha = 1;
      write(600, 13);
      const t = n.toLocaleString("en");
      const w = c!.measureText(t).width + 14;
      round(x1 - w / 2, y1 - 12, w, 24, 12);
      c!.fillStyle = ink.surface;
      c!.fill();
      c!.strokeStyle = col;
      c!.lineWidth = 1.5;
      c!.stroke();
      c!.fillStyle = ink.text;
      c!.textAlign = "center";
      c!.fillText(t, x1, y1 + 0.5);
      c!.textAlign = "left";
    }
  }

  // ---- names, then outlines, then titles
  write(500, 13);
  for (const [f, x, y, w, h, a] of named) {
    c.fillStyle = a < 0.4 ? ink.faint : ink.text;
    c.fillText(clip(c, f.tile, w - 14), x + 7, y + h / 2 - 1);
  }
  const ring = (i: number, col: string, w: number) => {
    const r = layout.file[i];
    if (!r) return;
    round(X(r.x) - 2, Y(r.y) - 2, r.w * s + 4, (symbols ? r.h : TILE_H) * s + 4, 6);
    c.strokeStyle = col;
    c.lineWidth = w;
    c.stroke();
  };
  if (focused) for (const i of focused) ring(i, ink.accent, 2);
  if (one !== null) ring(one, ink.accent, 2.5);
  if (ahead) for (const [i, k] of ahead) if (k === 0) ring(i, ink.accent, 2.5);
  if (chain) for (const i of chain) ring(i, ink.accent, 2);
  if (result) {
    for (const i of result.right ?? []) ring(i, ink.accent, 2.5);
    if (result.wrong !== null) ring(result.wrong, ink.danger, 2.5);
  }
  if (hover?.type === "file") ring(hover.i, ink.text, hover.lamp ? 3 : 1.5);
  if (names) {
    write(500, 13);
    c.fillStyle = ink.muted;
    for (const g of cb.groups) {
      const r = layout.group[g.i];
      if (r && seen(r)) c.fillText(clip(c, g.title, r.w * s - 14), X(r.x) + 7, Y(r.y) + (GROUP_HEAD * s) / 2 + 2);
    }
  }
  const dimmed = !!(focused || around || distance || chain || ahead);
  for (const l of cb.layers) {
    const r = layout.layer[l.i];
    if (!r || !seen(r, -20)) continue;
    const x = X(r.x);
    const y = Y(r.y);
    const w = r.w * s;
    const n = l.files.filter((f) => shown.file[f.i]).length;
    const all = l.files.length.toLocaleString("en");
    const number = n === l.files.length ? all : `${n.toLocaleString("en")} of ${all}`;
    write(600, 14);
    const title = clip(c, l.title, w - 26 - (w > 150 ? 34 : 0));
    const tw = c.measureText(title).width;
    write(400, 13);
    const full = tw + 8 + c.measureText(number).width;
    // The title stays in view while its layer is.
    const middleY = y + (layout.head * s) / 2 + 1;
    const tx = Math.max(x + 12, Math.min(12, x + w - full - 12));
    const ty = Math.max(middleY, Math.min(20, y + r.h * s - 16));
    const stuck = ty > middleY + 1;
    if (stuck || tx > x + 13) {
      round(tx - 8, ty - 13, full + 16, 26, 8);
      c.fillStyle = ink.surface;
      c.globalAlpha = 0.94;
      c.fill();
      c.globalAlpha = 1;
      c.strokeStyle = ink.border;
      c.lineWidth = 1;
      c.stroke();
    }
    write(600, 14);
    c.fillStyle = (dimmed || (pair && l.i !== pair.a && l.i !== pair.b)) && !stuck ? ink.muted : ink.text;
    c.fillText(title, tx, ty);
    write(400, 13);
    c.fillStyle = ink.faint;
    if (tx + full < x + w - 4) c.fillText(number, tx + tw + 8, ty);
  }

  if (labels) placeLabels(labels, layout, size, X, Y, s);
}

/** Puts each label beside its file, where it covers no other one. */
function placeLabels(labels: HTMLElement, layout: Layout, size: Size, X: (x: number) => number, Y: (y: number) => number, s: number): void {
  const placed: [number, number, number, number][] = [];
  for (const el of labels.children as HTMLCollectionOf<HTMLElement>) {
    const r = layout.file[Number(el.dataset.f)];
    if (!r) {
      el.style.visibility = "hidden";
      continue;
    }
    const left = X(r.x);
    const right = X(r.x + r.w);
    const middle = X(r.x + r.w / 2);
    const top = Y(r.y);
    const bottom = top + TILE_H * s;
    const w = el.offsetWidth;
    const h = el.offsetHeight;
    const beside = (top + bottom) / 2 - h / 2;
    const spots = [
      [left - 6, bottom + 5],
      [right + 7, beside],
      [left - w - 7, beside],
      [left - 6, top - h - 5],
      [middle - w / 2, bottom + 36],
      [middle - w / 2, top - h - 36],
      [right + 7, bottom + 24],
      [left - w - 7, bottom + 24],
    ] as const;
    let best: readonly [number, number] = spots[0];
    let least = Infinity;
    spots.forEach(([x, y], k) => {
      const x0 = Math.max(6, Math.min(size.w - w - 6, x));
      const y0 = Math.max(6, Math.min(size.h - h - 6, y));
      let cost = k * 2 + Math.abs(x0 - x) + Math.abs(y0 - y);
      for (const [bx, by, bw, bh] of placed) if (x0 < bx + bw + 4 && x0 + w + 4 > bx && y0 < by + bh + 3 && y0 + h + 3 > by) cost += 400;
      if (cost < least) {
        least = cost;
        best = [x0, y0];
      }
    });
    const away = middle < -40 || middle > size.w + 40 || bottom < -40 || top > size.h + 40;
    el.style.visibility = away ? "hidden" : "visible";
    el.style.transform = `translate(${best[0]}px, ${best[1]}px)`;
    placed.push([best[0], best[1], w, h]);
  }
}
