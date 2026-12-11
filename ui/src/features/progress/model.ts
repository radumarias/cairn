// Progress, as the page and the map overlay both need it: pure functions over
// the API's progress report and path list, plus one loader.
import { get, type Schemas } from "../../api/client";

export type ProgressReport = Schemas["ProgressReport"];
export type PathList = Schemas["PathList"];
export type ProgressState = Schemas["ProgressState"];
export type NodeState = "read" | "unread" | "stale";

export interface ProgressData {
  report: ProgressReport;
  paths: PathList;
}

export async function loadProgress(): Promise<ProgressData> {
  const [report, paths] = await Promise.all([
    get("/api/progress"),
    get("/api/paths"),
  ]);
  return { report, paths };
}

/** The agreed full-screen path player URL: `#/paths?id=<path id>&step=<0-based index>`. */
export function stepHref(pathId: string, step: number): string {
  return `#/paths?id=${encodeURIComponent(pathId)}&step=${step}`;
}

export interface StepRef {
  pathId: string;
  pathTitle: string;
  index: number;
  stepId: string;
  title: string;
  focus: string[];
  state: ProgressState | "unread";
  href: string;
}

/** Every step of every path, in order, with where the learner stands. */
export function steps({ report, paths }: ProgressData): StepRef[] {
  const byStep = new Map(report.progress.map((p) => [p.step, p.state]));
  return paths.paths.flatMap((p) =>
    p.steps.map((s, index) => ({
      pathId: p.id,
      pathTitle: p.title,
      index,
      stepId: s.id,
      title: s.title,
      focus: s.focus,
      state: byStep.get(s.id) ?? "unread",
      href: stepHref(p.id, index),
    })),
  );
}

/** Stale steps, each once: a step can stand in a plan and in a generated path, and the first path lists it. */
export const staleSteps = (d: ProgressData): StepRef[] => {
  const seen = new Set<string>();
  return steps(d).filter((s) => s.state === "stale" && !seen.has(s.stepId) && seen.add(s.stepId));
};

/** Where Continue goes: the first stale step, else the first step not yet read or failed; null when all are done. */
export function continueStep(d: ProgressData): StepRef | null {
  const all = steps(d);
  return (
    all.find((s) => s.state === "stale") ??
    all.find((s) => s.state === "unread" || s.state === "failed") ??
    null
  );
}

/** Stale wins over read; a node focused by a read step counts as read even if another step on it is unread. */
export function nodeStates(d: ProgressData): Map<string, NodeState> {
  const out = new Map<string, NodeState>();
  for (const s of steps(d)) {
    const next: NodeState =
      s.state === "stale"
        ? "stale"
        : s.state === "unread" || s.state === "failed"
          ? "unread"
          : "read";
    for (const n of s.focus) {
      const cur = out.get(n);
      if (cur === "stale" || (cur === "read" && next === "unread")) continue;
      out.set(n, next);
    }
  }
  return out;
}

/** An area's state from its coverage: any stale node makes it stale, any read node makes it read. */
export function areaState(
  report: ProgressReport,
  area: string | null,
): NodeState {
  const c = report.coverage.find((x) => x.area === area);
  if (!c) return "unread";
  return c.stale > 0 ? "stale" : c.read > 0 ? "read" : "unread";
}
