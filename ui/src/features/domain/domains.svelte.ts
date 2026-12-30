// The kept domain view, loaded once and shared by the Structure / Domain switch
// and the Domain canvas. `getDomains` never starts an agent, so asking is cheap.
import { get } from "../../api/client";
import type { DomainView } from "./model";

/** The one line the switch and the view show when no agent has built the view. */
export const NO_AGENT_REASON = "No domain view yet: it is built by a local agent, and none has built one for this repository.";
/** The line shown when a view is kept but nothing in it cites the code any more. */
export const ALL_GONE_REASON = "The kept domain view no longer matches the code: everything it cited is gone. Build it again.";

class Domains {
  view = $state.raw<DomainView | null>(null);
  error = $state<string | null>(null);
  loading = $state(false);
  /** The flow open in the panel and the step the reader is on: kept here, because a new graph draws the view again. */
  open = $state<string | null>(null);
  step = $state(0);
  #run = 0;
  #loadedFor: number | null = null;

  /** Whether there is a view to show, current or stale. */
  get available(): boolean {
    return this.view !== null && this.view.status !== "agent_required" && this.view.domains.length > 0;
  }

  /** Why there is no view to show, as one line; null when there is one. */
  get reason(): string | null {
    if (this.available) return null;
    if (this.error) return `The domain view could not be loaded: ${this.error}`;
    if (this.view?.status === "stale") return ALL_GONE_REASON;
    return NO_AGENT_REASON;
  }

  /**
   * Load the view for graph `version` once. A failed load is not repeated for the
   * same version (no request loop); `load()` asks again on demand.
   */
  ensure(version: number): void {
    if (this.#loadedFor === version) return;
    this.#loadedFor = version;
    void this.load();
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
    this.open = null;
    this.step = 0;
  }
}

export const domains = new Domains();
