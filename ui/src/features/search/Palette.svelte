<script lang="ts">
  import { tick } from "svelte";
  import { get, type Schemas } from "../../api/client";
  import { openNode } from "./nav";

  type Node = Schemas["Node"];
  type Kind = Schemas["NodeKind"];

  const kinds: Kind[] = ["file", "module", "struct", "enum", "trait", "impl", "function", "method", "const", "type", "macro", "test"];

  let open = $state(false);
  let q = $state("");
  let kind = $state<Kind | "">("");
  let results = $state<Node[]>([]);
  let active = $state(0);
  let error = $state("");
  let input = $state<HTMLInputElement>();
  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function run() {
    const term = q.trim();
    const mine = ++seq;
    if (!term) {
      results = [];
      error = "";
      return;
    }
    try {
      const r = await get("/api/search", { q: term, ...(kind ? { kind } : {}), limit: 20 });
      if (mine !== seq) return;
      results = r.nodes;
      active = 0;
      error = "";
    } catch (e) {
      if (mine !== seq) return;
      results = [];
      error = e instanceof Error ? e.message : "search failed";
    }
  }

  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(run, 120);
  }

  async function show() {
    open = true;
    await tick();
    input?.focus();
    input?.select();
  }

  function close() {
    open = false;
    seq++;
    clearTimeout(timer);
  }

  function choose(n: Node) {
    close();
    openNode(n.id);
  }

  async function enter() {
    // Enter before the debounce fired: search now so a fast typist still lands on the symbol.
    clearTimeout(timer);
    if (!results.length || input?.value.trim() !== q.trim()) await run();
    const n = results[active];
    if (n) choose(n);
  }

  function onKey(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (open) close();
      else void show();
    }
  }

  function onInputKey(e: KeyboardEvent) {
    if (e.key === "Escape") close();
    else if (e.key === "ArrowDown") {
      e.preventDefault();
      active = Math.min(active + 1, results.length - 1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      active = Math.max(active - 1, 0);
    } else if (e.key === "Enter") {
      e.preventDefault();
      void enter();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={close}>
    <div class="palette" role="dialog" aria-modal="true" aria-label="Search symbols" tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <div class="bar">
        <input
          bind:this={input}
          bind:value={q}
          oninput={schedule}
          onkeydown={onInputKey}
          type="text"
          role="combobox"
          aria-expanded="true"
          aria-controls="palette-results"
          aria-label="Search by name or path"
          placeholder="Search by name or path"
          autocomplete="off"
        />
        <select bind:value={kind} onchange={run} aria-label="Filter by kind">
          <option value="">All kinds</option>
          {#each kinds as k (k)}<option value={k}>{k}</option>{/each}
        </select>
      </div>
      {#if error}
        <p class="error" role="alert">{error}</p>
      {/if}
      <ul id="palette-results" role="listbox">
        {#each results as n, i (n.id)}
          <li role="option" aria-selected={i === active}>
            <button type="button" class:active={i === active} onclick={() => choose(n)} onmousemove={() => (active = i)}>
              <span class="kind">{n.kind}</span>
              <span class="label">{n.label}</span>
              <span class="path muted">{n.file}</span>
            </button>
          </li>
        {/each}
      </ul>
      {#if q.trim() && !results.length && !error}
        <p class="muted">No symbol matches.</p>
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
    z-index: 10;
  }
  .palette {
    width: min(40rem, 92vw);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 0.5rem;
    padding: 0.5rem;
  }
  .bar { display: flex; gap: 0.5rem; }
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
