<script lang="ts">
  import { get, post, type Schemas } from "../../api/client";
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
    level,
    generate = true,
    oncite,
  }: {
    kind: Schemas["SlotKind"];
    id: string;
    fallback?: Fallback;
    /** Overrides the reader level chosen in Settings. */
    level?: ReaderLevel;
    /** Ask the agent for a narration when none is cached. Default true. */
    generate?: boolean;
    /** Called when a citation is opened, so the host can also move the map. */
    oncite?: (c: Schemas["Citation"]) => void;
  } = $props();

  const lvl = $derived(level ?? readerLevel.value);

  type State =
    | { status: "loading" }
    | { status: "ready"; view: Schemas["NarrationView"] }
    | { status: "failed"; message: string };
  let vs = $state<State>({ status: "loading" });

  $effect(() => {
    const k = kind, i = id, l = lvl, gen = generate;
    const ctl = new AbortController();
    vs = { status: "loading" };
    (async () => {
      try {
        let view = await get("/api/narration", { kind: k, id: i, level: l }, { signal: ctl.signal });
        if (view.narration === null && gen) {
          // A failed write keeps the empty view: the fallback shows.
          view = await post("/api/narration", { kind: k, id: i, level: l }, { signal: ctl.signal }).catch((e) => {
            if (ctl.signal.aborted) throw e;
            return view;
          });
        }
        vs = { status: "ready", view };
      } catch (e) {
        if (ctl.signal.aborted) return;
        vs = { status: "failed", message: e instanceof Error ? e.message : "could not load the narration" };
      }
    })();
    return () => ctl.abort();
  });

  const narration = $derived(vs.status === "ready" ? vs.view.narration : null);
  const hasFallback = $derived(Boolean(fallback.signature || fallback.doc || fallback.summary));
</script>

<div class="slot" data-slot-kind={kind} data-slot-id={id}>
  {#if vs.status === "loading"}
    <p class="muted" role="status">Writing the explanation...</p>
  {/if}
  {#if narration}
    {#if vs.status === "ready" && vs.view.stale}
      <p class="stale"><span class="badge">stale</span> The code changed after this was written.</p>
    {/if}
    <CitedSentences {narration} {oncite} />
  {:else if vs.status !== "loading"}
    {#if vs.status === "failed"}
      <p class="muted" role="status">No explanation available: {vs.message}</p>
    {:else}
      <p class="muted fallback-note">No agent explanation yet. Showing what the code says about itself.</p>
    {/if}
    {#if fallback.signature}<pre class="signature">{fallback.signature}</pre>{/if}
    {#if fallback.doc}<p class="doc">{fallback.doc}</p>
    {:else if fallback.summary}<p class="doc">{fallback.summary}</p>{/if}
    {#if !hasFallback}<p class="muted">Nothing to show for this yet.</p>{/if}
  {/if}
</div>

<style>
  .slot { margin: var(--space-2, 8px) 0; }
  .muted { color: var(--muted, inherit); margin: 0 0 4px; }
  .badge {
    font-size: 0.75em; text-transform: uppercase; padding: 0 0.4em; border-radius: 4px;
    color: var(--warn, inherit); border: 1px solid var(--warn, currentColor);
  }
  .stale { margin: 0 0 4px; font-size: 0.9em; }
  .signature { margin: 0 0 4px; overflow-x: auto; font-family: var(--mono, monospace); }
  .doc { margin: 0; }
</style>
