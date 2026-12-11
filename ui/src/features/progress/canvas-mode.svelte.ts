// The canvas's Progress switch: while it is on, the card canvas carries the
// progress overlay (`progressCanvasOverlay`). The data is read again whenever
// progress may have changed: a step read or a checkpoint answered (by the path
// player or the tour, here), and a live refresh of the graph or a return to
// Explore (lessons go stale; `ProgressToggle` asks).
import { get, onPosted } from "../../api/client";
import { live } from "../../lib/live";
import { addCanvasOverlay, type CanvasOverlay } from "../canvas/hooks.svelte";
import { progressCanvasOverlay } from "./canvas-overlay";
import type { PathList, ProgressReport } from "./model";

/** The two reads behind the marks. Tests pass fakes. */
export interface ProgressSource {
  report(): Promise<ProgressReport>;
  paths(): Promise<PathList>;
}

const http: ProgressSource = { report: () => get("/api/progress"), paths: () => get("/api/paths") };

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
  #source: ProgressSource;
  /** The curriculum changes only with the graph: kept per `live.version`, while a step read re-reads the report alone. */
  #paths: { version: number; list: Promise<PathList> } | null = null;

  constructor(source: ProgressSource = http) {
    this.#source = source;
  }

  /** Switch the marks on or off. */
  set(on: boolean): void {
    if (on === this.on) return;
    this.on = on;
    if (on) {
      // Added once, as a background layer: a tour's steps, a diff or change
      // prep keep their badges over these, and the cards they point at are not faded.
      this.#remove = addCanvasOverlay({ id: "progress", layer: "under", card: (card) => this.marks?.card?.(card) ?? null });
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
      const version = live.version;
      if (this.#paths?.version !== version) this.#paths = { version, list: this.#source.paths() };
      const [report, paths] = await Promise.all([this.#source.report(), this.#paths.list]);
      if (run !== this.#run || !this.on) return;
      this.marks = progressCanvasOverlay({ report, paths });
    } catch (e) {
      // A failed read of the curriculum is not kept.
      this.#paths = null;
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
