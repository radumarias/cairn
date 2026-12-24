/**
 * What the map in Explore shows: what is selected, what is hidden, the way
 * between two files. It lasts as long as the page, so the reader finds the map
 * as it was left. Lessons and the search open it at a file.
 */
import { placeOf, type CodeFile, type CodeSymbol, type Codebase, type Place } from "./codebase";
import type { Hidden } from "./links";
import type { Colouring } from "./scene";

export type Selection = { type: "file" | "symbol" | "layer"; i: number };
export type Tab = "info" | "files" | "path";

class Explore {
  selected = $state.raw<Selection | null>(null);
  symbols = $state(false);
  colour = $state<Colouring>("category");
  hidden = $state.raw<Hidden>({});
  /** The code under the map. */
  code = $state.raw<Place | null>(null);
  /** The filter panel, and the list of layers, are open. */
  panel = $state(false);
  layers = $state(true);
  tab = $state<Tab>("info");
  /** The map goes to the file that is selected; else it shows everything. */
  close = $state(false);
  /** Shows what a change to the selection would touch. */
  reaching = $state(false);
  /** The layer whose links with the selected one are shown alone. */
  pair = $state<number | null>(null);
  /** The two files to find a way between, by number. */
  from = $state<number | null>(null);
  to = $state<number | null>(null);
  /** The step of that way the reader is at. */
  step = $state<number | null>(null);

  get path(): boolean {
    return this.tab === "path";
  }

  #select(to: Selection | null, close: boolean): void {
    this.selected = to;
    this.tab = "info";
    this.close = close;
    this.reaching = false;
    this.pair = null;
  }

  /** Selects nothing. */
  clear(): void {
    this.#select(null, false);
    this.code = null;
  }

  /** `close`: the map goes there. The code follows if it is open. */
  file(f: CodeFile, close = true): void {
    this.#select({ type: "file", i: f.i }, close);
    if (this.code) this.code = { file: f.path, span: null };
  }

  /** `open`: with its code. */
  symbol(cb: Codebase, s: CodeSymbol, { close = true, open = false } = {}): void {
    this.#select({ type: "symbol", i: s.i }, close);
    if (open || this.code) this.code = placeOf(cb, s);
  }

  layer(i: number): void {
    this.#select({ type: "layer", i }, false);
    this.code = null;
  }

  /** Opens the panel for the way between two files, from this one if there is none yet. */
  openPath(from: number | null): void {
    this.tab = "path";
    this.from ??= from;
    this.reaching = false;
    this.code = null;
  }
  closePath(): void {
    this.tab = "info";
    this.code = null;
  }
  /** Other files, and no step of the way between them yet. */
  ends(from: number | null, to: number | null): void {
    this.from = from;
    this.to = to;
    this.step = null;
    this.code = null;
  }

  /**
   * A new graph numbers everything anew: what was chosen is looked up in it, and
   * let go of when it is gone.
   */
  follow(old: Codebase, cb: Codebase): void {
    const fileIn = (i: number | null) => (i === null ? null : (cb.file(old.files[i]!.path)?.i ?? null));
    const layerIn = (i: number) => {
      const at = cb.layers.findIndex((l) => l.id === old.layers[i]!.id);
      return at < 0 ? null : at;
    };
    const s = this.selected;
    if (s) {
      const i = s.type === "file" ? fileIn(s.i) : s.type === "layer" ? layerIn(s.i) : (cb.symbol(old.symbols[s.i]!.id)?.i ?? null);
      this.selected = i === null ? null : { type: s.type, i };
      if (i === null) this.reaching = false;
    }
    if (this.pair !== null) this.pair = layerIn(this.pair);
    const from = fileIn(this.from);
    const to = fileIn(this.to);
    if (from === null || to === null) this.step = null;
    this.from = from;
    this.to = to;
    const layers = this.hidden.layer;
    if (layers) this.hidden = { ...this.hidden, layer: new Set([...layers].flatMap((i) => layerIn(Number(i)) ?? [])) };
  }
}

export const explore = new Explore();
