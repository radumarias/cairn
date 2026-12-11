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

// The colours are the theme's tokens (the card canvas uses the same ones), read
// from the page when asked, so the light theme and the card view agree. Sigma
// needs a concrete colour, not `var(--x)`; the fallbacks are the dark values.
const TOKENS: Record<NodeState, [name: string, fallback: string]> = {
  read: ["--accent", "#3cc8b4"],
  stale: ["--warn", "#f0b44c"],
  unread: ["--faint", "#848f9c"],
};

let resolved: { theme: string; colors: Record<NodeState, string> } | null = null;

function resolveColors(): Record<NodeState, string> {
  const root = document.documentElement;
  const theme = root.dataset.theme ?? "";
  if (resolved?.theme === theme) return resolved.colors;
  const css = getComputedStyle(root);
  const pick = ([name, fallback]: [string, string]) => css.getPropertyValue(name).trim() || fallback;
  const colors = { read: pick(TOKENS.read), stale: pick(TOKENS.stale), unread: pick(TOKENS.unread) };
  // Without the stylesheet (a test) the fallbacks are not kept, so a later load is read afresh.
  if (Object.values(TOKENS).every(([n]) => css.getPropertyValue(n).trim())) resolved = { theme, colors };
  return colors;
}

export const PROGRESS_COLORS: Record<NodeState, string> = {
  get read() { return resolveColors().read; },
  get stale() { return resolveColors().stale; },
  get unread() { return resolveColors().unread; },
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
    { label: "Read", get color() { return PROGRESS_COLORS.read; } },
    { label: "Unread", get color() { return PROGRESS_COLORS.unread; } },
    { label: "Stale", get color() { return PROGRESS_COLORS.stale; } },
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
