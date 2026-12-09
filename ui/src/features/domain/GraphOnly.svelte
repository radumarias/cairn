<script lang="ts">
  // What the graph alone can show when no agent has built the domain view: the
  // areas (code that belongs together by its edges), their summaries and hubs,
  // and where execution starts. No agent is involved in any of it.
  import { get, type Schemas } from "../../api/client";
  import { nodeHash } from "../../lib/workspace";
  import { crumbHash } from "../canvas/url";
  import { NO_AGENT_REASON } from "./domains.svelte";

  let { title = "The domain view needs a local agent", reason = NO_AGENT_REASON }: { title?: string; reason?: string } = $props();

  let repo = $state.raw<Schemas["RepoSummary"] | null>(null);
  let error = $state<string | null>(null);
  $effect(() => {
    let live = true;
    get("/api/repo").then(
      (r) => live && (repo = r),
      (e: unknown) => live && (error = e instanceof Error ? e.message : String(e)),
    );
    return () => (live = false);
  });

  const label = (id: string) => repo?.nodes.find((n) => n.id === id)?.label ?? id;
</script>

<div class="empty">
  <div class="notice" role="status">
    <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="6" cy="7" r="2.5" /><circle cx="18" cy="7" r="2.5" /><circle cx="12" cy="17.5" r="2.5" /><path d="M8.3 8.2l2.4 7M15.7 8.2l-2.4 7M8.5 7h7" /></svg>
    <div>
      <h3>{title}</h3>
      <p class="reason">{reason}</p>
      <p class="how">Run <code>cairn bake</code> with a signed-in local agent (such as Claude Code) to build it. Every domain and step it writes must cite code in the graph; the rest is dropped.</p>
    </div>
  </div>

  <h3 class="sub">What the graph shows without an agent</h3>
  <p class="lead">Areas are files that belong together by their calls and imports. Open one in the Structure view.</p>
  {#if error}
    <p class="error" role="alert">The areas could not be loaded: {error}</p>
  {:else if !repo}
    <p class="muted">Loading the areas…</p>
  {:else}
    <ul class="areas" aria-label="Areas">
      {#each repo.areas as a (a.id)}
        <li>
          <a class="name" href={crumbHash({ id: a.id, node: null })}>{a.name}</a>
          {#if a.summary}<p>{a.summary.text}</p>{/if}
          <div class="meta">
            <span>{a.members.length} {a.members.length === 1 ? "file" : "files"}</span>
            {#if a.complexity}<span>{a.complexity}</span>{/if}
          </div>
          {#if a.hubs.length}
            <div class="chips">
              {#each a.hubs.slice(0, 4) as h (h)}
                <a class="chip" href={nodeHash(h)}>{label(h)}</a>
              {/each}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    {#if repo.entry_points.length}
      <h3 class="sub">Where execution starts</h3>
      <div class="chips">
        {#each repo.entry_points as e (e)}
          <a class="chip" href={nodeHash(e)}>{label(e)}</a>
        {/each}
      </div>
    {/if}
  {/if}
</div>

<style>
  .empty { max-width: 64rem; margin: 0 auto; padding: var(--space-5) var(--space-6) var(--space-6); }
  .notice {
    display: flex;
    gap: var(--space-4);
    padding: var(--space-4) var(--space-5);
    background: var(--surface);
    border: 1px solid var(--border);
    border-left: 3px solid var(--accent);
    border-radius: var(--radius);
  }
  .notice svg { flex: none; width: 2rem; height: 2rem; fill: none; stroke: var(--accent); stroke-width: 1.4; stroke-linecap: round; }
  .notice h3 { margin: 0; font-size: var(--text-lg); }
  .reason { margin: var(--space-1) 0 0; color: var(--text); }
  .how { margin: var(--space-1) 0 0; color: var(--muted); font-size: var(--text-sm); }
  .sub { margin: var(--space-6) 0 var(--space-1); font-size: var(--text-md); text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); }
  .lead { margin: 0 0 var(--space-3); color: var(--muted); font-size: var(--text-sm); }
  .areas { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(17rem, 1fr)); gap: var(--space-3); }
  .areas li {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .areas li:hover { border-color: var(--border-strong); }
  .name { font-weight: 600; color: var(--text); text-decoration: none; }
  .name:hover { color: var(--accent); }
  .areas p { margin: 0; color: var(--muted); font-size: var(--text-sm); }
  .meta { display: flex; gap: var(--space-3); font-size: var(--text-xs); color: var(--faint); }
  .chips { display: flex; flex-wrap: wrap; gap: var(--space-1); }
  .chip {
    font-family: var(--mono);
    font-size: var(--text-xs);
    padding: 0.1rem 0.45rem;
    color: var(--muted);
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    text-decoration: none;
  }
  .chip:hover { color: var(--accent); border-color: var(--accent-line); }
  .muted { color: var(--muted); }
  code { font-family: var(--mono); color: var(--text); }
  .error { color: var(--danger); }
</style>
