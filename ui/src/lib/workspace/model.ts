// The workspace's shared state and its transitions, as pure functions. The
// reactive store (`store.svelte.ts`) wraps these; tests drive them directly.

/** How much the workspace shows. The switch and its defaults arrive with the persona task. */
export type Persona = "overview" | "learn" | "deep";
export const PERSONAS: readonly Persona[] = ["overview", "learn", "deep"];

/** Whether the canvas shows files only or files with their symbols. */
export type Granularity = "files" | "symbols";

/** A file's category. Mirrors the contract's coming `category` field; filters hide categories. */
export type Category = "code" | "config" | "docs" | "infra" | "data" | "test";
export const CATEGORIES: readonly Category[] = ["code", "config", "docs", "infra", "data", "test"];

/** What a click on the canvas does: select a card, or pick the ends of a path. */
export type Tool = "select" | "path";

export type PanelTab = "info" | "files" | "tour";
export const PANEL_TABS: readonly PanelTab[] = ["info", "files", "tour"];

/** The levels of the breadcrumb, root first. `system` is the root of a system of repositories; `repo` is then its first step. */
export type CrumbLevel = "system" | "repo" | "area" | "package" | "module" | "file" | "symbol";

/** One step of the breadcrumb. */
export interface Crumb {
  /** A hierarchy id (`repo`, `mod:src`, `file:src/a.rs`, `sym:...`) or an area id. */
  id: string;
  level: CrumbLevel;
  label: string;
  /** The graph node this step stands for, when it has one (files and symbols do). */
  node: string | null;
}

export interface WorkspaceState {
  /** The canvas view on screen, by id (`start`, `map`, `trace`, ...). */
  view: string;
  /** The selected graph node, shown in the Info tab. */
  selection: string | null;
  /**
   * The breadcrumb, root first. When a node is selected its last step stands for
   * that node; otherwise the last step is the scope the canvas and Files tab show.
   */
  trail: Crumb[];
  persona: Persona;
  granularity: Granularity;
  /** Categories filtered out. Empty: everything is shown. */
  hidden: Category[];
  tool: Tool;
  tab: PanelTab;
}

export const DEFAULT_VIEW = "start";

export function initialState(over: Partial<WorkspaceState> = {}): WorkspaceState {
  return {
    view: DEFAULT_VIEW,
    selection: null,
    trail: [],
    persona: "learn",
    granularity: "files",
    hidden: [],
    tool: "select",
    tab: "info",
    ...over,
  };
}

/** What the URL fragment says about the workspace; `undefined` leaves a field as it is. */
export interface WorkspaceLocation {
  view?: string;
  node?: string | null;
}

export type Action =
  | { type: "view"; view: string }
  | { type: "select"; node: string | null }
  | { type: "trail"; trail: Crumb[]; for: string | null }
  | { type: "up" }
  | { type: "jump"; index: number }
  | { type: "drill"; crumb: Crumb }
  | { type: "persona"; persona: Persona }
  | { type: "granularity"; granularity: Granularity }
  | { type: "toggle-category"; category: Category }
  | { type: "show-all-categories" }
  | { type: "tool"; tool: Tool }
  | { type: "tab"; tab: PanelTab }
  | { type: "location"; location: WorkspaceLocation };

function select(s: WorkspaceState, node: string | null): WorkspaceState {
  // The same node again (a fragment that repeats it) leaves the panel on the tab the reader chose.
  if (node === s.selection) return s;
  // Cleared from outside (the map moved to an item with no node): the old path no longer
  // says where the reader is, so only the root stays. Esc and the breadcrumb cut the path
  // themselves before the fragment changes, so they keep their scope.
  if (node === null) return { ...s, selection: null, trail: s.trail.slice(0, 1) };
  // A step already on the breadcrumb: cut back to it at once, no request needed.
  const at = s.trail.findIndex((c) => c.node === node);
  // Otherwise keep only the root until the new breadcrumb is resolved.
  const trail = at >= 0 ? s.trail.slice(0, at + 1) : s.trail.slice(0, 1);
  return { ...s, selection: node, trail, tab: "info" };
}

/** The state after `a`. Never mutates `s`; returns `s` itself when nothing changes. */
export function reduce(s: WorkspaceState, a: Action): WorkspaceState {
  switch (a.type) {
    case "view":
      return a.view === s.view ? s : { ...s, view: a.view };
    case "select":
      return select(s, a.node);
    case "trail":
      // A late answer for a node no longer selected is dropped.
      return a.for === s.selection ? { ...s, trail: a.trail } : s;
    case "up": {
      if (s.trail.length <= 1) return s.selection ? { ...s, selection: null } : s;
      const trail = s.trail.slice(0, -1);
      return { ...s, trail, selection: trail.at(-1)!.node };
    }
    case "jump": {
      if (a.index < 0 || a.index >= s.trail.length) return s;
      if (a.index === s.trail.length - 1) return s;
      const trail = s.trail.slice(0, a.index + 1);
      return { ...s, trail, selection: trail.at(-1)!.node };
    }
    case "drill": {
      const trail = [...s.trail, a.crumb];
      return { ...s, trail, selection: a.crumb.node, tab: a.crumb.node ? "info" : s.tab };
    }
    case "persona":
      return a.persona === s.persona ? s : { ...s, persona: a.persona };
    case "granularity":
      return a.granularity === s.granularity ? s : { ...s, granularity: a.granularity };
    case "toggle-category": {
      const hidden = s.hidden.includes(a.category)
        ? s.hidden.filter((c) => c !== a.category)
        : CATEGORIES.filter((c) => c === a.category || s.hidden.includes(c));
      return { ...s, hidden };
    }
    case "show-all-categories":
      return s.hidden.length ? { ...s, hidden: [] } : s;
    case "tool":
      return a.tool === s.tool ? s : { ...s, tool: a.tool };
    case "tab":
      return a.tab === s.tab ? s : { ...s, tab: a.tab };
    case "location": {
      let next = s;
      if (a.location.view !== undefined) next = reduce(next, { type: "view", view: a.location.view });
      if (a.location.node !== undefined) next = reduce(next, { type: "select", node: a.location.node });
      return next;
    }
  }
}

/** Whether `category` is shown under the current filter. */
export function isShown(s: Pick<WorkspaceState, "hidden">, category: Category): boolean {
  return !s.hidden.includes(category);
}

/** The scope: the deepest breadcrumb step that is not a symbol, or null before anything is known. */
export function scopeOf(trail: readonly Crumb[]): Crumb | null {
  for (let i = trail.length - 1; i >= 0; i--) if (trail[i]!.level !== "symbol") return trail[i]!;
  return null;
}
