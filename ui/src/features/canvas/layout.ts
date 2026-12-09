// The canvas layout: a pure function of the boxes and edges, so the same level
// always gets the same positions, and it can run in a worker unchanged.
//
// Connected boxes are laid out by dagre from left to right; boxes with no edge
// are packed in a grid; the groups are then packed in rows to roughly the
// canvas aspect ratio. Containers are laid out inside first, then placed as one
// box. Sizes are fixed (see `CARD`), so nothing is measured in the DOM.
import dagre from "@dagrejs/dagre";

/** Card size in canvas pixels. */
export const CARD = { width: 256, height: 124 } as const;
/** A card inside a container: name and kind only. */
export const CHIP = { width: 216, height: 56 } as const;
/** Space inside a container: around the cards, and the header above them. */
export const CONTAINER = { pad: 16, header: 56 } as const;

export interface Size {
  width: number;
  height: number;
}

export interface LayoutEdge {
  source: string;
  target: string;
}

/** One box to place. A box with `inner` is a container: its cards are laid out inside it. */
export interface LayoutBox {
  id: string;
  /** Ignored for a container, whose size follows its contents. */
  width: number;
  height: number;
  inner?: { boxes: LayoutBox[]; edges: LayoutEdge[] };
}

export interface LayoutInput {
  boxes: LayoutBox[];
  edges: LayoutEdge[];
  /** Width over height of the area the result should fill; 1.6 when not given. */
  aspect?: number;
}

/** Which way a group's edges run: left to right, or top to bottom. */
export type Direction = "LR" | "TB";

export interface Placed {
  x: number;
  y: number;
  width: number;
  height: number;
  /** Which way the edges of the box's group run, so they leave and enter on the right sides. */
  dir: Direction;
  /** The container this box sits in; `x` and `y` are then relative to it. */
  parent?: string;
}

export interface LayoutResult {
  /** Every box, containers first, then their contents. */
  placed: Record<string, Placed>;
  width: number;
  height: number;
}

interface Spacing {
  /** Between boxes of one rank (vertical, since ranks run left to right). */
  nodesep: number;
  /** Between ranks. */
  ranksep: number;
  /** Between groups when they are packed. */
  gap: number;
}

const OUTER: Spacing = { nodesep: 36, ranksep: 96, gap: 72 };
const INNER: Spacing = { nodesep: 20, ranksep: 64, gap: 24 };

/**
 * Lay out a level: containers inside first, then everything at the top.
 * Inside a container the cards sit in a compact grid in the order of the flow
 * (dagre's ranks), so a long chain does not make the box tall; at the top,
 * dagre places connected boxes and a grid takes the rest.
 */
export function layoutLevel(input: LayoutInput): LayoutResult {
  const aspect = input.aspect && input.aspect > 0 ? input.aspect : 1.6;
  const placed: Record<string, Placed> = {};
  const inner: Record<string, Arranged> = {};
  const sized: SizedBox[] = input.boxes.map((b) => {
    if (!b.inner || b.inner.boxes.length === 0) return { id: b.id, width: b.width, height: b.height };
    const kids = b.inner.boxes.map((k) => ({ id: k.id, width: k.width, height: k.height }));
    const got = rankGrid(kids, b.inner.edges, INNER);
    inner[b.id] = got;
    return {
      id: b.id,
      width: Math.max(got.width + 2 * CONTAINER.pad, CARD.width + 2 * CONTAINER.pad + 64),
      height: got.height + CONTAINER.header + CONTAINER.pad,
    };
  });
  const top = arrange(sized, input.edges, OUTER, aspect);
  for (const b of sized) {
    const p = top.positions[b.id]!;
    placed[b.id] = { x: p.x, y: p.y, width: b.width, height: b.height, dir: top.dirs[b.id] ?? "LR" };
  }
  for (const b of input.boxes) {
    const got = inner[b.id];
    if (!got || !b.inner) continue;
    for (const k of b.inner.boxes) {
      const p = got.positions[k.id]!;
      placed[k.id] = {
        x: p.x + CONTAINER.pad,
        y: p.y + CONTAINER.header,
        width: k.width,
        height: k.height,
        dir: got.dirs[k.id] ?? "LR",
        parent: b.id,
      };
    }
  }
  return { placed, width: top.width, height: top.height };
}

interface SizedBox {
  id: string;
  width: number;
  height: number;
}

interface Point {
  x: number;
  y: number;
}

interface Arranged {
  /** Top-left corners, from (0, 0). */
  positions: Record<string, Point>;
  dirs: Record<string, Direction>;
  width: number;
  height: number;
}

/** A group of boxes laid out together, to be packed with the others. */
interface Group {
  positions: Record<string, Point>;
  dir: Direction;
  width: number;
  height: number;
  /** For a stable order: the number of boxes, then the first box's index. */
  size: number;
  first: number;
}

/** Place boxes: dagre for each connected group, a grid for the loose ones, then pack the groups. */
export function arrange(boxes: readonly SizedBox[], edges: readonly LayoutEdge[], sp: Spacing = OUTER, aspect = 1.6): Arranged {
  if (boxes.length === 0) return { positions: {}, dirs: {}, width: 0, height: 0 };
  const index = new Map(boxes.map((b, i) => [b.id, i]));
  // One edge per pair, in input order: dagre's result depends on the order it is fed.
  const seen = new Set<string>();
  const links: [number, number][] = [];
  for (const e of edges) {
    const s = index.get(e.source);
    const t = index.get(e.target);
    if (s === undefined || t === undefined || s === t) continue;
    const key = `${s}>${t}`;
    if (seen.has(key)) continue;
    seen.add(key);
    links.push([s, t]);
  }

  const parent = boxes.map((_, i) => i);
  const find = (i: number): number => {
    while (parent[i] !== i) {
      parent[i] = parent[parent[i]!]!;
      i = parent[i]!;
    }
    return i;
  };
  for (const [s, t] of links) {
    const a = find(s);
    const b = find(t);
    if (a !== b) parent[Math.max(a, b)] = Math.min(a, b);
  }
  const members = new Map<number, number[]>();
  boxes.forEach((_, i) => {
    const r = find(i);
    const list = members.get(r);
    if (list) list.push(i);
    else members.set(r, [i]);
  });

  const groups: Group[] = [];
  const loose: number[] = [];
  for (const [root, list] of members) {
    if (list.length === 1) {
      loose.push(list[0]!);
      continue;
    }
    const inGroup = new Set(list);
    const gb = list.map((i) => boxes[i]!);
    const ge = links.filter(([s]) => inGroup.has(s)).map(([s, t]): [string, string] => [boxes[s]!.id, boxes[t]!.id]);
    // Left to right (wrapped into bands when the flow is long) or top to bottom:
    // keep the one that would show the cards largest on a screen of this aspect.
    const lr = dagreGroup(gb, ge, sp, "LR");
    const tb = dagreGroup(gb, ge, sp, "TB");
    // A straight flow reads best: top to bottom must gain a little, wrapping a lot.
    let best = fitScale(tb, aspect) > fitScale(lr, aspect) * 1.05 ? tb : lr;
    for (const c of wrapBands(lr, gb, sp)) if (fitScale(c, aspect) > fitScale(best, aspect) * 1.3) best = c;
    groups.push({ ...best, size: list.length, first: root });
  }
  const lb = loose.map((i) => boxes[i]!);
  if (lb.length && lb.every((b) => b.width === lb[0]!.width && b.height === lb[0]!.height)) {
    // Cards of one size: a tidy grid.
    groups.push({ ...grid(lb, sp, aspect), dir: "LR", size: 0, first: loose[0]! });
  } else {
    // Mixed sizes (containers among cards): each is packed on its own.
    for (const i of loose) {
      const b = boxes[i]!;
      groups.push({ positions: { [b.id]: { x: 0, y: 0 } }, dir: "LR", width: b.width, height: b.height, size: 0, first: i });
    }
  }
  // Largest groups first, the loose cards last; equal groups keep their input order.
  groups.sort((a, b) => (b.size || -1) - (a.size || -1) || a.first - b.first);
  return pack(groups, sp.gap, aspect);
}

/** How large a box of this size would be drawn on a unit-high screen of this aspect. */
function fitScale(g: { width: number; height: number }, aspect: number): number {
  return Math.min(aspect / Math.max(1, g.width), 1 / Math.max(1, g.height));
}

function dagreGroup(
  boxes: readonly SizedBox[],
  edges: readonly [string, string][],
  sp: Spacing,
  dir: Direction,
): Omit<Group, "size" | "first"> {
  const g = new dagre.graphlib.Graph({ multigraph: false, compound: false });
  // Ranks are closer top to bottom: cards are wider than tall.
  const ranksep = dir === "LR" ? sp.ranksep : Math.round(sp.ranksep * 0.6);
  g.setGraph({ rankdir: dir, nodesep: dir === "LR" ? sp.nodesep : sp.nodesep * 1.5, ranksep, marginx: 0, marginy: 0 });
  g.setDefaultEdgeLabel(() => ({}));
  for (const b of boxes) g.setNode(b.id, { width: b.width, height: b.height });
  for (const [s, t] of edges) g.setEdge(s, t);
  dagre.layout(g);
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  const centre: Record<string, Point> = {};
  for (const b of boxes) {
    const n = g.node(b.id);
    centre[b.id] = { x: n.x, y: n.y };
    minX = Math.min(minX, n.x - b.width / 2);
    minY = Math.min(minY, n.y - b.height / 2);
    maxX = Math.max(maxX, n.x + b.width / 2);
    maxY = Math.max(maxY, n.y + b.height / 2);
  }
  const positions: Record<string, Point> = {};
  for (const b of boxes) {
    const c = centre[b.id]!;
    positions[b.id] = { x: round(c.x - b.width / 2 - minX), y: round(c.y - b.height / 2 - minY) };
  }
  return { positions, dir, width: round(maxX - minX), height: round(maxY - minY) };
}

/**
 * A left-to-right layout cut into bands of `k` ranks, stacked top to bottom, for
 * every `k` that makes fewer bands than ranks. A long chain then reads like
 * lines of text instead of running off the side of the screen.
 */
function wrapBands(g: Omit<Group, "size" | "first">, boxes: readonly SizedBox[], sp: Spacing): Omit<Group, "size" | "first">[] {
  const size = new Map(boxes.map((b) => [b.id, b]));
  // Ranks by the left edge dagre gave them; a rank's boxes share its centre.
  const centres = [...new Set(boxes.map((b) => round(g.positions[b.id]!.x + b.width / 2)))].sort((a, b) => a - b);
  const rankOf = new Map(boxes.map((b) => [b.id, centres.indexOf(round(g.positions[b.id]!.x + b.width / 2))]));
  const out: Omit<Group, "size" | "first">[] = [];
  for (let k = 1; k < centres.length; k++) {
    const bands = Math.ceil(centres.length / k);
    const positions: Record<string, Point> = {};
    let y = 0;
    let width = 0;
    for (let band = 0; band < bands; band++) {
      const ids = boxes.filter((b) => Math.floor(rankOf.get(b.id)! / k) === band).map((b) => b.id);
      if (!ids.length) continue;
      const left = Math.min(...ids.map((id) => g.positions[id]!.x));
      const top = Math.min(...ids.map((id) => g.positions[id]!.y));
      let bottom = 0;
      for (const id of ids) {
        const p = g.positions[id]!;
        const b = size.get(id)!;
        positions[id] = { x: round(p.x - left), y: round(p.y - top + y) };
        width = Math.max(width, p.x - left + b.width);
        bottom = Math.max(bottom, p.y - top + b.height);
      }
      y += bottom + sp.ranksep * 0.6;
    }
    out.push({ positions, dir: "LR", width: round(width), height: round(y - sp.ranksep * 0.6) });
  }
  return out;
}

/** At most this many columns of cards inside a container. */
const MAX_COLS = 4;

/**
 * Cards in a grid, in the order of the flow: connected cards by dagre's rank,
 * then by their place in the rank; loose cards after them in input order.
 */
export function rankGrid(boxes: readonly SizedBox[], edges: readonly LayoutEdge[], sp: Spacing = INNER): Arranged {
  if (boxes.length === 0) return { positions: {}, dirs: {}, width: 0, height: 0 };
  const flow = arrange(boxes, edges, sp, 1);
  const linked = new Set<string>();
  for (const e of edges) {
    if (e.source !== e.target) {
      linked.add(e.source);
      linked.add(e.target);
    }
  }
  const order = boxes
    .map((b, i) => ({ b, i, linked: linked.has(b.id), p: flow.positions[b.id]! }))
    .sort((a, b) => {
      if (a.linked !== b.linked) return a.linked ? -1 : 1;
      if (!a.linked) return a.i - b.i;
      const ra = flow.dirs[a.b.id] === "TB" ? a.p.y : a.p.x;
      const rb = flow.dirs[b.b.id] === "TB" ? b.p.y : b.p.x;
      const oa = flow.dirs[a.b.id] === "TB" ? a.p.x : a.p.y;
      const ob = flow.dirs[b.b.id] === "TB" ? b.p.x : b.p.y;
      return ra - rb || oa - ob || a.i - b.i;
    })
    .map((x) => x.b);
  const cellW = Math.max(...boxes.map((b) => b.width));
  const cellH = Math.max(...boxes.map((b) => b.height));
  const cols = Math.max(1, Math.min(MAX_COLS, boxes.length, Math.round(Math.sqrt((3 * boxes.length * (cellH + sp.nodesep)) / (cellW + sp.nodesep)))));
  const gapX = sp.gap + 8;
  const gapY = sp.nodesep;
  const positions: Record<string, Point> = {};
  const dirs: Record<string, Direction> = {};
  order.forEach((b, i) => {
    positions[b.id] = { x: (i % cols) * (cellW + gapX), y: Math.floor(i / cols) * (cellH + gapY) };
    dirs[b.id] = "LR";
  });
  const rows = Math.ceil(boxes.length / cols);
  return { positions, dirs, width: cols * cellW + (cols - 1) * gapX, height: rows * cellH + (rows - 1) * gapY };
}

/** Loose boxes in rows, row by row in input order, about `aspect` wide. */
function grid(boxes: readonly SizedBox[], sp: Spacing, aspect: number): Omit<Group, "size" | "first" | "dir"> {
  const cellW = Math.max(...boxes.map((b) => b.width));
  const cellH = Math.max(...boxes.map((b) => b.height));
  const gapX = sp.nodesep;
  const gapY = sp.nodesep;
  // Columns such that cols * cellW is about aspect times rows * cellH.
  const cols = Math.max(1, Math.min(boxes.length, Math.round(Math.sqrt((boxes.length * aspect * (cellH + gapY)) / (cellW + gapX)))));
  const rows = Math.ceil(boxes.length / cols);
  const positions: Record<string, Point> = {};
  boxes.forEach((b, i) => {
    positions[b.id] = { x: (i % cols) * (cellW + gapX), y: Math.floor(i / cols) * (cellH + gapY) };
  });
  return { positions, width: cols * cellW + (cols - 1) * gapX, height: rows * cellH + (rows - 1) * gapY };
}

/**
 * Pack the groups no wider than a limit. Several limits are tried; the one that
 * would show the result largest on a screen of `aspect` wins (the narrower on a tie).
 */
function pack(groups: readonly Group[], gap: number, aspect: number): Arranged {
  const area = groups.reduce((n, g) => n + (g.width + gap) * (g.height + gap), 0);
  const widest = Math.max(...groups.map((g) => g.width));
  const limits = new Set([widest, Math.sqrt(area * aspect)]);
  let run = 0;
  for (const g of groups) {
    run += (run ? gap : 0) + g.width;
    limits.add(run);
  }
  // And a spread between the widest group and everything in one row.
  for (let i = 1; i < 16; i++) limits.add(widest + ((run - widest) * i) / 16);
  let best: Arranged | null = null;
  for (const limit of [...limits].filter((l) => l >= widest).sort((a, b) => a - b)) {
    const got = shelves(groups, gap, limit);
    if (!best || fitScale(got, aspect) > fitScale(best, aspect) * 1.0001) best = got;
  }
  return best!;
}

/**
 * Skyline packing: each group goes where its top would be highest (then
 * leftmost) without crossing the width limit, so short boxes fill the space
 * beside tall ones.
 */
function shelves(groups: readonly Group[], gap: number, limit: number): Arranged {
  const positions: Record<string, Point> = {};
  const dirs: Record<string, Direction> = {};
  // The skyline: segments of [x, x + w) at height y, left to right, covering [0, ∞).
  let sky: { x: number; w: number; y: number }[] = [{ x: 0, w: Infinity, y: 0 }];
  let width = 0;
  let height = 0;
  for (const g of groups) {
    const w = g.width + gap;
    let best: { x: number; y: number } | null = null;
    for (const seg of sky) {
      const x = seg.x;
      if (x > 0 && x + g.width > limit + 0.5) continue;
      let y = 0;
      for (const o of sky) if (o.x < x + w && o.x + o.w > x) y = Math.max(y, o.y);
      if (!best || y < best.y - 0.5) best = { x, y };
    }
    const at = best ?? { x: 0, y: Math.max(...sky.map((o) => o.y)) };
    for (const id of Object.keys(g.positions)) {
      dirs[id] = g.dir;
      const p = g.positions[id]!;
      positions[id] = { x: round(p.x + at.x), y: round(p.y + at.y) };
    }
    width = Math.max(width, at.x + g.width);
    height = Math.max(height, at.y + g.height);
    // Raise the skyline over [at.x, at.x + w).
    const top = at.y + g.height + gap;
    const next: typeof sky = [];
    for (const o of sky) {
      const end = o.x + o.w;
      if (end <= at.x || o.x >= at.x + w) {
        next.push(o);
        continue;
      }
      if (o.x < at.x) next.push({ x: o.x, w: at.x - o.x, y: o.y });
      if (end > at.x + w) next.push({ x: at.x + w, w: end - (at.x + w), y: o.y });
    }
    next.push({ x: at.x, w, y: top });
    next.sort((a, b) => a.x - b.x);
    // Merge neighbours at the same height.
    sky = [];
    for (const o of next) {
      const last = sky.at(-1);
      if (last && Math.abs(last.y - o.y) < 0.5 && Math.abs(last.x + last.w - o.x) < 0.5) last.w += o.w;
      else sky.push({ ...o });
    }
  }
  return { positions, dirs, width: round(width), height: round(height) };
}

function round(v: number): number {
  return Math.round(v * 100) / 100;
}

/** How many cards a layout input holds, containers' contents included. */
export function cardCount(input: LayoutInput): number {
  return input.boxes.reduce((n, b) => n + (b.inner?.boxes.length ? b.inner.boxes.length : 1), 0);
}
