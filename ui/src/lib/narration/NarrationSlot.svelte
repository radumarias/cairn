<script lang="ts">
  import type { Snippet } from "svelte";
  import { ApiError, get, post, type Schemas } from "../../api/client";
  import CitedSentences from "./CitedSentences.svelte";
  import { readerLevel, type ReaderLevel } from "./level.svelte";

  /** What shows when no agent has written a narration: the node's own words. */
  export interface Fallback {
    signature?: string | null;
    doc?: string | null;
    summary?: string | null;
  }

  let {
    kind,
    id,
    fallback = {},
    fallbackView,
    level,
    generate = true,
    oncite,
    onclose,
    heading,
  }: {
    kind: Schemas["SlotKind"];
    id: string;
    fallback?: Fallback;
    /** Renders the fallback instead of `fallback`, for a host with its own layout. */
    fallbackView?: Snippet;
    /** Overrides the reader level chosen in Settings. */
    level?: ReaderLevel;
    /** Ask the agent for a narration when none is cached. Default true. */
    generate?: boolean;
    /** Called when a citation is opened, so the host can also move the map. */
    oncite?: (c: Schemas["Citation"]) => boolean | void;
    /** Called when a citation the host showed itself (`oncite` returned true) is closed. */
    onclose?: () => void;
    /** Shown above the agent's sentences, to keep the host's own headings when the fallback is replaced. */
    heading?: Snippet;
  } = $props();

  const lvl = $derived(level ?? readerLevel.value);

  type State =
    | { status: "loading" }
    | { status: "ready"; view: Schemas["NarrationView"] }
    | { status: "failed"; message: string; notFound: boolean };
  let vs = $state<State>({ status: "loading" });
  /** A write the reader asked for (Explain, Write again) is running. */
  let writing = $state(false);
  /** What came of the reader's last write, when it did not give a fresh narration. */
  let note = $state<string | null>(null);
  /** Aborts the reader's write when the slot changes or the host goes away. */
  let writeCtl: AbortController | null = null;

  $effect(() => {
    const k = kind, i = id, l = lvl, gen = generate;
    const ctl = new AbortController();
    vs = { status: "loading" };
    note = null;
    writing = false;
    (async () => {
      try {
        let view = await get("/api/narration", { kind: k, id: i, level: l }, { signal: ctl.signal });
        if (view.narration === null && view.agent_ready && gen) {
          // A failed write keeps the empty view: the fallback shows.
          view = await post("/api/narration", { kind: k, id: i, level: l }, { signal: ctl.signal }).catch((e) => {
            if (ctl.signal.aborted) throw e;
            return view;
          });
        }
        vs = { status: "ready", view };
      } catch (e) {
        if (ctl.signal.aborted) return;
        vs = {
          status: "failed",
          message: e instanceof Error ? e.message : "could not load the narration",
          notFound: e instanceof ApiError && e.status === 404,
        };
      }
    })();
    return () => {
      ctl.abort();
      writeCtl?.abort();
    };
  });

  /**
   * Asks the agent to write the slot now: the first time (Explain), or again
   * when the code changed (a stale narration). The server calls the agent for
   * a slot whose cached narration is missing or stale, and returns a fresh one
   * as it is.
   */
  async function write() {
    writeCtl?.abort();
    const ctl = new AbortController();
    writeCtl = ctl;
    writing = true;
    note = null;
    try {
      const view = await post("/api/narration", { kind, id, level: lvl }, { signal: ctl.signal });
      if (ctl.signal.aborted) return;
      vs = { status: "ready", view };
      if (!view.narration) note = view.agent_ready ? "Nothing was written: the agent's answer cited no code." : "No agent is ready. Settings lists the agents.";
      else if (view.stale) note = "The agent could not write it again, so the old explanation stays.";
    } catch (e) {
      if (ctl.signal.aborted) return;
      note = `Could not ask the agent: ${e instanceof Error ? e.message : "unknown error"}`;
    } finally {
      if (!ctl.signal.aborted) writing = false;
    }
  }

  const narration = $derived(vs.status === "ready" ? vs.view.narration : null);
  const stale = $derived(vs.status === "ready" && vs.view.stale);
  /** An agent was ready at the server's last detection: otherwise no button offers to ask one. */
  const canWrite = $derived(vs.status === "ready" && vs.view.agent_ready);
  const hasFallback = $derived(Boolean(fallback.signature || fallback.doc || fallback.summary));
</script>

<div class="slot" data-slot-kind={kind} data-slot-id={id}>
  {#if narration}
    {#if stale}
      <p class="stale">
        <span class="badge">stale</span> The code changed after this was written.
        {#if canWrite}<button type="button" class="write" disabled={writing} onclick={write}>{writing ? "Writing..." : "Write it again"}</button>{/if}
      </p>
    {/if}
    {@render heading?.()}
    <CitedSentences paragraphs={[narration]} {oncite} {onclose} />
  {:else}
    <!-- The code's own words show at once, also while the agent writes. -->
    {#if vs.status === "loading"}
      <p class="muted" role="status">{generate ? "Writing the explanation..." : "Looking for an explanation..."}</p>
    {:else if vs.status === "failed"}
      <!-- A host that only reads the cache stays quiet: a slot with no source, for one, has none. -->
      {#if generate}<p class="muted" role="status">No explanation available: {vs.message}</p>{/if}
    {:else if generate}
      <p class="muted fallback-note">No agent explanation yet. Showing what the code says about itself.</p>
    {/if}
    {#if fallbackView}
      {@render fallbackView()}
    {:else}
      {#if fallback.signature}<pre class="signature">{fallback.signature}</pre>{/if}
      {#if fallback.doc}<p class="doc">{fallback.doc}</p>
      {:else if fallback.summary}<p class="doc">{fallback.summary}</p>{/if}
      {#if !hasFallback}<p class="muted">Nothing to show for this yet.</p>{/if}
    {/if}
    {#if canWrite || (vs.status === "failed" && !vs.notFound)}
      <p><button type="button" class="write" disabled={writing} onclick={write}>{writing ? "Writing..." : "Explain with the agent"}</button></p>
    {/if}
  {/if}
  {#if note}<p class="muted" role="status">{note}</p>{/if}
</div>

<style>
  .slot { margin: var(--space-2, 8px) 0; }
  .muted { color: var(--muted, inherit); margin: 0 0 4px; }
  .badge {
    font-size: 0.75em; text-transform: uppercase; padding: 0 0.4em; border-radius: 4px;
    color: var(--warn, inherit); border: 1px solid var(--warn, currentColor);
  }
  .stale { margin: 0 0 4px; font-size: 0.9em; }
  .write { margin-left: var(--space-1, 4px); font-size: var(--text-sm, 0.9em); }
  .signature { margin: 0 0 4px; overflow-x: auto; font-family: var(--mono, monospace); }
  .doc { margin: 0; }
</style>
