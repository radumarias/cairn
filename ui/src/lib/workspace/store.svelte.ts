import { getContext, setContext } from "svelte";
import type { WorkspaceData } from "./data";
import {
  initialState,
  reduce,
  scopeOf,
  type Action,
  type Category,
  type Crumb,
  type Granularity,
  type PanelTab,
  type Persona,
  type Tool,
  type WorkspaceLocation,
  type WorkspaceState,
} from "./model";
import { buildTrail, rootTrail } from "./trail";

/**
 * The workspace's shared state: one instance per page, given to the canvas
 * view and the side panel. Fields are read-only; change them with the methods,
 * which run the pure transitions in `model.ts`.
 */
export class Workspace {
  #state: WorkspaceState;
  /** The selection whose breadcrumb is loading, and the breadcrumb last set for a selection. */
  #pending: string | null = null;
  #resolved: { node: string; trail: readonly Crumb[] } | null = null;
  /** The graph the breadcrumb was resolved against; a new one resolves it again. */
  #data: WorkspaceData | null = null;

  constructor(init: Partial<WorkspaceState> = {}) {
    this.#state = $state(initialState(init));
  }

  /** A copy of the whole state, for tests and debugging. */
  get snapshot(): WorkspaceState {
    return $state.snapshot(this.#state) as WorkspaceState;
  }

  get view(): string { return this.#state.view; }
  get selection(): string | null { return this.#state.selection; }
  get trail(): readonly Crumb[] { return this.#state.trail; }
  /** The deepest breadcrumb step that is not a symbol: what the Files tab lists. */
  get scope(): Crumb | null { return scopeOf(this.#state.trail); }
  get persona(): Persona { return this.#state.persona; }
  get granularity(): Granularity { return this.#state.granularity; }
  get hidden(): readonly Category[] { return this.#state.hidden; }
  get tool(): Tool { return this.#state.tool; }
  get tab(): PanelTab { return this.#state.tab; }

  dispatch(a: Action): void {
    const cur = this.#state;
    const next = reduce(cur, a);
    if (next === cur) return;
    // Field by field, so a reader of one field is not woken by a change to another.
    for (const k of Object.keys(next) as (keyof WorkspaceState)[]) {
      if (next[k] !== cur[k]) (cur as unknown as Record<string, unknown>)[k] = next[k];
    }
  }

  setView(view: string): void { this.dispatch({ type: "view", view }); }
  /** Select a node (it opens in the Info tab), or clear the selection with null. */
  select(node: string | null): void { this.dispatch({ type: "select", node }); }
  /** Go up one breadcrumb level. */
  up(): void { this.dispatch({ type: "up" }); }
  /** Cut the breadcrumb back to step `index`. */
  jump(index: number): void { this.dispatch({ type: "jump", index }); }
  /** Go one level down, into `crumb`. */
  drill(crumb: Crumb): void { this.dispatch({ type: "drill", crumb }); }
  setPersona(persona: Persona): void { this.dispatch({ type: "persona", persona }); }
  setGranularity(granularity: Granularity): void { this.dispatch({ type: "granularity", granularity }); }
  toggleCategory(category: Category): void { this.dispatch({ type: "toggle-category", category }); }
  showAllCategories(): void { this.dispatch({ type: "show-all-categories" }); }
  setTool(tool: Tool): void { this.dispatch({ type: "tool", tool }); }
  setTab(tab: PanelTab): void { this.dispatch({ type: "tab", tab }); }
  applyLocation(location: WorkspaceLocation): void { this.dispatch({ type: "location", location }); }

  /**
   * Fill the breadcrumb for the current selection from the graph: repository,
   * area, module, file, symbol. With nothing selected and no breadcrumb yet,
   * the breadcrumb is the repository root. An answer that arrives after the
   * selection changed is dropped.
   */
  async resolveTrail(data: WorkspaceData): Promise<void> {
    const fresh = data !== this.#data;
    if (fresh) {
      this.#data = data;
      this.#resolved = null;
      this.#pending = null;
    }
    const node = this.selection;
    const last = this.trail.at(-1);
    if (node === null) {
      if (this.trail.length) return;
      const repo = await data.repo();
      if (this.#data === data && this.selection === null && this.trail.length === 0) this.dispatch({ type: "trail", trail: rootTrail(repo), for: null });
      return;
    }
    if (!fresh && last && last.node === node && this.trail.length > 1) return;
    // Already resolved (a node with no place in the hierarchy keeps a short breadcrumb), or on its way.
    if (this.#resolved?.node === node && this.#resolved.trail === this.trail) return;
    if (this.#pending === node) return;
    this.#pending = node;
    try {
      const [repo, detail] = await Promise.all([data.repo(), data.node(node)]);
      // The graph changed while this was loading: the newer call answers.
      if (this.#data !== data) return;
      // A node outside the hierarchy (an external one) still has the repository to go back to.
      const trail = buildTrail(repo, detail.ancestors);
      this.dispatch({ type: "trail", trail: trail.length ? trail : rootTrail(repo), for: node });
      if (this.selection === node) this.#resolved = { node, trail: this.trail };
    } finally {
      if (this.#data === data && this.#pending === node) this.#pending = null;
    }
  }
}

const KEY = Symbol("cairn.workspace");

/** Make `ws` the workspace of this component and its children. */
export function provideWorkspace(ws: Workspace): Workspace {
  return setContext(KEY, ws);
}

/** The workspace an ancestor provided. */
export function useWorkspace(): Workspace {
  const ws = getContext<Workspace | undefined>(KEY);
  if (!ws) throw new Error("useWorkspace: no workspace; the shell provides one");
  return ws;
}
