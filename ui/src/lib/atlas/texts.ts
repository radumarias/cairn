/** The text of the files, in painted lines, and the notes on ideas of their language. Both are kept until the graph changes. */
import { get } from "../../api/client";
import type { Codebase, CodeFile, Place } from "./codebase";
import { paint, type PaintedLine } from "./paint";

export interface Idea {
  line: number;
  title: string;
  text: string;
}

const texts = new WeakMap<Codebase, Map<number, Promise<PaintedLine[]>>>();
const ideas = new WeakMap<Codebase, Map<number, Promise<Idea[]>>>();

function kept<T>(all: WeakMap<Codebase, Map<number, Promise<T>>>, cb: Codebase, f: CodeFile, load: () => Promise<T>): Promise<T> {
  let mine = all.get(cb);
  if (!mine) all.set(cb, (mine = new Map()));
  let p = mine.get(f.i);
  if (!p) {
    mine.set(f.i, (p = load()));
    // Asked again after a failure.
    p.catch(() => mine.delete(f.i));
  }
  return p;
}

/** A whole file. The server sends a long one in parts, and each is painted alone, so that a long file is not read over and over. */
async function painted(path: string): Promise<PaintedLine[]> {
  const parts: PaintedLine[][] = [];
  for (let start = 1; ; ) {
    const { text, span, total_lines } = await get("/api/source", { file: path, start });
    parts.push(paint(text, path));
    if (span.start !== start || span.end >= total_lines) return parts.flat();
    start = span.end + 1;
  }
}

export const linesOf = (cb: Codebase, f: CodeFile): Promise<PaintedLine[]> => kept(texts, cb, f, () => painted(f.path));

export const ideasOf = (cb: Codebase, f: CodeFile): Promise<Idea[]> =>
  kept(ideas, cb, f, async () => (await get("/api/ideas", { file: f.path })).marks);

/** The notes to show in the margin, one for a line: those among the lines that are meant, or each idea once in a whole file. */
export function marksOf(ideas: readonly Idea[], span: Place["span"]): Map<number, Idea> {
  const marks = new Map<number, Idea>();
  const seen = new Set<string>();
  for (const idea of ideas) {
    const meant = span ? idea.line >= span.start && idea.line <= span.end : !seen.has(idea.title);
    if (!meant || marks.has(idea.line)) continue;
    marks.set(idea.line, idea);
    seen.add(idea.title);
  }
  return marks;
}
