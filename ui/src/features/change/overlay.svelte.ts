// The blast radius of a change, drawn on the card canvas through the overlay
// hook. It stays until cleared, so the reader can go back to Explore and see it.
import { addCanvasOverlay, type CardMark } from "../canvas/hooks.svelte";
import type { Card } from "../canvas/model";
import type { ChangePrep } from "./api";

/** How a card is marked: the target as `danger`, what depends on it as `warn`. */
export function markFor(
  prep: Pick<ChangePrep, "target" | "affected">,
): (card: Card) => CardMark | null {
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- built once, never mutated
  const affected = new Set(prep.affected);
  return (card) => {
    if (!card.node) return null;
    if (card.node === prep.target) return { tone: "danger", badge: "change" };
    if (affected.has(card.node)) return { tone: "warn", badge: "affected" };
    return null;
  };
}

let remove: (() => void) | null = null;
/** The prep on show, so the screen comes back to it after a visit elsewhere. */
let shown: ChangePrep | null = null;

export function showBlastRadius(prep: ChangePrep): void {
  remove?.();
  shown = prep;
  remove = addCanvasOverlay({ id: "change-prep", card: markFor(prep) });
}

export function clearBlastRadius(): void {
  remove?.();
  remove = null;
  shown = null;
}

export const currentPrep = (): ChangePrep | null => shown;
