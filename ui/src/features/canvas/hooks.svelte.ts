// How later tasks hook into the card canvas without editing it.
//
// - Category filter and granularity: the canvas reads `workspace.hidden` and
//   `workspace.granularity`; a control that changes them is all a filter needs.
// - Overlays (a learning path, a diff, a tour): `addCanvasOverlay` marks cards
//   and edges with a tone and a short badge; the canvas redraws when the overlay
//   list or an overlay's own reactive state changes.
// - A tool that takes clicks (Path): `setCanvasPicker(card => boolean)`.
// - Tour focus: `focusCanvas(ids)` asks the canvas to fit the view to those cards
//   (by card id or graph node id) and ring them, until `focusCanvas(null)`.
import type { CanvasEdge, Card } from "./model";

/** How a card or edge stands out: `accent` (on a path, in focus), `warn`, `danger` (removed), `muted`. */
export type MarkTone = "accent" | "warn" | "danger" | "muted";

export interface CardMark {
  tone?: MarkTone;
  /** A short word drawn on the card, such as `step 2`, `added`, `changed`. */
  badge?: string;
  /** Fade the card, to put others forward. */
  dim?: boolean;
}

export interface EdgeMark {
  tone?: MarkTone;
  dim?: boolean;
}

export interface CanvasOverlay {
  /** Unique; a second overlay with the same id replaces the first. */
  id: string;
  /**
   * `under`: a background layer (learning progress) below every other overlay,
   * whatever the order they were added in: a card another overlay gives a tone
   * or badge shows that mark alone; one it only fades keeps the background mark, faded.
   */
  layer?: "under";
  card?(card: Card): CardMark | null | undefined;
  edge?(edge: CanvasEdge): EdgeMark | null | undefined;
}

class CanvasHooks {
  // Raw, so the remover below can find its overlay by identity; overlays bring
  // their own reactive state.
  overlays = $state.raw<CanvasOverlay[]>([]);
  /** Cards to focus, by card id or node id; `seq` changes on every request so asking twice refits. */
  focus = $state<{ ids: string[]; seq: number } | null>(null);
  /**
   * A tool that takes the click on a card (the Path tool picks the ends of a route).
   * Returns true when it used the click, so the canvas does not open the card.
   */
  picker = $state.raw<((card: Card) => boolean) | null>(null);
  /** Cards to fit the view to without ringing them, as `focus`; the Path tool shows its route this way. */
  fitTo = $state.raw<{ ids: string[]; seq: number } | null>(null);
  /** Pixels a floating panel covers on the canvas's right edge: fitting leaves them clear. */
  inset = $state(0);
  #seq = 0;

  add(o: CanvasOverlay): () => void {
    this.overlays = [...this.overlays.filter((x) => x.id !== o.id), o];
    return () => {
      this.overlays = this.overlays.filter((x) => x !== o);
    };
  }

  setFocus(ids: readonly string[] | null): void {
    this.focus = ids && ids.length ? { ids: [...ids], seq: ++this.#seq } : null;
  }

  setFitTo(ids: readonly string[] | null): void {
    this.fitTo = ids && ids.length ? { ids: [...ids], seq: ++this.#seq } : null;
  }

  /** The marks of all overlays on a card, merged: the last overlay's tone and badge win; `under` overlays go below. */
  cardMark(card: Card): CardMark | null {
    return this.#merge((o) => o.card?.(card));
  }

  edgeMark(edge: CanvasEdge): EdgeMark | null {
    return this.#merge((o) => o.edge?.(edge));
  }

  #merge<M extends CardMark | EdgeMark>(markOf: (o: CanvasOverlay) => M | null | undefined): M | null {
    let under: M | null = null;
    let top: M | null = null;
    for (const o of this.overlays) {
      const m = markOf(o);
      if (!m) continue;
      if (o.layer === "under") under = { ...(under ?? {}), ...m };
      else top = { ...(top ?? {}), ...m };
    }
    if (!under || !top) return top ?? under;
    // A card another overlay points at (a tone or a badge) shows that overlay's
    // mark alone: no background badge, colour or fade mixed into it.
    if (top.tone !== undefined || ("badge" in top && top.badge !== undefined)) return top;
    return { ...under, ...top };
  }
}

/** The one set of hooks for the page. */
export const canvasHooks = new CanvasHooks();

/** Add an overlay; call the returned function to remove it. */
export function addCanvasOverlay(o: CanvasOverlay): () => void {
  return canvasHooks.add(o);
}

/** Let a tool take clicks on cards; call the returned function to give them back. */
export function setCanvasPicker(pick: (card: Card) => boolean): () => void {
  canvasHooks.picker = pick;
  return () => {
    if (canvasHooks.picker === pick) canvasHooks.picker = null;
  };
}

/** Fit the canvas to these cards (card ids or node ids) without ringing them; null clears it. */
export function fitCanvas(ids: readonly string[] | null): void {
  canvasHooks.setFitTo(ids);
}

/** Keep `px` on the canvas's right edge clear when fitting; call the returned function to give it back. */
export function setCanvasInset(px: number): () => void {
  canvasHooks.inset = px;
  return () => {
    if (canvasHooks.inset === px) canvasHooks.inset = 0;
  };
}

/** Fit the canvas to these cards (card ids or node ids) and ring them; null clears it. */
export function focusCanvas(ids: readonly string[] | null): void {
  canvasHooks.setFocus(ids);
}
