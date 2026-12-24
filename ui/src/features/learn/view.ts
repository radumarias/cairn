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

/** What the drawing of a flow shows at a stop. */
export interface Drawn {
  /** The way that is drawn, and its steps. */
  way: string;
  steps: TrailStep[];
  /** The step that is told now. -1 when no way has it. */
  at: number;
}

/**
 * A chapter need not have one stop for each step of its flow: a stop is where its
 * step is, on the usual way or else on the first one that has it. `at` is where
 * the reader is among the stops, or among the steps of another way.
 */
export function drawnAt(walk: Walk, s: Stop, at: number): Drawn {
  if (walk.other) return { way: walk.way, steps: walk.steps, at };
  for (const { id } of walk.flow.ways) {
    const steps = stepsOf(walk.flow, id);
    // A way can go through one step twice.
    const i = steps[at]?.id === s.step ? at : steps.findIndex((x) => x.id === s.step);
    if (i >= 0) return { way: id, steps, at: i };
  }
  return { way: walk.way, steps: walk.steps, at: -1 };
}

/** The stop that tells a step of a way, or else the next one that a stop tells. */
export function stopFrom(c: Chapter, steps: readonly TrailStep[], at: number): Stop | undefined {
  for (let i = at; i < steps.length; i++) {
    const { id } = steps[i]!;
    const s = c.stops[i]?.step === id ? c.stops[i] : c.stops.find((x) => x.step === id);
    if (s) return s;
  }
  return undefined;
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
