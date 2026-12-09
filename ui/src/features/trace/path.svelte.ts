import { get } from "../../api/client";
import { isMore, type Card } from "../canvas/model";
import { makeRoute, type Route, type Trace } from "./marks";

/** One end of the path: enough to name it and ask for the trace. */
export interface End {
  id: string;
  label: string;
}

/**
 * The Path tool's state: two ends, the direction, and the route between them
 * (`getTrace`) ready to draw. One per page; the canvas and the panel share it.
 */
export class PathTool {
  from = $state<End | null>(null);
  to = $state<End | null>(null);
  directed = $state(true);
  trace = $state.raw<Trace | null>(null);
  route = $state.raw<Route | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  /** What a click on the canvas does next, in words. */
  hint = $state<string | null>(null);
  #seq = 0;

  /** The end a click or a search would set next. */
  get next(): "from" | "to" {
    if (!this.from) return "from";
    return this.to ? "from" : "to";
  }

  /** A click on a card of the canvas: the first sets the start, the second the end, a third starts over. */
  pick(card: Card): boolean {
    if (isMore(card)) return false;
    if (!card.node) {
      this.hint = `${card.label} (${card.kind}) is not a file or symbol. Open it, then pick inside.`;
      return card.children === 0;
    }
    this.hint = null;
    this.set({ id: card.node, label: card.label });
    return true;
  }

  /** Set the next end. A third pick drops both and starts a new path. */
  set(end: End): void {
    if (this.next === "to") {
      if (this.from?.id === end.id) return;
      this.to = end;
    } else if (!this.from) {
      // The start was cleared: the end stays.
      if (this.to?.id === end.id) return;
      this.from = end;
    } else {
      this.from = end;
      this.to = null;
    }
    void this.run();
  }

  setEnd(which: "from" | "to", end: End | null): void {
    this[which] = end;
    void this.run();
  }

  setDirected(directed: boolean): void {
    this.directed = directed;
    void this.run();
  }

  swap(): void {
    [this.from, this.to] = [this.to, this.from];
    void this.run();
  }

  clear(): void {
    this.#seq++;
    this.from = this.to = null;
    this.trace = this.route = null;
    this.error = this.hint = null;
    this.loading = false;
  }

  /** Ask for the trace and work out which cards it lies on. A newer ask replaces an older one. */
  async run(): Promise<void> {
    const mine = ++this.#seq;
    const { from, to, directed } = this;
    this.trace = this.route = null;
    this.error = null;
    if (!from || !to) {
      this.loading = false;
      return;
    }
    this.loading = true;
    try {
      const trace = await get("/api/trace", { from: from.id, to: to.id, directed });
      if (mine !== this.#seq) return;
      const route = trace.nodes.length ? await this.#places(trace) : null;
      // Cleared or asked again while the hops' places were loading.
      if (mine !== this.#seq) return;
      this.trace = trace;
      this.route = route;
    } catch (e) {
      if (mine === this.#seq) this.error = e instanceof Error ? e.message : "trace failed";
    } finally {
      if (mine === this.#seq) this.loading = false;
    }
  }

  /** Each hop's cards at every level: its hierarchy item and ancestors, and its area. */
  async #places(trace: Trace): Promise<Route> {
    const [repo, details] = await Promise.all([get("/api/repo"), Promise.all(trace.nodes.map((n) => get("/api/node", { id: n.id })))]);
    const places = details.map((d) => {
      // A throwaway value, not state.
      // eslint-disable-next-line svelte/prefer-svelte-reactivity
      const ids = new Set(d.ancestors.map((a) => a.id));
      const area = repo.areas.find((a) => a.members.some((m) => ids.has(m)));
      if (area) ids.add(area.id);
      return ids;
    });
    return makeRoute(trace, places, details.map((d) => d.ancestors.at(-1)?.id ?? null));
  }
}

export const pathTool = new PathTool();
