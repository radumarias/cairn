// The kept domain view, loaded once and shared by the Structure / Domain switch
// and the Domain canvas. `getDomains` never starts an agent, so asking is cheap.
import { get } from "../../api/client";
import type { DomainView } from "./model";

/** The one line the switch and the view show when no agent has built the view. */
export const NO_AGENT_REASON = "No domain view yet: it is built by a local agent, and none has built one for this repository.";
/** How to build one. */
export const HOW_TO_BUILD = "Run cairn bake with a signed-in local agent (such as Claude Code) to build it.";

class Domains {
  view = $state.raw<DomainView | null>(null);
  error = $state<string | null>(null);
  loading = $state(false);
  #run = 0;
  #loadedFor: number | null = null;

  /** Whether there is a view to show, current or stale. */
  get available(): boolean {
    return this.view !== null && this.view.status !== "agent_required";
  }

  /** Load the view for graph `version`, unless it is already loaded for it. */
  async ensure(version: number): Promise<void> {
    if (this.#loadedFor === version && (this.view || this.loading)) return;
    this.#loadedFor = version;
    await this.load();
  }

  /** Ask the server again; an answer for an earlier call is dropped. */
  async load(): Promise<void> {
    const run = ++this.#run;
    this.loading = true;
    this.error = null;
    try {
      const v = await get("/api/domains");
      if (run !== this.#run) return;
      this.view = v;
    } catch (e) {
      if (run !== this.#run) return;
      this.error = e instanceof Error ? e.message : String(e);
    } finally {
      if (run === this.#run) this.loading = false;
    }
  }

  /** Forget everything, for tests. */
  reset(): void {
    this.#run++;
    this.#loadedFor = null;
    this.view = null;
    this.error = null;
    this.loading = false;
  }
}

export const domains = new Domains();
