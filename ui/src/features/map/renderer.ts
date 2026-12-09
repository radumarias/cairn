// The seam between the map view and its drawing engine. The view talks to a
// `MapRenderer`; the real one is Sigma.js (loaded on demand), tests pass a fake.
import type { StyledFrame } from "./style";

export type Transition = "in" | "out" | "none";

export interface ScreenPoint {
  x: number;
  y: number;
}

export interface RendererEvents {
  select(key: string | null): void;
  /** Open an item: a double click, or zooming in far enough near it. */
  open(key: string): void;
  /** Zooming out far enough: go up a level. */
  up(): void;
  hoverNode(key: string | null, at: ScreenPoint | null): void;
  hoverEdge(key: string | null, at: ScreenPoint | null): void;
}

export interface MapRenderer {
  /**
   * Draw a new frame. For `in`, `focus` is the item of the current frame being
   * opened; for `out`, the item of the new frame that was just closed.
   */
  show(frame: StyledFrame, transition: Transition, focus: string | null, canGoUp: boolean): Promise<void>;
  /** Restyle the frame on screen without moving the camera. */
  restyle(frame: StyledFrame): void;
  /** Pan to an item if it is off screen. */
  reveal(key: string): void;
  destroy(): void;
}

export type RendererFactory = (container: HTMLElement, events: RendererEvents) => MapRenderer | Promise<MapRenderer>;

/** Sigma.js, imported on first use so the rest of the app does not load it. */
export const sigmaRenderer: RendererFactory = async (container, events) =>
  (await import("./sigma-renderer")).createSigmaRenderer(container, events);
