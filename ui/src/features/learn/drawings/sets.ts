/** The calls of one function, and how an answer about them is marked. */
import type { Anchor, Codebase } from "../../../lib/atlas/codebase";
import { holds } from "./chain";

export interface Call {
  name: string;
  /** Where the call is. */
  file: number;
  line: number;
}

/** What a function calls, as far as a question may rest on it, in the order of its lines. */
export function callsOf(cb: Codebase, of: Anchor): Call[] {
  const symbol = cb.symbol(of.node);
  if (!symbol) return [];
  const calls = new Map<string, Call>();
  for (const e of cb.from[symbol.i]!) {
    if (e.to < 0 || e.to === symbol.i || cb.relations[e.relation] !== "Calls" || !holds(e)) continue;
    const name = cb.symbols[e.to]!.name;
    if (!calls.has(name)) calls.set(name, { name, file: symbol.file, line: e.line });
  }
  return [...calls.values()].sort((a, b) => a.line - b.line);
}

/** Two sets laid over each other: what is only wanted, in both, only given, and in neither. */
export function grade(want: readonly string[], others: readonly string[], given: readonly string[]) {
  const all = [...new Set([...want, ...others])].sort((a, b) => a.localeCompare(b));
  const part = (wanted: boolean, chosen: boolean) => all.filter((n) => want.includes(n) === wanted && given.includes(n) === chosen);
  return { missed: part(true, false), right: part(true, true), wrong: part(false, true), rest: part(false, false) };
}
