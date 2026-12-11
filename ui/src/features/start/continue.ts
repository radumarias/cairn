// The card on Start here that leads into the paths: "Start the Orientation path"
// before anything is read, "Continue: <step>" after, "See all paths" when every step is read.
import { continueStep, steps, stepHref, type ProgressData } from "../progress/model";

export interface StartCard {
  label: string;
  note: string;
  href: string;
}

export function startCard(d: ProgressData): StartCard | null {
  const all = steps(d);
  if (!all.length) return null;
  const next = continueStep(d);
  if (!next) return { label: "See all paths", note: "Every step is read.", href: "#/paths" };
  if (all.every((s) => s.state === "unread")) {
    // The Orientation path when there is one, else the first path with steps.
    const withSteps = d.paths.paths.filter((p) => p.steps.length > 0);
    const first = withSteps.find((p) => p.kind === "orientation") ?? withSteps[0]!;
    const minutes = first.steps.reduce((n, s) => n + s.minutes, 0);
    return { label: `Start the ${first.title} path`, note: `${first.steps.length} steps, about ${minutes} min.`, href: stepHref(first.id, 0) };
  }
  return { label: `Continue: ${next.title}`, note: `in ${next.pathTitle}, step ${next.index + 1}`, href: next.href };
}
