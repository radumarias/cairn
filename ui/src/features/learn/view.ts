/** What the stage shows at a stop. */
import type { Chapter, Codebase, CodeFile, CodeSymbol, Place, Stop, TrailFlow, TrailStep } from "../../lib/atlas/codebase";
import { stepsOf } from "../../lib/atlas/diagrams/flow";
import type { StageView } from "../../lib/atlas/session.svelte";
import { drawingOf } from "./drawings";

/** Where the reader is in a flow: its way, and the steps of it. */
export interface Walk {
  flow: TrailFlow;
  /** The way it goes. */
  way: string;
  /** Not the usual one: its steps stand in for the stops until the reader comes back. */
  other: boolean;
  steps: TrailStep[];
}

export function walkOf(cb: Codebase, c: Chapter, way: string | undefined): Walk | null {
  const flow = c.stage === "flow" ? cb.flow(c.flow) : undefined;
  if (!flow) return null;
  const at = Math.max(0, flow.ways.findIndex((w) => w.id === way));
  return { flow, way: flow.ways[at]?.id ?? "", other: at > 0, steps: stepsOf(flow, flow.ways[at]?.id) };
}

/** The symbol or the file that a drawing of surroundings has in the middle. */
export function middleOf(cb: Codebase, s: Stop): { file: CodeFile; symbol: CodeSymbol | undefined } | null {
  const at = s.around ?? s.parts[0] ?? s.code[0];
  const file = at && cb.file(at.file);
  return file ? { file, symbol: cb.symbol(at.node) } : null;
}

export type DiagramKind = "own" | "picture" | "flow" | "stack" | "near";

/** The drawing there is for a stop. `null` when there is none, and the code has to do. */
export function diagramOf(cb: Codebase, c: Chapter, s: Stop, walk: Walk | null): DiagramKind | null {
  if (s.drawing) return drawingOf(s.drawing.kind) ? "own" : null;
  if (c.stage === "picture" && cb.trail.picture) return "picture";
  if (walk) return "flow";
  if (c.stage === "stack" && cb.trail.stack) return "stack";
  return middleOf(cb, s) ? "near" : null;
}

/** The code a stop shows first. */
export const codeOf = (s: Stop): Place | null => s.code[0] ?? s.parts[0] ?? null;

/** What to show first, among what there is to show. */
export function firstView(c: Chapter, s: Stop, diagram: DiagramKind | null): StageView {
  const wanted: StageView = s.view ?? (s.drawing ? "diagram" : c.stage === "code" || c.stage === "map" ? c.stage : "diagram");
  if (wanted === "diagram" && !diagram) return codeOf(s) ? "code" : "map";
  if (wanted === "code" && !codeOf(s)) return "map";
  return wanted;
}
