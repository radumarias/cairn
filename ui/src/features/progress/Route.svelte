<script lang="ts">
  import { onMount } from "svelte";
  import { get } from "../../api/client";
  import { areaState, continueStep, loadProgress, steps, staleSteps, type ProgressData } from "./model";

  interface Props {
    load?: () => Promise<ProgressData>;
  }
  let { load = loadProgress }: Props = $props();

  let data = $state<ProgressData | null>(null);
  let error = $state<string | null>(null);
  // Area names, from the repository summary; an area keeps its id when the summary does not load.
  let names = $state<Record<string, string>>({});

  onMount(async () => {
    get("/api/repo").then(
      (r) => (names = Object.fromEntries(r.areas.map((a) => [a.id, a.name]))),
      () => {},
    );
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
            <span class="name">{names[c.area] ?? c.area}</span>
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
  .progress { padding: var(--space-4); display: flex; flex-direction: column; gap: var(--space-2); }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--space-2); }
  .areas li { display: grid; grid-template-columns: 10rem 1fr auto; gap: var(--space-3); align-items: center; }
  .bar { display: flex; height: var(--space-2); background: var(--surface-3); border-radius: var(--space-1); overflow: hidden; }
  .read { background: var(--accent); }
  .stale { background: var(--warn); }
  .continue { align-self: flex-start; padding: var(--space-2) var(--space-4); border-radius: var(--radius); background: var(--accent); color: var(--accent-text); text-decoration: none; }
  .num { font-size: var(--text-sm); color: var(--muted); }
</style>
