<script lang="ts">
  import { onMount } from "svelte";
  import type { PathList as Paths, PathsApi, ProgressState } from "./api";
  import { message, minutesLabel, totalMinutes } from "./player.svelte";
  import { pathHref } from "./url";

  let { api }: { api: PathsApi } = $props();
  let list = $state.raw<Paths | null>(null);
  let progress = $state.raw<Record<string, ProgressState>>({});
  let error = $state<string | null>(null);

  const KIND: Record<string, string> = {
    orientation: "Orientation",
    follow_request: "Follow a request",
    area_deep_dive: "Area deep dive",
    task: "Before a change",
  };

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
    <ul>
      {#each list.paths as p (p.id)}
        {@const read = p.steps.filter((s) => progress[s.id] && progress[s.id] !== "stale").length}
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
</section>

<style>
  .list { padding: var(--space-4); max-width: 48rem; }
  ul { list-style: none; margin: var(--space-3) 0 0; padding: 0; display: grid; gap: var(--space-2); }
  a { position: relative; display: grid; gap: 2px; padding: var(--space-3); border: 1px solid var(--border); border-radius: var(--radius); background: var(--bg); color: inherit; text-decoration: none; }
  a:hover { border-color: var(--border-strong); }
  a:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .t { font-weight: 600; }
  .meta { color: var(--muted); font-size: var(--text-sm); }
  .sr { position: absolute; white-space: nowrap; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .error { color: var(--danger); }
</style>
