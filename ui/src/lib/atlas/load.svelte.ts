/** Fetches the codebase for the Learn, Explore and Flows views, once for each graph. */
import { ApiError, get } from "../../api/client";
import { live } from "../live";
import { Codebase } from "./codebase";
import { explore } from "./explore.svelte";
import { progress } from "./progress.svelte";

class Loader {
  codebase = $state.raw<Codebase | null>(null);
  error = $state<string | null>(null);
  #version = -1;
  #turn = 0;

  /** Loads the current graph unless it is there already. A view calls it when it opens; a new graph opens it again. */
  async open(): Promise<void> {
    void progress.load();
    if (this.codebase && this.#version === live.version) return;
    const turn = ++this.#turn;
    const version = live.version;
    try {
      const [atlas, trail] = await Promise.all([get("/api/atlas"), get("/api/trail")]);
      if (turn !== this.#turn) return;
      const cb = new Codebase(atlas, trail);
      if (this.codebase) explore.follow(this.codebase, cb);
      this.codebase = cb;
      this.#version = version;
      this.error = null;
    } catch (e) {
      // What is on the page stays: an older picture beats none.
      if (turn === this.#turn) this.error = e instanceof ApiError ? e.message : "The server did not answer.";
    }
  }

  retry(): void {
    this.error = null;
    void this.open();
  }
}

export const loader = new Loader();
