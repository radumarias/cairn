import type { Schemas } from "../../api/client";

/** The graph node whose span holds a cited line: the tightest one in that file, or null. */
export function nodeAt(nodes: readonly Schemas["Node"][], file: string, line: number): Schemas["Node"] | null {
  let best: Schemas["Node"] | null = null;
  for (const n of nodes) {
    if (n.file !== file || !n.span || line < n.span.start || line > n.span.end) continue;
    if (!best || n.span.end - n.span.start < best.span!.end - best.span!.start) best = n;
  }
  return best;
}

/** Lines of context a code peek shows either side of the cited line. */
export const PEEK_CONTEXT = 5;
