// The Trace route drawn on the card canvas, as pure functions: which cards and
// edges lie on it, and how each is marked. The route itself comes from `getTrace`.
import type { Schemas } from "../../api/client";
import { repoOfFile, type RepoEntry } from "../../lib/workspace/repos";
import type { CardMark, EdgeMark } from "../canvas/hooks.svelte";
import type { CanvasEdge, Card } from "../canvas/model";

export type Trace = Schemas["Trace"];

/**
 * A route ready to draw. `places[i]` holds the ids of every card that stands for
 * hop `i` at any level (its own item, its ancestors, its area), and `own[i]` the
 * one id of the card that is that hop itself.
 */
export interface Route {
  trace: Trace;
  places: ReadonlySet<string>[];
  own: (string | null)[];
}

export function makeRoute(trace: Trace, places: ReadonlySet<string>[], own: (string | null)[]): Route {
  return { trace, places, own };
}

const onRoute = (r: Route, id: string) => r.places.some((p) => p.has(id));

/**
 * The hops that have cards, in order. A hop with none (an external name the
 * hierarchy does not hold) is skipped: the canvas joins its neighbours instead.
 */
function chain(r: Route): { hop: number; places: ReadonlySet<string> }[] {
  return r.places.flatMap((places, hop) => (places.size ? [{ hop, places }] : []));
}

/** Whether the weakest hop lies between hop `from` and the hop after `to - 1`. */
const spans = (r: Route, from: number, to: number) => r.trace.weakest !== null && r.trace.weakest >= from && r.trace.weakest < to;

/** How a card is marked while the route is drawn: ends and hops badged, the rest faded. */
export function cardMark(r: Route, card: Pick<Card, "id" | "folded">): CardMark | null {
  if (card.folded !== undefined) return { dim: true };
  const last = r.own.length - 1;
  const at = r.own.indexOf(card.id);
  if (at >= 0) {
    const badge = at === 0 ? "from" : at === last ? "to" : `hop ${at}`;
    // The hop that ends the weakest link carries the amber too.
    const c = chain(r);
    const k = c.findIndex((x) => x.hop === at);
    const weak = k > 0 && spans(r, c[k - 1]!.hop, at);
    return { tone: weak ? "warn" : "accent", badge };
  }
  return onRoute(r, card.id) ? { tone: "accent" } : { dim: true };
}

/** An edge of the canvas that joins two consecutive hops, amber for the weakest link. */
export function edgeMark(r: Route, edge: Pick<CanvasEdge, "source" | "target">): EdgeMark | null {
  if (edge.source === edge.target) return { dim: true };
  const c = chain(r);
  for (let k = 0; k + 1 < c.length; k++) {
    const a = c[k]!;
    const b = c[k + 1]!;
    if ((a.places.has(edge.source) && b.places.has(edge.target)) || (b.places.has(edge.source) && a.places.has(edge.target))) {
      return { tone: spans(r, a.hop, b.hop) ? "warn" : "accent" };
    }
  }
  return { dim: true };
}

/** One line per hop for the route list: how hop `i` reaches hop `i + 1`. */
export interface HopLine {
  index: number;
  from: Schemas["Node"];
  to: Schemas["Node"];
  edge: Schemas["Edge"];
  /** Whether the edge points from `from` to `to`; false when it was followed backwards. */
  forward: boolean;
  weakest: boolean;
}

export function hopLines(t: Trace): HopLine[] {
  return t.edges.map((edge, i) => {
    const from = t.nodes[i]!;
    return { index: i, from, to: t.nodes[i + 1]!, edge, forward: edge.source === from.id, weakest: t.weakest === i };
  });
}

/**
 * Whether a hop joins two repositories of a system. A node with no file (an
 * external name) has no repository, so it never makes a hop crossing.
 */
export function crossesRepos(repos: readonly RepoEntry[] | undefined, a: Pick<Schemas["Node"], "file">, b: Pick<Schemas["Node"], "file">): boolean {
  const from = a.file ? repoOfFile(repos, a.file) : null;
  const to = b.file ? repoOfFile(repos, b.file) : null;
  return from !== null && to !== null && from.name !== to.name;
}
