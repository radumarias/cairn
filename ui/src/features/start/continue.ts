// The card on Start here that leads into the paths: "Start the Orientation path"
// before anything is read, "Continue: <step>" after, nothing when every step is read.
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
    const first = d.paths.paths[0]!;
    return { label: `Start the ${first.title} path`, note: "A guided walk through the areas, about ten minutes.", href: stepHref(first.id, 0) };
  }
  return { label: `Continue: ${next.title}`, note: `in ${next.pathTitle}, step ${next.index + 1}`, href: next.href };
}
