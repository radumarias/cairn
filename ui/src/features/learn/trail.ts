/** Small questions about chapters and stops that several pages of the Learn view ask. */
import type { Anchor, Chapter, Codebase, Stop, TrailFlow, TrailStep } from "../../lib/atlas/codebase";

export const minutesOf = (stops: readonly Stop[]): number => Math.max(1, Math.round(stops.reduce((n, s) => n + (s.minutes || 1.5), 0)));

export interface State {
  done: number;
  total: number;
}
export const stateOf = (c: Chapter, read: ReadonlySet<string>): State => ({ done: c.stops.filter((s) => read.has(s.id)).length, total: c.stops.length });

/** The first stop of a chapter that was not read, else its first. */
export const entryOf = (c: Chapter, read: ReadonlySet<string>): Stop => c.stops.find((s) => !read.has(s.id)) ?? c.stops[0]!;

const WORDS = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];
export const numberWord = (n: number): string => WORDS[n] ?? String(n);

/** A place with the number the lesson gives it. */
export interface Numbered {
  anchor: Anchor;
  n: number;
}

/** The places of a lesson, one for each file, with the number of the first. */
export function byFile(parts: readonly Anchor[]): Numbered[] {
  const seen = new Set<string>();
  return parts.flatMap((anchor, i) => {
    if (seen.has(anchor.file)) return [];
    seen.add(anchor.file);
    return [{ anchor, n: i + 1 }];
  });
}

/** Of parts that name the beginnings of their paths, the one a file is in: the longest beginning decides. */
export function partOfFile(parts: readonly { id: string; paths: string[] }[], file: string): string | undefined {
  let best: string | undefined;
  let length = -1;
  for (const { id, paths } of parts) {
    for (const p of paths) {
      if (p.length <= length || !file.startsWith(p)) continue;
      best = id;
      length = p.length;
    }
  }
  return best;
}

/** The words of a lesson that name a part of its chapter's drawing. */
export function wordsOf(cb: Codebase, c: Chapter, flow: TrailFlow | undefined): Record<string, string[]> {
  const parts = c.stage === "picture" ? cb.trail.picture?.boxes : c.stage === "stack" ? cb.trail.stack?.parts : c.stage === "flow" ? flow?.actors : undefined;
  return Object.fromEntries((parts ?? []).map((p) => [p.id, p.words]));
}

/** A step of a way that the chapter has no stop for, as a stop. */
export function stopOfStep(c: Chapter, step: TrailStep): Stop {
  return {
    id: `${c.id}~${step.id}`,
    title: step.title,
    short: "",
    body: step.body,
    deep: step.deep,
    comparison: null,
    asks: [],
    idea: null,
    trap: null,
    boxes: [],
    part: null,
    step: step.id,
    around: null,
    reach_of: null,
    view: null,
    parts: step.at ? [step.at] : [],
    code: step.at ? [step.at] : [],
    question: null,
    drawing: null,
    minutes: 0,
  };
}

/** The file has to be found by the reader first: nothing may give it away. */
export const isLocked = (s: Stop, solved: boolean): boolean => s.question?.kind === "file" && !s.parts.length && !solved;

/** The place a stop is about. */
export const sourceOf = (s: Stop): Anchor | undefined => s.parts[0] ?? s.question?.proof[0] ?? s.code[0];
