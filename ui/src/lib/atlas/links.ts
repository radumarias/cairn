/** What a set of filters leaves of a codebase, and the questions about links that the views ask of it. */
import type { CodeFile, Codebase, Link } from "./codebase";
import { CATEGORY_ORDER, ageName, categoryName, kindsName, levelName, sureName, type Kind } from "./labels";

/** The groups of things to filter by. */
export type FacetId = "category" | "layer" | "kind" | "level" | "relation" | "sure" | "age";
export type FacetValue = string | number;
/** What is hidden, for each group. */
export type Hidden = Partial<Record<FacetId, ReadonlySet<FacetValue>>>;

export interface Facet {
  id: FacetId;
  title: string;
  /** What the counts count. */
  of: "files" | "symbols" | "links";
  values: { value: FacetValue; count: number; title: string }[];
}

/** 0 the last three days, 1 the last week, 2 earlier, 3 not known. */
export const ageOf = (f: CodeFile): number => (f.changed === null ? 3 : f.changed <= 3 ? 0 : f.changed <= 7 ? 1 : 2);

function count<T, V extends FacetValue>(list: Iterable<T>, value: (x: T) => V): Map<V, number> {
  const out = new Map<V, number>();
  for (const x of list) out.set(value(x), (out.get(value(x)) ?? 0) + 1);
  return out;
}

function listed<V extends FacetValue>(counts: Map<V, number>, title: (v: V) => string, order?: readonly V[]): Facet["values"] {
  return [...counts]
    .sort((a, b) => (order ? order.indexOf(a[0]) - order.indexOf(b[0]) : b[1] - a[1]))
    .map(([value, n]) => ({ value, count: n, title: title(value) }));
}

/** What there is to filter by: only values that this codebase has, and no group with a single value. */
export function facetsOf(cb: Codebase): Facet[] {
  const all: Facet[] = [
    { id: "category", title: "Type of file", of: "files", values: listed(count(cb.files, (f) => f.category), categoryName, CATEGORY_ORDER) },
    { id: "layer", title: "Layers", of: "files", values: cb.layers.filter((l) => l.files.length).map((l) => ({ value: l.i, count: l.files.length, title: l.title })) },
    { id: "kind", title: "Kind of symbol", of: "symbols", values: listed(count(cb.symbols, (s) => s.kind), kindsName) },
    { id: "level", title: "Complexity", of: "files", values: listed(count(cb.files, (f) => f.level), levelName, [0, 1, 2, -1]) },
    { id: "relation", title: "Links", of: "links", values: listed(count(cb.links, (e) => cb.relations[e.relation]!), (v) => v) },
    { id: "sure", title: "How sure a link is", of: "links", values: listed(count(cb.links, (e) => e.sure), sureName, [0, 1, 2]) },
  ];
  if (cb.files.some((f) => f.changed !== null)) {
    all.push({ id: "age", title: "Last changed", of: "files", values: listed(count(cb.files, ageOf), ageName, [0, 1, 2, 3]) });
  }
  return all.filter((g) => g.values.length > 1);
}

/** Hides a value, or shows it again. */
export function toggled(hidden: Hidden, id: FacetId, value: FacetValue): Hidden {
  const values = new Set(hidden[id]);
  if (!values.delete(value)) values.add(value);
  return { ...hidden, [id]: values };
}

/** Of one group only this value stays. */
export const only = (hidden: Hidden, facet: Facet, value: FacetValue): Hidden => ({
  ...hidden,
  [facet.id]: new Set(facet.values.map((v) => v.value).filter((v) => v !== value)),
});

/** How much one file uses another. */
export interface Use {
  n: number;
  /** How many links of each relation. */
  relations: Record<string, number>;
  first: Link;
}

/** What is left when some values are hidden. */
export interface Shown {
  file: boolean[];
  symbol: boolean[];
  relation: boolean[];
  sure: boolean[];
  /** For each file, the files it uses and the files that use it. */
  uses: Map<number, Use>[];
  used: Map<number, Use>[];
  files: number;
  symbols: number;
  links: number;
  /** How many values are hidden. */
  hidden: number;
}

export function apply(cb: Codebase, hidden: Hidden): Shown {
  const is = (g: FacetId, v: FacetValue) => hidden[g]?.has(v) ?? false;
  const kinds = (hidden.kind?.size ?? 0) > 0;
  const kind = (k: Kind) => !is("kind", k);
  const file = cb.files.map(
    (f) =>
      !is("category", f.category) &&
      !is("layer", f.layer) &&
      !is("level", f.level) &&
      !is("age", ageOf(f)) &&
      (!kinds || f.symbols.some((s) => kind(s.kind))),
  );
  const symbol = cb.symbols.map((s) => file[s.file]! && kind(s.kind));
  const relation = cb.relations.map((r) => !is("relation", r));
  const sure = [0, 1, 2].map((c) => !is("sure", c));
  const uses = cb.files.map(() => new Map<number, Use>());
  const used = cb.files.map(() => new Map<number, Use>());
  const add = (m: Map<number, Use>, to: number, e: Link) => {
    let x = m.get(to);
    if (!x) m.set(to, (x = { n: 0, relations: {}, first: e }));
    x.n++;
    const r = cb.relations[e.relation]!;
    x.relations[r] = (x.relations[r] ?? 0) + 1;
  };
  let links = 0;
  for (const e of cb.links) {
    if (!relation[e.relation] || !sure[e.sure]) continue;
    const a = cb.fileOf(e.from);
    const b = cb.fileOf(e.to);
    if (!file[a] || !file[b]) continue;
    links++;
    if (a === b) continue;
    add(uses[a]!, b, e);
    add(used[b]!, a, e);
  }
  return {
    file,
    symbol,
    relation,
    sure,
    uses,
    used,
    links,
    files: file.filter(Boolean).length,
    symbols: symbol.filter(Boolean).length,
    hidden: Object.values(hidden).reduce((n, g) => n + (g?.size ?? 0), 0),
  };
}

const everything = new WeakMap<Codebase, Shown>();
/** The codebase with nothing hidden. */
export function allOf(cb: Codebase): Shown {
  let s = everything.get(cb);
  if (!s) everything.set(cb, (s = apply(cb, {})));
  return s;
}

const counts = (shown: Shown, e: Link) => shown.relation[e.relation]! && shown.sure[e.sure]!;

/** The files that would notice a change to a file, or to one symbol of it, by distance: 0 is the file itself. */
export function reach(cb: Codebase, shown: Shown, start: { file: number; symbol?: number }, max = 3): Map<number, number> {
  const distance = new Map([[start.file, 0]]);
  let edge =
    start.symbol === undefined
      ? [...shown.used[start.file]!.keys()]
      : [...new Set(cb.into[start.symbol]!.filter((e) => counts(shown, e)).map((e) => cb.fileOf(e.from)))].filter((f) => shown.file[f]);
  for (let d = 1; d <= max && edge.length; d++) {
    const found = edge.filter((f) => !distance.has(f) && (distance.set(f, d), true));
    edge = found.flatMap((f) => [...shown.used[f]!.keys()]);
  }
  return distance;
}

/** A chain of files. `forward`: each one uses the next. Else each one is used by the next. */
export interface Chain {
  files: number[];
  forward: boolean;
}

/** The shortest chain of uses from one file to another, else from the other to the one, else `null`. */
export function route(shown: Shown, from: number, to: number): Chain | null {
  const walk = (next: Map<number, Use>[]): number[] | null => {
    const back = new Map<number, number | null>([[from, null]]);
    const queue = [from];
    for (let at = 0; at < queue.length; at++) {
      const f = queue[at]!;
      if (f === to) {
        const files: number[] = [];
        for (let x: number | null = to; x !== null; x = back.get(x) ?? null) files.unshift(x);
        return files;
      }
      for (const n of next[f]!.keys()) {
        if (back.has(n)) continue;
        back.set(n, f);
        queue.push(n);
      }
    }
    return null;
  };
  const there = walk(shown.uses);
  if (there) return { files: there, forward: true };
  const back = walk(shown.used);
  return back ? { files: back, forward: false } : null;
}

/** Every file that a chain of uses leads to, by the number of steps. */
export function ahead(shown: Shown, from: number): Map<number, number> {
  const distance = new Map([[from, 0]]);
  const queue = [from];
  for (let at = 0; at < queue.length; at++) {
    const f = queue[at]!;
    for (const n of shown.uses[f]!.keys()) {
      if (distance.has(n)) continue;
      distance.set(n, distance.get(f)! + 1);
      queue.push(n);
    }
  }
  return distance;
}

// A call says more than a type, and a type more than an import.
const RANK: Partial<Record<string, number>> = { Calls: 0, "Uses a type": 2, "Builds on": 2 };
const rank = (cb: Codebase, e: Link) => RANK[cb.relations[e.relation]!] ?? 4;

/** One step of a chain: the link that stands for it. */
export interface Hop {
  a: number;
  b: number;
  link: Link;
  /** The end of the link in `a`, and the one in `b`. */
  out: number;
  in: number;
  /** The step goes on from the very symbol the last one arrived at. */
  goesOn: boolean;
  /** Where the last step arrived. */
  before: number | null;
}

/** One link for each step of a chain: the most telling one, and if it can be, one that goes on from where the last arrived. */
export function hops(cb: Codebase, shown: Shown, chain: Chain): Hop[] {
  let last: number | null = null;
  const out: Hop[] = [];
  for (let k = 0; k + 1 < chain.files.length; k++) {
    const a = chain.files[k]!;
    const b = chain.files[k + 1]!;
    const [x, y] = chain.forward ? [a, b] : [b, a];
    let best: Link | null = null;
    let low = Infinity;
    for (const e of cb.links) {
      if (cb.fileOf(e.from) !== x || cb.fileOf(e.to) !== y || !counts(shown, e)) continue;
      const start = chain.forward ? e.from : e.to;
      const cost = (last !== null && last >= 0 && start === last ? 0 : 10) + rank(cb, e) + e.sure + (e.line ? 0 : 5);
      if (cost < low) {
        low = cost;
        best = e;
      }
    }
    if (!best) break;
    const start = chain.forward ? best.from : best.to;
    const end = chain.forward ? best.to : best.from;
    out.push({ a, b, link: best, out: start, in: end, goesOn: k > 0 && start >= 0 && start === last, before: last });
    last = end;
  }
  return out;
}

/** The links from one layer to another. */
export interface Between {
  n: number;
  relations: Record<string, number>;
  /** File by file, the most links first. */
  pairs: { x: number; y: number; n: number; first: Link }[];
}

/** The links from layer `a` to layer `b`, and those from `b` to `a`. */
export function between(cb: Codebase, shown: Shown, a: number, b: number): [Between, Between] {
  const one = () => ({ n: 0, relations: {} as Record<string, number>, pairs: new Map<string, Between["pairs"][number]>() });
  const there = one();
  const back = one();
  for (const e of cb.links) {
    if (!counts(shown, e)) continue;
    const x = cb.fileOf(e.from);
    const y = cb.fileOf(e.to);
    if (!shown.file[x] || !shown.file[y]) continue;
    const from = cb.files[x]!.layer;
    const to = cb.files[y]!.layer;
    const w = from === a && to === b ? there : from === b && to === a ? back : null;
    if (!w) continue;
    w.n++;
    const r = cb.relations[e.relation]!;
    w.relations[r] = (w.relations[r] ?? 0) + 1;
    const key = `${x} ${y}`;
    let p = w.pairs.get(key);
    if (!p) w.pairs.set(key, (p = { x, y, n: 0, first: e }));
    p.n++;
    if (e.line && (!p.first.line || (rank(cb, e) === 0 && rank(cb, p.first) !== 0))) p.first = e;
  }
  const done = (w: ReturnType<typeof one>): Between => ({ ...w, pairs: [...w.pairs.values()].sort((p, q) => q.n - p.n) });
  return [done(there), done(back)];
}

/** What uses a symbol from outside its file: one link for each file, the surest first. */
export function usersOf(cb: Codebase, symbol: number): Link[] {
  const by = new Map<number, Link>();
  const own = cb.symbols[symbol]!.file;
  for (const e of cb.into[symbol]!) {
    const f = cb.fileOf(e.from);
    const had = by.get(f);
    if (f !== own && (!had || had.sure > e.sure)) by.set(f, e);
  }
  return [...by.values()].sort((a, b) => a.sure - b.sure || b.score - a.score);
}

/** The symbols of the same file that call or use it, one link for each. */
export function usersInside(cb: Codebase, symbol: number): Link[] {
  const seen = new Set<number>();
  const own = cb.symbols[symbol]!.file;
  return cb.into[symbol]!.filter((e) => {
    if (e.from < 0 || e.from === symbol || cb.symbols[e.from]!.file !== own || seen.has(e.from)) return false;
    if (!["Calls", "Uses a type", "Builds on"].includes(cb.relations[e.relation]!)) return false;
    seen.add(e.from);
    return true;
  });
}
