<script lang="ts">
  import { onDestroy } from "svelte";
  import { nodeHash } from "../../lib/workspace";
  import { httpChangeApi, type ChangeApi, type ChangePrep, type Node } from "./api";
  import { clearBlastRadius, currentPrep, showBlastRadius } from "./overlay.svelte";
  import { readingHref, storeReading } from "./reading";

  let { api = httpChangeApi }: { api?: ChangeApi } = $props();

  let q = $state("");
  let candidates = $state.raw<Node[] | null>(null);
  let prep = $state.raw<ChangePrep | null>(currentPrep());
  let busy = $state(false);
  let error = $state<string | null>(null);
  let run = 0;
  // A response that arrives after the screen is gone is dropped. An overlay already shown stays, on purpose.
  onDestroy(() => run++);

  const affected = $derived([...new Set(prep?.affected ?? [])]);
  const tests = $derived([...new Set(prep?.tests ?? [])]);
  const byId = $derived(new Map((prep?.nodes ?? []).map((n) => [n.id, n] as const)));
  const label = (id: string) => byId.get(id)?.label ?? id;

  async function search(e: Event) {
    e.preventDefault();
    const text = q.trim();
    if (!text) return;
    const mine = ++run;
    busy = true;
    error = null;
    candidates = null;
    prep = null;
    clearBlastRadius();
    try {
      const found = await api.search(text);
      if (mine !== run) return;
      candidates = found;
    } catch (err) {
      if (mine === run) error = err instanceof Error ? err.message : "The search failed.";
    } finally {
      if (mine === run) busy = false;
    }
  }

  async function pick(id: string) {
    const mine = ++run;
    busy = true;
    error = null;
    prep = null;
    clearBlastRadius();
    try {
      const p = await api.prep(id);
      if (mine !== run) return;
      prep = p;
      candidates = null;
      storeReading(p.reading);
      showBlastRadius(p);
    } catch (err) {
      if (mine === run) error = err instanceof Error ? err.message : "The change prep failed.";
    } finally {
      if (mine === run) busy = false;
    }
  }

  function clear() {
    run++;
    prep = null;
    busy = false;
    clearBlastRadius();
  }
</script>

<section class="change">
  <h2>Change prep</h2>
  <p class="muted">Name a symbol you plan to change. Branch comparison is Diff mode on the canvas.</p>
  <form onsubmit={search}>
    <input type="search" aria-label="Symbol to change" placeholder="A function, type or file" bind:value={q} />
    <button type="submit" disabled={busy || !q.trim()}>Find</button>
  </form>
  {#if error}<p class="note" role="alert">{error}</p>{/if}

  {#if candidates}
    {#if candidates.length}
      <ul class="candidates" aria-label="Matches">
        {#each candidates as n (n.id)}
          <li>
            <button type="button" onclick={() => pick(n.id)}>
              <span class="k">{n.kind}</span> <span class="l">{n.label}</span>
              {#if n.file}<span class="f">{n.file}</span>{/if}
            </button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="note">Nothing matches that.</p>
    {/if}
  {/if}

  {#if prep}
    <h3>Before changing {label(prep.target)}</h3>
    <p class="note">
      {affected.length} affected. <a href="#/explore">Show on Explore</a>
      <button type="button" class="ghost" onclick={clear}>Clear</button>
    </p>
    <h3>Blast radius <span class="count">{affected.length}</span></h3>
    <ul aria-label="Affected">
      {#each affected as id (id)}
        <li><a href={nodeHash(id)}>{label(id)}</a></li>
      {:else}
        <li class="note">Nothing depends on it.</li>
      {/each}
    </ul>
    <h3>Tests <span class="count">{tests.length}</span></h3>
    <ul aria-label="Tests">
      {#each tests as id (id)}
        <li><a href={nodeHash(id)}>{label(id)}</a></li>
      {:else}
        <li class="note">No test exercises it.</li>
      {/each}
    </ul>
    <h3>Read first</h3>
    <p>
      <a class="reading" href={readingHref(prep.reading.id)} onclick={() => prep && storeReading(prep.reading)}>
        {prep.reading.title} ({prep.reading.steps.length} {prep.reading.steps.length === 1 ? "step" : "steps"})
      </a>
    </p>
  {/if}
</section>

<style>
  .change { padding: var(--space-4); display: grid; gap: var(--space-2); align-content: start; }
  h2, h3 { margin: 0; }
  h3 { font-size: var(--text-md); margin-top: var(--space-3); }
  form { display: flex; gap: var(--space-2); }
  input { flex: 1; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: var(--space-1); }
  .k { color: var(--muted); font-size: var(--text-sm); }
  .f { color: var(--muted); font-size: var(--text-sm); margin-left: var(--space-2); }
  .count { color: var(--muted); font-weight: normal; }
  .note, .muted { color: var(--muted); margin: 0; }
</style>
