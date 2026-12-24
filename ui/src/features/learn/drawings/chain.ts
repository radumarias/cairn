/** How sure a chain of calls is: as sure as its weakest link. */
import type { Codebase, Link } from "../../../lib/atlas/codebase";
import type { Spot } from "./data";

export interface Sure {
  /** 0 read from the code, 1 worked out, 2 unclear. */
  sure: number;
  score: number;
}

/** What a question may rest on: a call read from the code, or one worked out at this score or more. */
export const ENOUGH = 0.8;
export const holds = (l: Sure): boolean => l.sure === 0 || (l.sure === 1 && l.score >= ENOUGH);

/** Whether `a` is less sure than `b`. */
const weaker = (a: Sure, b: Sure): boolean => a.sure > b.sure || (a.sure === b.sure && a.score < b.score);
/** The position of the weakest link; the first of several. */
export const weakest = (links: readonly Sure[]): number => links.reduce((m, l, i) => (weaker(l, links[m]!) ? i : m), 0);

/** The next step of a round that a click on a link goes through. */
export function turned(l: Sure): Sure {
  if (l.sure === 0) return { sure: 1, score: 0.85 };
  if (l.sure === 1) return holds(l) ? { sure: 1, score: 0.5 } : { sure: 2, score: 0.2 };
  return { sure: 0, score: 1 };
}

/** The surest call from each place to the next, as the graph has it. One that the graph does not have is unclear. */
export function linksOf(cb: Codebase, nodes: readonly Spot[]): Sure[] {
  return nodes.slice(1).map((to, i) => {
    const a = cb.symbol(nodes[i]?.node);
    const b = cb.symbol(to?.node);
    const links: Link[] = a && b ? cb.from[a.i]!.filter((e) => e.to === b.i) : [];
    if (!links.length) return { sure: 2, score: 0 };
    return links.reduce((best, l) => (weaker(best, l) ? l : best));
  });
}
