// Learning progress: colour what the learner has read, not yet read, or read
// before its code changed. Areas follow their coverage; items that stand for a
// graph node follow the path steps that focus it. A failed load clears the
// data and rejects, so the map turns the overlay off instead of showing old colours.
// An area counts as read once any of its nodes is read (the page shows the exact share).
import {
  areaState,
  loadProgress,
  nodeStates,
  type NodeState,
  type ProgressData,
} from "../../progress/model";
import type { MapItem } from "../model";
import { defineOverlay, type NodeStyle } from "../style";

export const PROGRESS_COLORS: Record<NodeState, string> = {
  read: "#16a34a",
  stale: "#d97706",
  unread: "#a8a29e",
};

let data: ProgressData | null = null;
let loads = 0;
let nodes = new Map<string, NodeState>();

/** For tests: set the data `prepare` would load. */
export function setProgressData(d: ProgressData | null): void {
  data = d;
  nodes = d ? nodeStates(d) : new Map();
}

function stateOf(item: MapItem): NodeState | null {
  if (!data) return null;
  if (item.kind === "area") return areaState(data.report, item.key);
  return item.node ? (nodes.get(item.node) ?? "unread") : null;
}

export default defineOverlay({
  id: "progress",
  label: "Learning progress",
  description:
    "Colours what you have read, not yet read, or read before the code changed.",
  legend: [
    { label: "Read", color: PROGRESS_COLORS.read },
    { label: "Unread", color: PROGRESS_COLORS.unread },
    { label: "Stale", color: PROGRESS_COLORS.stale },
  ],
  async prepare() {
    const mine = ++loads;
    setProgressData(null);
    try {
      const d = await loadProgress();
      if (mine === loads) setProgressData(d);
    } catch (e) {
      if (mine === loads) throw e;
    }
  },
  node: (item, base): Partial<NodeStyle> | void => {
    const s = stateOf(item);
    if (!s) return { opacity: base.opacity * 0.5 };
    return {
      color: PROGRESS_COLORS[s],
      opacity: base.opacity * (s === "unread" ? 0.6 : 1),
      forceLabel: base.forceLabel || s === "stale",
    };
  },
});
