// A card-canvas version of the progress overlay. The toolbar's Progress switch
// (`ProgressToggle`, `progressMode` in canvas-mode.svelte.ts) adds and reloads it.
import type { CanvasOverlay } from "../canvas/hooks.svelte";
import {
  areaState,
  nodeStates,
  type NodeState,
  type ProgressData,
} from "./model";

const MARK: Record<
  NodeState,
  { tone?: "accent" | "warn" | "muted"; badge: string; dim?: boolean }
> = {
  read: { tone: "accent", badge: "read" },
  stale: { tone: "warn", badge: "stale" },
  unread: { tone: "muted", badge: "unread", dim: true },
};

export function progressCanvasOverlay(data: ProgressData): CanvasOverlay {
  const nodes = nodeStates(data);
  return {
    id: "progress",
    card: (card) => {
      const s =
        card.level === "area"
          ? areaState(data.report, card.id)
          : card.node
            ? (nodes.get(card.node) ?? "unread")
            : null;
      return s ? MARK[s] : null;
    },
  };
}
