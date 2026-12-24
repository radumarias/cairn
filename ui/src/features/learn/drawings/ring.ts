/** The big picture held against the code: what the graph has between every two of its boxes. */
import type { Codebase, Place } from "../../../lib/atlas/codebase";
import { lineOf } from "../../../lib/atlas/codebase";

/** The links that lead from one box to another. */
export interface Way {
  from: string;
  to: string;
  n: number;
  /** How many of each relation, the most common first. */
  relations: [name: string, n: number][];
  /** A few places to look at: calls first, one for a file. */
  first: Place[];
}
/** `both`: drawn and in the code. `code`: only in the code. `why`: only drawn, with a reason. `touch`: the boxes touch, and nothing links them. */
export type Kind = "both" | "code" | "why" | "touch";
export interface Pair {
  id: string;
  a: string;
  b: string;
  n: number;
  /** Whether the picture shows the two together: they touch, or an arrow joins them. */
  drawn: boolean;
  why?: string;
  kind: Kind;
  ways: Way[];
}

export const pairId = (a: string, b: string): string => [a, b].sort().join(" ");

/** The box that a file belongs to: the longest of the paths that its name starts with. */
function homes(cb: Codebase): (string | null)[] {
  const paths = (cb.trail.picture?.boxes ?? []).flatMap((b) => b.paths.map((path) => ({ id: b.id, path }))).sort((x, y) => y.path.length - x.path.length);
  return cb.files.map((f) => (f.category === "test" ? null : (paths.find((p) => f.path.startsWith(p.path))?.id ?? null)));
}

const RANK: Record<string, number> = { Calls: 0, "Uses a type": 1, Imports: 2 };

const kept = new WeakMap<Codebase, Pair[]>();

/** Every pair of boxes with something between them, the most links first. */
export function compare(cb: Codebase): Pair[] {
  const had = kept.get(cb);
  if (had) return had;
  const picture = cb.trail.picture;
  if (!picture) return [];
  const home = homes(cb);
  const pairs = new Map<string, Omit<Pair, "kind" | "ways"> & { ways: Map<string, { n: number; relations: Map<string, number>; first: { rank: number; place: Place }[] }> }>();
  const between = (a: string, b: string) => {
    const id = pairId(a, b);
    let p = pairs.get(id);
    if (!p) pairs.set(id, (p = { id, a, b, n: 0, drawn: false, ways: new Map() }));
    return p;
  };
  for (const e of cb.links) {
    const file = cb.fileOf(e.from);
    const a = home[file];
    const b = home[cb.fileOf(e.to)];
    if (!a || !b || a === b) continue;
    const p = between(a, b);
    let w = p.ways.get(a);
    if (!w) p.ways.set(a, (w = { n: 0, relations: new Map(), first: [] }));
    const relation = cb.relations[e.relation]!;
    p.n++;
    w.n++;
    w.relations.set(relation, (w.relations.get(relation) ?? 0) + 1);
    if (e.line) w.first.push({ rank: RANK[relation] ?? 3, place: lineOf(cb, file, e.line) });
  }
  const { boxes } = picture;
  boxes.forEach((a, i) => {
    for (const b of boxes.slice(i + 1)) {
      const over = Math.min(a.column + a.width, b.column + b.width) - Math.max(a.column, b.column);
      if (Math.abs(a.row - b.row) === 1 && over > 0) between(a.id, b.id).drawn = true;
    }
  });
  for (const { from, to } of picture.arrows) between(from, to).drawn = true;
  for (const { from, to, why } of picture.unseen) between(from, to).why = why;

  const out = [...pairs.values()]
    .map((p): Pair => {
      const ways = [...p.ways]
        .map(([from, w]): Way => {
          const places = w.first.sort((x, y) => x.rank - y.rank).map((x) => x.place);
          return {
            from,
            to: from === p.a ? p.b : p.a,
            n: w.n,
            relations: [...w.relations].sort((x, y) => y[1] - x[1]),
            first: places.filter((x, i) => places.findIndex((y) => y.file === x.file) === i).slice(0, 3),
          };
        })
        .sort((x, y) => y.n - x.n);
      return { ...p, ways, kind: p.n ? (p.drawn ? "both" : "code") : p.why ? "why" : "touch" };
    })
    .sort((x, y) => y.n - x.n);
  kept.set(cb, out);
  return out;
}
