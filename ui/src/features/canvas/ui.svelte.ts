// The canvas's own interaction state, shared with its node and edge components
// through context: what is hovered, what is selected, and what a click does.
import { getContext, setContext } from "svelte";
import type { Card } from "./model";

// Replaced whole, never changed in place: plain collections are enough.
const NONE: ReadonlyMap<string, ReadonlySet<string>> = new Map();
const NO_IDS: ReadonlySet<string> = new Set();

export class CanvasUi {
  /** The card under the pointer or keyboard focus. */
  hover = $state<string | null>(null);
  /** Card id to the cards it shares an edge with, on this screen. */
  near = $state.raw<ReadonlyMap<string, ReadonlySet<string>>>(NONE);
  /** The graph node selected in the workspace. */
  selection = $state<string | null>(null);
  /** Cards ringed by a tour focus, by card id. */
  focused = $state.raw<ReadonlySet<string>>(NO_IDS);

  constructor(
    /** Open a card: drill into it, select it, or unfold a `+N more`. `container` is the box it sits in. */
    readonly open: (card: Card, container: Card | null) => void,
  ) {}

  /** Whether `id` is lit by the hover: the hovered card or one of its neighbours. */
  lit(id: string): boolean {
    return this.hover !== null && (this.hover === id || (this.near.get(this.hover)?.has(id) ?? false));
  }

  /** Whether `id` is faded: something is hovered and `id` is not lit. */
  dim(id: string): boolean {
    return this.hover !== null && !this.lit(id);
  }
}

const KEY = Symbol("cairn.canvas");

export function provideCanvasUi(ui: CanvasUi): CanvasUi {
  return setContext(KEY, ui);
}

export function useCanvasUi(): CanvasUi {
  const ui = getContext<CanvasUi | undefined>(KEY);
  if (!ui) throw new Error("useCanvasUi: no canvas");
  return ui;
}
