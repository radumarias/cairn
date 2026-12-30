<script lang="ts">
  import { where } from "../trace/where";
  import { tick } from "svelte";
  import { get, type Schemas } from "../../api/client";
  import { CitedSentences } from "../../lib/narration";
  import { openNode } from "./nav";
  import ModeSwitch from "./semantic/ModeSwitch.svelte";
  import { loadAvailability, type Availability } from "./semantic/agent";
  import { semanticSearch } from "./semantic/rerank";

  type Node = Schemas["Node"];
  type Kind = Schemas["NodeKind"];

  const kinds: Record<Kind, true> = {
    file: true, module: true, struct: true, enum: true, variant: true, trait: true, impl: true, function: true,
    method: true, const: true, type: true, macro: true, test: true, external: true, unknown: true,
  };

  let open = $state(false);
  let q = $state("");
  let kind = $state<Kind | "">("");
  let results = $state<Node[]>([]);
  let active = $state(0);
  let error = $state("");
  let searched = $state(false);
  let fetchedFor = "";
  let opener: HTMLElement | null = null;
  let input = $state<HTMLInputElement>();
  let dialog = $state<HTMLDivElement>();
  let seq = 0;
  let mode = $state<"fuzzy" | "semantic">("fuzzy");
  let availability = $state<Availability | null>(null);
  let notice = $state("");
  let busy = $state(false);
  let ranked = $state(0);
  /** What the agent says about the results of a semantic search. */
  let reply = $state.raw<Schemas["Reply"] | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let aborter: AbortController | undefined;

  async function run() {
    clearTimeout(timer);
    const term = q.trim();
    const mine = ++seq;
    aborter?.abort();
    aborter = new AbortController();
    const signal = aborter.signal;
    busy = false;
    fetchedFor = `${kind}\u0000${term}`;
    searched = false;
    notice = "";
    ranked = 0;
    reply = null;
    if (!term) {
      results = [];
      error = "";
      busy = false;
      return;
    }
    try {
      let nodes: Node[];
      if (mode === "semantic") {
        busy = true;
        try {
          const r = await semanticSearch(term, kind || undefined, signal);
          nodes = r.nodes;
          if (mine === seq) ({ ranked, reply } = r);
        } catch (e) {
          // The agent could not rank: show Cairn's own fuzzy results and say why.
          if (mine !== seq) return;
          const why = e instanceof Error && e.message ? e.message.replace(/[.\s]+$/, "") : "Semantic search failed";
          notice = `${why}. Showing fuzzy results.`;
          nodes = (await get("/api/search", { q: term, ...(kind ? { kind } : {}), limit: 20 })).nodes;
        } finally {
          if (mine === seq) busy = false;
        }
      } else {
        nodes = (await get("/api/search", { q: term, ...(kind ? { kind } : {}), limit: 20 })).nodes;
      }
      if (mine !== seq) return;
      results = nodes;
      active = 0;
      error = "";
      searched = true;
    } catch (e) {
      if (mine !== seq) return;
      busy = false;
      notice = "";
      results = [];
      searched = true;
      error = e instanceof Error ? e.message : "search failed";
    }
  }

  $effect(() => {
    void active;
    document.querySelector("#palette-results .active")?.scrollIntoView?.({ block: "nearest" });
  });

  function schedule() {
    clearTimeout(timer);
    searched = false;
    // An agent call is slow and may count against a plan: semantic search runs on Enter.
    if (mode === "semantic") {
      notice = "";
      ranked = 0;
      reply = null;
      return;
    }
    timer = setTimeout(run, 120);
  }

  /** Open the palette with the search box focused; the shell's search field and `/` call it. */
  export async function show() {
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    open = true;
    if (!availability?.ready) void loadAvailability().then((a) => (availability = a));
    await tick();
    input?.focus();
    input?.select();
  }

  function close() {
    open = false;
    seq++;
    aborter?.abort();
    busy = false;
    clearTimeout(timer);
    opener?.focus();
  }

  function choose(n: Node) {
    close();
    openNode(n.id);
  }

  async function enter() {
    // Enter before the debounce fired: search now so a fast typist still lands on the symbol.
    if (!q.trim() || busy) return;
    // Search again unless the list on screen answers exactly what is typed now.
    if (fetchedFor !== `${kind}\u0000${q.trim()}` || !searched) {
      await run();
      // Semantic ranking takes a moment: show the ranked list and let the next Enter open one.
      if (mode === "semantic") return;
    }
    if (!open || fetchedFor !== `${kind}\u0000${q.trim()}` || !searched) return;
    const n = results[active];
    if (n) choose(n);
  }

  function onKey(e: KeyboardEvent) {
    // Escape closes the palette even when focus has left it (the dialog's own handler saw nothing then).
    if (open && e.key === "Escape" && !e.defaultPrevented && !(e.target instanceof Node && dialog?.contains(e.target))) {
      e.preventDefault();
      close();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && !e.repeat && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (open) close();
      else void show();
    }
  }

  function onDialogKey(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (e.key === "Escape") return close();
    // Arrows and Enter drive the result list only from the search box; the select and buttons keep their own keys.
    if (e.target !== input) return;
    if (e.key === "ArrowDown") {
      e.preventDefault();
      active = Math.max(0, Math.min(active + 1, results.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      active = Math.max(active - 1, 0);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (e.repeat) return;
      void enter();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={close}>
    <div class="palette" bind:this={dialog} role="dialog" aria-modal="true" aria-label="Search symbols" tabindex="-1" onkeydown={onDialogKey} onclick={(e) => e.stopPropagation()}>
      <div class="bar">
        <input
          bind:this={input}
          bind:value={q}
          oninput={schedule}
                    type="text"
          role="combobox"
          aria-expanded="true"
          aria-controls="palette-results"
          aria-label="Search by name or path"
          placeholder="Search by name or path"
          autocomplete="off"
        />
        <select bind:value={kind} onchange={() => { if (mode === "fuzzy") void run(); else { searched = false; notice = ""; ranked = 0; reply = null; } input?.focus(); }} aria-label="Filter by kind">
          <option value="">All kinds</option>
          {#each Object.keys(kinds) as k (k)}<option value={k}>{k}</option>{/each}
        </select>
      </div>
      <div class="modes">
        <ModeSwitch bind:mode {availability} onchange={() => { clearTimeout(timer); if (mode === "fuzzy") { if (q.trim()) void run(); } else { searched = false; notice = ""; ranked = 0; reply = null; } input?.focus(); }} />
        {#if mode === "semantic"}
          <span class="muted hint">Press Enter to rank by meaning</span>
        {/if}
      </div>
      {#if notice}
        <p class="notice" role="status">{notice}</p>
      {/if}
      {#if busy}
        <p class="muted" role="status">Asking {availability?.ready ? availability.agent : "the agent"} to rank the candidates...</p>
      {/if}
      {#if error}
        <p class="error" role="alert">{error}</p>
      {/if}
      {#if reply && !notice}
        <div class="said" role="status">
          {#each reply.paragraphs as p, i (i)}<CitedSentences narration={p} />{/each}
        </div>
      {/if}
      {#if ranked > 0 && !notice}
        <p class="muted hint ranked" role="status">Ranked by meaning: the top {ranked} came from your agent.</p>
      {/if}
      <ul id="palette-results" role="listbox">
        {#each results as n, i (n.id)}
          <li role="option" aria-selected={i === active}>
            <button type="button" class:active={i === active} onclick={() => choose(n)} onmousemove={() => (active = i)}>
              <span class="kind">{n.kind}</span>
              <span class="label">{n.label}</span>
              <!-- The line tells apart two symbols of one name in one file (a trait method and its impl). -->
              <span class="path muted">{n.file ? where(n) : ""}</span>
            </button>
          </li>
        {/each}
      </ul>
      {#if q.trim() && searched && !results.length && !error}
        <p class="muted" role="status">No symbol matches.</p>
      {/if}
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgb(0 0 0 / 0.35);
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding-top: 12vh;
    /* Over the toolbar (30), which is lifted so its menus open over the canvas. */
    z-index: 35;
  }
  .palette {
    width: min(40rem, 92vw);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 0.5rem;
    padding: 0.5rem;
  }
  .bar { display: flex; gap: 0.5rem; }
  .modes { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; margin-top: 0.5rem; }
  .hint { font-size: 0.8125rem; }
  .ranked { margin: 0.5rem 0 0; }
  .said { margin: 0.75rem 0.5rem 0; }
  .notice { margin: 0.5rem 0 0; padding: 0.5rem 0.75rem; font-size: 0.8125rem; color: var(--warn); background: var(--warn-soft); border-radius: 0.5rem; }
  input { flex: 1; padding: 0.4rem; }
  ul { list-style: none; margin: 0.5rem 0 0; padding: 0; max-height: 50vh; overflow: auto; }
  button {
    display: flex;
    gap: 0.75rem;
    width: 100%;
    text-align: left;
    padding: 0.35rem 0.5rem;
    background: none;
    border: 0;
    color: var(--text);
    cursor: pointer;
  }
  button.active { background: var(--accent); color: var(--accent-text); }
  .kind { min-width: 4.5rem; opacity: 0.8; }
  .path { margin-left: auto; }
</style>
