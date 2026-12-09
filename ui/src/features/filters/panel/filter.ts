// The filter of the workspace, as pure functions: what the panel edits, how it
// is kept in the URL, what it asks the server (`exportGraph`) and which cards
// and edges of the canvas it puts back.
import type { Schemas } from "../../../api/client";
import { CATEGORIES, type Category } from "../../../lib/workspace";

export type GraphFilter = Schemas["GraphFilter"];
export type NodeKind = Schemas["NodeKind"];
export type Complexity = Schemas["Complexity"];
export type Confidence = Schemas["Confidence"];

/** The parts of the filter the panel owns. Categories live in the workspace (`hidden`). */
export interface FilterValues {
  kinds: NodeKind[];
  complexities: Complexity[];
  /** Area ids. */
  areas: string[];
  confidences: Confidence[];
}

export const NODE_KINDS: readonly NodeKind[] = [
  "file", "module", "struct", "enum", "variant", "trait", "impl", "function", "method", "const", "type", "macro", "test", "external", "unknown",
];
export const COMPLEXITIES: readonly Complexity[] = ["simple", "moderate", "complex"];
export const CONFIDENCES: readonly Confidence[] = ["EXTRACTED", "INFERRED", "AMBIGUOUS"];

export function emptyFilter(): FilterValues {
  return { kinds: [], complexities: [], areas: [], confidences: [] };
}

/** Whether anything narrows the graph. */
export function isActive(f: FilterValues, hidden: readonly Category[]): boolean {
  return hidden.length > 0 || f.kinds.length + f.complexities.length + f.areas.length + f.confidences.length > 0;
}

/** The request of `exportGraph`: categories are the ones not hidden, and none hidden is no filter. */
export function toGraphFilter(f: FilterValues, hidden: readonly Category[]): GraphFilter {
  return {
    kinds: [...f.kinds],
    categories: hidden.length ? CATEGORIES.filter((c) => !hidden.includes(c)) : [],
    complexities: [...f.complexities],
    areas: [...f.areas],
    confidences: [...f.confidences],
  };
}

/** Add `value` to a list, or take it out when it is there. Order is kept stable for the URL. */
export function toggled<T>(list: readonly T[], value: T): T[] {
  return list.includes(value) ? list.filter((x) => x !== value) : [...list, value];
}

const KEYS = { kind: "kinds", cx: "complexities", area: "areas", conf: "confidences" } as const;
const HIDE = "hide";

// One parameter per value (`kind=a&kind=b`), so a value with a comma survives. A comma list is read too.
const many = (p: URLSearchParams, key: string) => p.getAll(key).flatMap((v) => (key === "area" ? [v] : v.split(","))).filter(Boolean);

/** Read the filter from a query string (`?kind=function,method&hide=docs`). Unknown values are dropped. */
export function parseQuery(search: string): { filter: FilterValues; hidden: Category[] } {
  const p = new URLSearchParams(search);
  const keep = <T extends string>(list: string[], ok: readonly T[]): T[] => list.filter((x): x is T => (ok as readonly string[]).includes(x));
  return {
    filter: {
      kinds: keep(many(p, "kind"), NODE_KINDS),
      complexities: keep(many(p, "cx"), COMPLEXITIES),
      areas: many(p, "area"),
      confidences: keep(many(p, "conf"), CONFIDENCES),
    },
    // Hiding every category leaves nothing to look at, and `exportGraph` cannot ask for nothing: ignore it.
    hidden: ((h) => (h.length === CATEGORIES.length ? [] : h))(keep(many(p, HIDE), CATEGORIES)),
  };
}

/** Put the filter into a query string, leaving every other parameter as it was. */
export function writeQuery(search: string, f: FilterValues, hidden: readonly Category[]): string {
  const p = new URLSearchParams(search);
  for (const k of [...Object.keys(KEYS), HIDE]) p.delete(k);
  for (const [k, field] of Object.entries(KEYS)) {
    const list = f[field as keyof typeof f] as string[];
    for (const v of list) p.append(k, v);
  }
  for (const c of hidden) p.append(HIDE, c);
  const s = p.toString();
  return s ? `?${s}` : "";
}

/** The part of a card the filter looks at. */
export interface CardLike {
  id: string;
  level: string;
  kind: string;
  complexity: Complexity | null;
  folded?: unknown;
}

/**
 * Whether the filter keeps a card on the canvas. A card the filter says nothing
 * about (a module, a `+N more`) is kept; categories are the canvas's own business.
 */
export function keepsCard(f: FilterValues, c: CardLike): boolean {
  if (c.folded !== undefined) return true;
  const symbolic = c.level === "symbol" || c.level === "file";
  // As in the export: a file is a node of kind `file`, so Kind: function fades file cards too.
  if (f.kinds.length && symbolic && !f.kinds.includes(c.kind as NodeKind)) return false;
  // Areas and modules are not graded nodes; only files and symbols answer to complexity.
  if (f.complexities.length && symbolic && !(c.complexity && f.complexities.includes(c.complexity))) return false;
  if (f.areas.length && c.level === "area" && !f.areas.includes(c.id)) return false;
  return true;
}

/** Whether the filter keeps an edge of the canvas (its weakest confidence decides). */
export function keepsEdge(f: FilterValues, e: { confidence: Confidence }): boolean {
  return !f.confidences.length || f.confidences.includes(e.confidence);
}

/** How many of each value a list of nodes has, for the panel's option counts. */
export function tally<T extends string>(values: readonly (T | null | undefined)[]): Map<T, number> {
  const m = new Map<T, number>();
  for (const v of values) if (v) m.set(v, (m.get(v) ?? 0) + 1);
  return m;
}
