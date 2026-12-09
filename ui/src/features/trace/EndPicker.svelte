<script lang="ts">
  // One end of the path, picked by search instead of by a click on the canvas.
  import { get, type Schemas } from "../../api/client";
  import type { End } from "./path.svelte";
  import { where } from "./where";

  interface Props {
    label: string;
    end: End | null;
    /** Marks the end a canvas click would set next. */
    next: boolean;
    onpick: (end: End) => void;
    onclear: () => void;
  }
  let { label, end, next, onpick, onclear }: Props = $props();

  let q = $state("");
  let results = $state<Schemas["Node"][]>([]);
  let searched = $state("");
  let error = $state<string | null>(null);
  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function input() {
    clearTimeout(timer);
    seq++;
    const asked = q.trim();
    if (!asked) {
      results = [];
      searched = "";
      return;
    }
    timer = setTimeout(async () => {
      const mine = ++seq;
      try {
        const found = (await get("/api/search", { q: asked, limit: 6 })).nodes;
        if (mine !== seq) return;
        results = found;
        searched = asked;
        error = null;
      } catch (e) {
        if (mine === seq) error = e instanceof Error ? e.message : "search failed";
      }
    }, 180);
  }

  function pick(n: Schemas["Node"]) {
    clearTimeout(timer);
    seq++;
    onpick({ id: n.id, label: n.label });
    q = "";
    results = [];
    searched = "";
  }
</script>

<div class="end" class:next>
  <span class="tag" aria-hidden="true">{label}</span>
  {#if end}
    <span class="picked" title={end.id}>{end.label}</span>
    <button type="button" class="icon" aria-label="Clear {label.toLowerCase()}" onclick={onclear}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" /></svg>
    </button>
  {:else}
    <input type="search" bind:value={q} oninput={input} placeholder={next ? "Click a card or search" : "Search"} aria-label="{label}: search for a symbol or file" />
  {/if}
</div>
{#if error}<p class="error small" role="alert">{error}</p>{/if}
{#if results.length && !end}
  <ul class="results" aria-label="{label} candidates">
    {#each results as n (n.id)}
      <li>
        <button type="button" onclick={() => pick(n)}>
          <span class="name">{n.label}</span>
          <span class="where">{n.kind} · {where(n)}</span>
        </button>
      </li>
    {/each}
  </ul>
{:else if searched}
  <p class="muted small">Nothing matches "{searched}".</p>
{/if}

<style>
  .end {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: 2.25rem;
    padding: 0 0.4rem 0 0.6rem;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .end.next { border-color: var(--accent-line); box-shadow: 0 0 0 3px var(--accent-soft); }
  .tag { width: 2.2rem; font-size: var(--text-xs); font-weight: 600; letter-spacing: 0.06em; text-transform: uppercase; color: var(--faint); }
  .picked { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-family: var(--mono); font-size: var(--text-md); }
  input { flex: 1; min-width: 0; border: 0; background: transparent; min-height: 2rem; padding: 0.2rem 0; }
  input:focus-visible { box-shadow: none; }
  .icon { width: 1.6rem; height: 1.6rem; }
  .small { margin: var(--space-1) 0 0; font-size: var(--text-sm); }
  .results { list-style: none; margin: var(--space-1) 0 0; padding: var(--space-1); display: grid; gap: 1px; border: 1px solid var(--border); border-radius: var(--radius); background: var(--surface-2); }
  .results button { width: 100%; justify-content: space-between; gap: var(--space-3); background: transparent; border-color: transparent; padding: 0.3rem 0.5rem; }
  .results button:hover { background: var(--surface-3); }
  .name { font-family: var(--mono); font-size: var(--text-md); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .where { font-size: var(--text-xs); color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 55%; }
</style>
