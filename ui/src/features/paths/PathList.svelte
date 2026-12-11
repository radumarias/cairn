<script lang="ts">
  import { onMount } from "svelte";
  import type { PathList as Paths, PathsApi, ProgressState } from "./api";
  import { message, minutesLabel, planWide, problemsOf, totalMinutes } from "./playerState.svelte";
  import { pathHref } from "./url";

  let { api }: { api: PathsApi } = $props();
  let list = $state.raw<Paths | null>(null);
  let progress = $state.raw<Record<string, ProgressState>>({});
  let error = $state<string | null>(null);

  const KIND: Record<string, string> = {
    orientation: "Orientation",
    follow_request: "Follow a request",
    area_deep_dive: "Area deep dive",
    core_abstractions: "Core abstractions",
    task: "Before a change",
    plan: "Plan",
  };

  const plans = $derived(list?.paths.filter((p) => p.kind === "plan") ?? []);
  const generated = $derived(list?.paths.filter((p) => p.kind !== "plan") ?? []);
  const readOf = (p: Paths["paths"][number]) => p.steps.filter((s) => progress[s.id] && progress[s.id] !== "stale").length;
  const problemsLabel = (n: number) => `${n} ${n === 1 ? "problem" : "problems"}`;

  onMount(() => {
    api.paths().then(
      (l) => (list = l),
      (e: unknown) => (error = message(e)),
    );
    api.progress().then(
      (rows) => (progress = Object.fromEntries(rows.map((r) => [r.step, r.state]))),
      () => {},
    );
  });
</script>

<section class="list" aria-labelledby="paths-h">
  <h2 id="paths-h">Paths</h2>
  <p class="muted">Guided walks through the code. Pick one to start, or to carry on where you stopped.</p>
  {#if error}
    <p class="error" role="alert">Could not load the paths: {error}</p>
  {:else if !list}
    <p class="muted" role="status">Loading paths.</p>
  {:else if !list.paths.length}
    <p class="muted">No paths for this repository yet.</p>
  {:else}
    {#if plans.length}
      <h3 class="group">From your team</h3>
      <ul>
        {#each plans as p (p.id)}
          {@const wide = planWide(p)}
          {@const all = problemsOf(p)}
          {@const read = readOf(p)}
          <li>
            {#if p.steps.length}
              <a href={pathHref(p.id)}>
                <span class="t">{p.title}</span><span class="sr">. </span>
                <span class="meta">
                  {KIND[p.kind]} · {p.steps.length} {p.steps.length === 1 ? "step" : "steps"} · {minutesLabel(totalMinutes(p))}
                  {#if read}· {read} of {p.steps.length} read{/if}
                  {#if all.length}· {problemsLabel(all.length)}{/if}
                </span>
              </a>
              {#each wide as pr, i (i)}<p class="notice">{pr.message}</p>{/each}
            {:else}
              <div class="row">
                <span class="t">{p.title}</span>
                <span class="meta">{KIND[p.kind]} · no steps{#if all.length} · {problemsLabel(all.length)}{/if}</span>
                {#each all as pr, i (i)}<span class="notice">{pr.message}</span>{/each}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
    {#if generated.length}
      {#if plans.length}<h3 class="group">Generated paths</h3>{/if}
      <ul>
        {#each generated as p (p.id)}
          {@const read = readOf(p)}
          <li>
            <a href={pathHref(p.id)}>
              <span class="t">{p.title}</span><span class="sr">. </span>
              <span class="meta">
                {KIND[p.kind] ?? p.kind} · {p.steps.length} {p.steps.length === 1 ? "step" : "steps"} · {minutesLabel(totalMinutes(p))}
                {#if read}· {read} of {p.steps.length} read{/if}
              </span>
            </a>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .list { padding: var(--space-4); max-width: 48rem; }
  ul { list-style: none; margin: var(--space-3) 0 0; padding: 0; display: grid; gap: var(--space-2); }
  .group { font-size: var(--text-sm); margin: var(--space-4) 0 0; color: var(--muted); }
  .group + ul { margin-top: var(--space-2); }
  .row { display: grid; gap: 2px; padding: var(--space-3); border: 1px dashed var(--border); border-radius: var(--radius); }
  .notice { margin: var(--space-1) 0 0; font-size: var(--text-sm); color: var(--warn); overflow-wrap: anywhere; }
  a { position: relative; display: grid; gap: 2px; padding: var(--space-3); border: 1px solid var(--border); border-radius: var(--radius); background: var(--bg); color: inherit; text-decoration: none; }
  a:hover { border-color: var(--border-strong); }
  a:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .t { font-weight: 600; }
  .meta { color: var(--muted); font-size: var(--text-sm); }
  .sr { position: absolute; white-space: nowrap; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .error { color: var(--danger); }
</style>
