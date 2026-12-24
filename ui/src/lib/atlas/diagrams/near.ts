/** The files around one symbol or file. */
import type { Codebase, CodeFile, Link } from "../codebase";

/** A file beside the one in the middle, and how the two are linked. */
export interface Beside {
  file: CodeFile;
  n: number;
  relations: Map<string, number>;
  first: Link;
}

/** The files at the other end of some links, the most links first. */
export function besides(cb: Codebase, links: readonly Link[], end: "from" | "to", own: number): Beside[] {
  const by = new Map<number, Beside>();
  for (const e of links) {
    const i = cb.fileOf(e[end]);
    if (i === own) continue;
    let v = by.get(i);
    if (!v) by.set(i, (v = { file: cb.files[i]!, n: 0, relations: new Map(), first: e }));
    v.n++;
    const r = cb.relations[e.relation]!;
    v.relations.set(r, (v.relations.get(r) ?? 0) + 1);
  }
  return [...by.values()].sort((a, b) => b.n - a.n);
}
