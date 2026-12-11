// The canvas's Progress switch: while it is on, the card canvas carries the
// progress overlay (`progressCanvasOverlay`). The data is read again whenever
// progress may have changed: a step read or a checkpoint answered (by the path
// player or the tour, here), and a live refresh of the graph or a return to
// Explore (lessons go stale; `ProgressToggle` asks).
import { onPosted } from "../../api/client";
import { addCanvasOverlay, type CanvasOverlay } from "../canvas/hooks.svelte";
import { progressCanvasOverlay } from "./canvas-overlay";
import { loadProgress, type ProgressData } from "./model";

/** The POSTs that change what the progress report says. */
const WRITES: readonly string[] = ["/api/progress", "/api/checkpoint"];

export class ProgressMode {
  on = $state(false);
  loading = $state(false);
  error = $state<string | null>(null);
  /** The marks of the last report read; null while none is (or after a failed read). */
  marks = $state.raw<CanvasOverlay | null>(null);
  #remove: (() => void) | null = null;
  #stopListening: (() => void) | null = null;
  #run = 0;
  #load: () => Promise<ProgressData>;

  constructor(load: () => Promise<ProgressData> = loadProgress) {
    this.#load = load;
  }

  /** Switch the marks on or off. */
  set(on: boolean): void {
    if (on === this.on) return;
    this.on = on;
    if (on) {
      // Added once, and kept in its place in the overlay list while the data
      // under it is read again: an overlay added after it (a tour's steps, a
      // diff) keeps its badges over these.
      this.#remove = addCanvasOverlay({ id: "progress", card: (card) => this.marks?.card?.(card) ?? null });
      this.#stopListening = onPosted((path) => {
        if (WRITES.includes(path)) void this.load();
      });
      void this.load();
    } else this.#clear();
  }

  toggle(): void {
    this.set(!this.on);
  }

  /** Read progress again; an answer for an earlier call is dropped. */
  async load(): Promise<void> {
    if (!this.on) return;
    const run = ++this.#run;
    this.loading = true;
    this.error = null;
    try {
      const data = await this.#load();
      if (run !== this.#run || !this.on) return;
      this.marks = progressCanvasOverlay(data);
    } catch (e) {
      if (run !== this.#run) return;
      // Marks from older progress must not outlive a failed reload.
      this.marks = null;
      this.error = e instanceof Error ? e.message : "Progress could not be read.";
    } finally {
      if (run === this.#run) this.loading = false;
    }
  }

  #clear(): void {
    this.#run++;
    this.#stopListening?.();
    this.#stopListening = null;
    this.#remove?.();
    this.#remove = null;
    this.marks = null;
    this.error = null;
    this.loading = false;
  }
}

/** The one Progress switch of the page. */
export const progressMode = new ProgressMode();
