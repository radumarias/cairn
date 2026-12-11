import type { Checkpoint, Edge } from "./api";

/** How an edge was found, in words: `extracted`, or `inferred 0.85`. */
export function confidenceLabel(e: Pick<Edge, "confidence" | "score">): string {
  const c = e.confidence.toLowerCase();
  return e.confidence === "EXTRACTED" || e.score === null ? c : `${c} ${e.score.toFixed(2)}`;
}

/** The question a checkpoint asks, in words. */
export function question(c: Checkpoint, label: string): string {
  switch (c.template) {
    case "who_calls": return `Which of these calls ${label}?`;
    case "implements": return `What does ${label} implement?`;
    case "defined_in": return `Which file defines ${label}?`;
    case "affected_by_change": return `Which of these is affected if ${label} changes?`;
  }
}
