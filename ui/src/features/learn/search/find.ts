/** What the search finds: lessons, files and symbols whose name holds what was typed. */
import type { CodeFile, Codebase, CodeSymbol, StopAt } from "../../../lib/atlas/codebase";
import { bare } from "../../../lib/atlas/text";

export interface Found {
  lessons: StopAt[];
  files: CodeFile[];
  symbols: CodeSymbol[];
}

const MOST = { lessons: 5, files: 6, symbols: 7 };

/**
 * How well a name fits, the smaller the better: first those that begin with the
 * text, then those with a word that does, then the rest, and the short ones first.
 */
function fit(name: string, text: string): number {
  const at = name.toLowerCase().indexOf(text);
  if (at < 0) return Infinity;
  const place = at === 0 ? 0 : /[^a-z0-9]/i.test(name[at - 1]!) ? 1 : 2;
  return place * 1000 + name.length;
}

function best<T>(list: Iterable<T>, most: number, score: (x: T) => number): T[] {
  const fits: [number, T][] = [];
  for (const x of list) {
    const s = score(x);
    if (s < Infinity) fits.push([s, x]);
  }
  return fits
    .sort((a, b) => a[0] - b[0])
    .slice(0, most)
    .map((f) => f[1]);
}

export function find(cb: Codebase, typed: string): Found {
  const text = typed.trim().toLowerCase();
  if (!text) return { lessons: [], files: [], symbols: [] };
  return {
    // The chapters that go deeper come after the others, and only by their name.
    lessons: best(cb.stops.values(), MOST.lessons, ({ chapter, stop }) =>
      chapter.aside ? fit(bare(stop.title), text) + 1500 : Math.min(fit(bare(stop.title), text), fit(bare(stop.short), text)),
    ),
    files: best(cb.files, MOST.files, (f) => Math.min(fit(f.name, text), fit(f.path, text))),
    symbols: best(cb.symbols, MOST.symbols, (s) => Math.min(fit(s.name, text), fit(s.full, text))),
  };
}
