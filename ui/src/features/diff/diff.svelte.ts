// Diff mode: the nodes changed since a git revision and their blast radius,
// drawn on the card canvas as an overlay and listed in the side panel.
import { get, type Schemas } from "../../api/client";
import { addCanvasOverlay } from "../canvas/hooks.svelte";
import type { Card } from "../canvas/model";

export type DiffOverlay = Schemas["DiffOverlay"];

/* eslint-disable svelte/prefer-svelte-reactivity -- built once per answer, never mutated */
/** How the cards of a diff are marked; `null` leaves a card alone. */
export function markFor(
  diff: DiffOverlay,
  areas: ReadonlyMap<string, readonly string[]>,
): (card: Card) => { tone: "danger" | "warn"; badge: string } | null {
  const changed = new Set(diff.changed);
  const affected = new Set(diff.affected);
  const changedItems = new Set(diff.changed_items);
  const affectedItems = new Set(diff.affected_items);
  const CHANGED = { tone: "danger", badge: "changed" } as const;
  const AFFECTED = { tone: "warn", badge: "affected" } as const;
  return (card) => {
    if (card.node && changed.has(card.node)) return CHANGED;
    if (card.node && affected.has(card.node)) return AFFECTED;
    // An area's members are hierarchy items, so they are looked up among the items.
    const members = areas.get(card.id);
    if (members) {
      if (members.some((m) => changedItems.has(m))) return CHANGED;
      if (members.some((m) => affectedItems.has(m))) return AFFECTED;
      return null;
    }
    if (changedItems.has(card.id)) return CHANGED;
    if (affectedItems.has(card.id)) return AFFECTED;
    return null;
  };
}

class DiffMode {
  on = $state(false);
  loading = $state(false);
  error = $state<string | null>(null);
  overlay = $state.raw<DiffOverlay | null>(null);
  #remove: (() => void) | null = null;
  #run = 0;

  /** Switch the mode on or off. */
  set(on: boolean): void {
    if (on === this.on) return;
    this.on = on;
    if (on) void this.load();
    else this.#clear();
  }

  toggle(): void {
    this.set(!this.on);
  }

  /** Ask the server again (the graph changed); an answer for an earlier call is dropped. */
  async load(): Promise<void> {
    const run = ++this.#run;
    this.loading = true;
    this.error = null;
    try {
      const [diff, repo] = await Promise.all([get("/api/diff"), get("/api/repo").catch(() => null)]);
      if (run !== this.#run || !this.on) return;
      this.overlay = diff;
      this.#remove?.();
      this.#remove = null;
      if (diff.status === "ready") {
        const areas = new Map((repo?.areas ?? []).map((a) => [a.id, a.members] as const));
        const mark = markFor(diff, areas);
        this.#remove = addCanvasOverlay({ id: "diff", card: mark });
      }
    } catch (e) {
      if (run === this.#run) {
        // Marks from an earlier graph must not outlive a failed reload.
        this.#remove?.();
        this.#remove = null;
        this.overlay = null;
        this.error = e instanceof Error ? e.message : "The diff could not be read.";
      }
    } finally {
      if (run === this.#run) this.loading = false;
    }
  }

  #clear(): void {
    this.#run++;
    this.#remove?.();
    this.#remove = null;
    this.overlay = null;
    this.error = null;
    this.loading = false;
  }
}

/** The one diff mode of the page. */
export const diffMode = new DiffMode();
