<script lang="ts">
  import { onMount } from "svelte";
  import { areaState, continueStep, loadProgress, steps, staleSteps, type ProgressData } from "./model";

  interface Props {
    load?: () => Promise<ProgressData>;
  }
  let { load = loadProgress }: Props = $props();

  let data = $state<ProgressData | null>(null);
  let error = $state<string | null>(null);

  onMount(async () => {
    try {
      data = await load();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  });

  const next = $derived(data ? continueStep(data) : null);
  const stale = $derived(data ? staleSteps(data) : []);
  const pct = (n: number, size: number) => (size > 0 && n > 0 ? Math.max(1, Math.round((n / size) * 100)) : 0);
</script>

<section class="progress">
  <h2>Progress</h2>
  {#if error}
    <p class="muted" role="alert">Progress could not be loaded: {error}</p>
  {:else if !data}
    <p class="muted">Loading...</p>
  {:else}
    {#if next}
      <a class="continue" href={next.href}>Continue: {next.title}</a>
    {:else if steps(data).length === 0}
      <p class="muted">No paths yet.</p>
    {:else}
      <p class="muted">Every step is read.</p>
    {/if}

    <h3>Coverage by area</h3>
    {#if data.report.coverage.length === 0}
      <p class="muted">No areas yet.</p>
    {:else}
      <ul class="areas">
        {#each data.report.coverage as c (c.area)}
          <li data-state={areaState(data.report, c.area)}>
            <span class="name">{c.area}</span>
            <span class="bar" aria-hidden="true">
              <span class="read" style:width="{pct(c.read, c.size)}%"></span><span class="stale" style:width="{pct(c.stale, c.size)}%"></span>
            </span>
            <span class="num">{c.read} of {c.size} read{c.stale ? `, ${c.stale} stale` : ""}</span>
          </li>
        {/each}
      </ul>
    {/if}

    <h3>Stale lessons</h3>
    {#if stale.length === 0}
      <p class="muted">Nothing is stale.</p>
    {:else}
      <ul class="stale-list">
        {#each stale as s (s.stepId)}
          <li><a href={s.href}>{s.title}</a> <span class="muted">in {s.pathTitle}, step {s.index + 1}</span></li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .progress { padding: 1rem; display: flex; flex-direction: column; gap: 0.5rem; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 0.5rem; }
  .areas li { display: grid; grid-template-columns: 10rem 1fr auto; gap: 0.75rem; align-items: center; }
  .bar { display: flex; height: 0.5rem; background: var(--surface-3); border-radius: 0.25rem; overflow: hidden; }
  .read { background: var(--accent); }
  .stale { background: var(--warn); }
  .continue { align-self: flex-start; padding: 0.4rem 0.9rem; border-radius: 0.4rem; background: var(--accent); color: var(--accent-text); text-decoration: none; }
  .num { font-size: 0.85em; color: var(--muted); }
</style>
