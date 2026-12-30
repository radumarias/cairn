/** Where the parts of a stack stand and how the arrows run: users above what they use, arrows between the boxes. */
import type { Schemas } from "../../../api/client";

export interface Point {
  x: number;
  y: number;
}
export interface StackPlan {
  rows: string[][];
  /** The arrows drawn. One that follows from others is left out. */
  edges: [string, string][];
  /** What each part uses, and what uses it, directly. */
  uses: Map<string, string[]>;
  users: Map<string, string[]>;
}

const all = <K, V>(m: Map<K, V[]>, k: K): V[] => m.get(k) ?? [];

export function planStack(stack: Pick<Schemas["Stack"], "parts" | "uses">): StackPlan {
  const ids = stack.parts.map((p) => p.id);
  const uses = new Map<string, string[]>(ids.map((i) => [i, []]));
  const users = new Map<string, string[]>(ids.map((i) => [i, []]));
  for (const { from, to } of stack.uses) {
    if (!uses.has(from) || !uses.has(to)) continue;
    all(uses, from).push(to);
    all(users, to).push(from);
  }
  // A part stands one row under the lowest of its users.
  const depth = new Map<string, number>();
  const depthOf = (i: string, seen: readonly string[] = []): number => {
    const had = depth.get(i);
    if (had !== undefined) return had;
    const d = seen.includes(i) ? 0 : Math.max(-1, ...all(users, i).map((u) => depthOf(u, [...seen, i]))) + 1;
    depth.set(i, d);
    return d;
  };
  const sparse: string[][] = [];
  for (const i of ids) (sparse[depthOf(i)] ??= []).push(i);
  const rows = sparse.filter(Boolean);
  // Neighbours in a row are ordered by where their users stand.
  const place = (u: string) => {
    for (const r of rows) {
      const j = r.indexOf(u);
      if (j >= 0) return (j + 0.5) / r.length;
    }
    return 0.5;
  };
  for (let k = 0; k < 4; k++) {
    for (const r of rows.slice(1)) {
      const at = new Map(r.map((x) => [x, all(users, x).length ? all(users, x).reduce((n, u) => n + place(u), 0) / all(users, x).length : 0.5]));
      r.sort((a, b) => at.get(a)! - at.get(b)! || ids.indexOf(a) - ids.indexOf(b));
    }
  }
  /** What a part leads to without going through `but`. */
  const reach = (a: string, but: string) => {
    const found = new Set<string>();
    const queue = [...all(uses, a)];
    for (let x = queue.pop(); x !== undefined; x = queue.pop()) {
      if (x === but || found.has(x)) continue;
      found.add(x);
      queue.push(...all(uses, x));
    }
    return found;
  };
  const edges = ids.flatMap((a) => {
    const beyond = new Map(all(uses, a).map((b) => [b, reach(b, a)]));
    return (
      [...beyond.keys()]
        // Two in a circle follow from each other: neither may leave out the other.
        .filter((b) => ![...beyond].some(([c, found]) => c !== b && found.has(b) && !beyond.get(b)!.has(c)))
        .map((b): [string, string] => [a, b])
    );
  });
  return { rows, edges, uses, users };
}

/** The least width of a box that still says what its part does, and the least space beside it. */
const BOX = 124;
const BESIDE = 20;

/** `plan` with the rows that are too long for the width broken into several of about the same length. */
export function wrapStack(plan: StackPlan, w: number): StackPlan {
  const most = Math.max(1, Math.floor((w - 20 + BESIDE) / (BOX + BESIDE)));
  if (w <= 0 || plan.rows.every((r) => r.length <= most)) return plan;
  const rows = plan.rows.flatMap((r) => {
    const n = Math.ceil(r.length / most);
    return Array.from({ length: n }, (_, i) => r.slice(Math.round((i * r.length) / n), Math.round(((i + 1) * r.length) / n)));
  });
  return { ...plan, rows };
}

export interface StackLayout {
  at: Map<string, Point>;
  w: number;
  h: number;
  /** The width and the height of the whole drawing. */
  width: number;
  height: number;
}

export function placeStack(plan: StackPlan, w: number, h: number): StackLayout {
  const most = Math.max(1, ...plan.rows.map((r) => r.length));
  const box = Math.min(200, (w - 20 - (most - 1) * BESIDE) / most);
  const high = 72;
  const n = plan.rows.length;
  const gap = Math.max(26, Math.min(74, (h - 40 - n * high) / Math.max(1, n - 1)));
  const top = Math.max(20, (h - n * high - (n - 1) * gap) / 2);
  const at = new Map<string, Point>();
  plan.rows.forEach((r, i) =>
    r.forEach((id, j) => {
      const span = Math.min(w - 20, r.length * (box + 44) - 44 + (r.length > 1 ? 40 : 0));
      const x = r.length === 1 ? w / 2 - box / 2 : (w - span) / 2 + (j * (span - box)) / (r.length - 1);
      at.set(id, { x, y: top + i * (high + gap) });
    }),
  );
  return { at, w: box, h: high, width: w, height: Math.max(h, top + n * (high + gap)) };
}

export interface Wire extends Point {
  from: string;
  to: string;
  d: string;
  /** Whether it points up: its user stands lower than what it uses, as in a circle. */
  up: boolean;
}

/** The arrows. One that passes a row goes through a gap between its boxes; those that share a box get a place each. */
export function wireStack(plan: StackPlan, { at, w, h, width }: StackLayout): Wire[] {
  const rowOf = new Map(plan.rows.flatMap((r, i) => r.map((id) => [id, i] as const)));
  const lines = plan.edges.map(([from, to]) => {
    // Every line is laid from its upper box down, also when its arrow points up.
    const up = rowOf.get(from)! > rowOf.get(to)!;
    const [a, b] = up ? [to, from] : [from, to];
    const A = at.get(a)!;
    const B = at.get(b)!;
    const x0 = A.x + w / 2;
    const x1 = B.x + w / 2;
    const via: [x: number, top: number, bottom: number][] = [];
    const first = rowOf.get(a)!;
    const last = rowOf.get(b)!;
    let before = x0;
    for (let r = first + 1; r < last; r++) {
      const want = x0 + ((x1 - x0) * (r - first)) / (last - first);
      const boxes = plan.rows[r]!.map((id) => at.get(id)!.x).sort((p, q) => p - q);
      const gaps = [boxes[0]! - 14];
      boxes.forEach((x, i) => {
        const next = boxes[i + 1];
        if (next === undefined) gaps.push(x + w + 14);
        else if (next - x - w > 16) gaps.push((x + w + next) / 2);
      });
      const cost = (x: number) => Math.abs(x - want) + Math.abs(x - before) * 0.5;
      const blocked = boxes.some((x) => want > x - 10 && want < x + w + 10);
      const inside = gaps.filter((x) => x > 2 && x < width - 2);
      const x = blocked ? (inside.length ? inside : gaps).sort((p, q) => cost(p) - cost(q))[0]! : want;
      const y = at.get(plan.rows[r]![0]!)!.y;
      via.push([x, y - 4, y + h + 4]);
      before = x;
    }
    return { from, to, up, upper: a, lower: b, x0, x1, via, near: via[0]?.[0] ?? x1, far: via.at(-1)?.[0] ?? x0 };
  });
  const spread = (end: "upper" | "lower", toward: "near" | "far", x: "x0" | "x1") => {
    const by = new Map<string, typeof lines>();
    for (const l of lines) by.set(l[end], [...(by.get(l[end]) ?? []), l]);
    for (const list of by.values()) {
      list.sort((p, q) => p[toward] - q[toward]);
      list.forEach((l, k) => (l[x] += (k - (list.length - 1) / 2) * Math.min(24, (w - 40) / list.length)));
    }
  };
  spread("upper", "near", "x0");
  spread("lower", "far", "x1");
  return lines.map((l) => {
    let x = l.x0;
    const start = at.get(l.upper)!.y + h + (l.up ? 3 : 0);
    let y = start;
    let d = `M${x} ${y}`;
    const to = (nx: number, ny: number) => {
      const m = Math.max(12, (ny - y) * 0.5);
      d += `C${x} ${y + m} ${nx} ${ny - m} ${nx} ${ny}`;
      x = nx;
      y = ny;
    };
    for (const [vx, y0, y1] of l.via) {
      to(vx, y0);
      d += `L${vx} ${y1}`;
      y = y1;
    }
    const end = at.get(l.lower)!.y - (l.up ? 0 : 3);
    to(l.x1, end);
    return { from: l.from, to: l.to, d, up: l.up, x: l.up ? l.x0 : l.x1, y: l.up ? start : end };
  });
}
