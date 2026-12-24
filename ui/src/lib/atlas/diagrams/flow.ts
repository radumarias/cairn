/** Where the steps of a flow stand: one arrow under the other, with a heading where a new stretch of the story begins. */
import type { TrailFlow, TrailStep } from "../codebase";

export interface FlowRow {
  step: TrailStep;
  y: number;
}
/** A stretch of the story, from its heading to the end of its last step. */
export interface FlowBand {
  title: string;
  first: number;
  last: number;
  top: number;
  height: number;
}
export interface FlowLayout {
  rows: FlowRow[];
  bands: FlowBand[];
  /** The height of a row, and how far under its top the arrow runs. */
  row: number;
  line: number;
  width: number;
  /** The width of a column. */
  column: number;
  height: number;
}

/** The height of the actors at the top. */
export const HEAD = 58;
const HEADING = 30;

/** The steps of a way, in order. */
export function stepsOf(flow: TrailFlow, way: string | undefined): TrailStep[] {
  const w = flow.ways.find((x) => x.id === way) ?? flow.ways[0];
  const byId = new Map(flow.steps.map((s) => [s.id, s]));
  return w ? w.steps.flatMap((id) => byId.get(id) ?? []) : flow.steps;
}

/** The first step at which two ways of a flow part. */
export function partingOf(flow: TrailFlow, now: string, next: string): number {
  const [a, b] = [stepsOf(flow, now), stepsOf(flow, next)];
  return Math.max(
    0,
    b.findIndex((s, i) => s !== a[i]),
  );
}

/** The stretch of the story a step belongs to. */
export const phaseOf = (flow: TrailFlow, step: string | null | undefined) => flow.phases.find((p) => p.steps.includes(step ?? ""));

export function layoutFlow(flow: TrailFlow, steps: readonly TrailStep[], w: number, h: number): FlowLayout {
  const least = w < 620 ? 74 : 92;
  const width = Math.max(w, flow.actors.length * least);
  const phases = steps.map((s) => phaseOf(flow, s.id));
  const opens = phases.map((p, i) => !!p && p !== phases[i - 1]);
  const headings = opens.filter(Boolean).length;
  const row = Math.max(44, Math.min(62, (h - HEAD - 24 - headings * HEADING) / Math.max(steps.length, 7)));
  const rows: FlowRow[] = [];
  const bands: FlowBand[] = [];
  let y = HEAD;
  steps.forEach((step, i) => {
    if (opens[i]) {
      bands.push({ title: phases[i]!.title, first: i, last: i, top: y, height: 0 });
      y += HEADING;
    }
    rows.push({ step, y });
    y += row;
    const band = bands.at(-1);
    if (band) {
      band.last = i;
      band.height = y - band.top - 3;
    }
  });
  return { rows, bands, row, line: 0.72 * row, width, column: width / Math.max(1, flow.actors.length), height: y + 20 };
}
