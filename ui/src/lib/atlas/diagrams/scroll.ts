/** Bringing the thing a stop is about into view, in a drawing taller than its pane. */
import { calm } from "../keys";

/** Where to scroll `pane` to so that what stands from `top` to `bottom` is in the middle, or null when it is in view. */
export function scrollFor(pane: { scrollTop: number; clientHeight: number }, top: number, bottom: number): number | null {
  if (top >= pane.scrollTop + 4 && bottom <= pane.scrollTop + pane.clientHeight - 4) return null;
  return Math.max(0, (top + bottom - pane.clientHeight) / 2);
}

export function bringIntoView(pane: HTMLElement, top: number, bottom: number): void {
  const to = scrollFor(pane, top, bottom);
  if (to !== null) pane.scrollTo({ top: to, behavior: calm() ? "auto" : "smooth" });
}
