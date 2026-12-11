<script lang="ts">
  import { api, type Schemas } from "../../api/client";
  import { mapHash } from "../map/url";
  import { nodeHref } from "../search/nav";
  import { firstParagraph } from "./readme";

  const repo = api.getRepo();

  // Text from the repository is rendered as text only, never as HTML.
  function pick(r: Schemas["RepoSummary"], ids: string[]): Schemas["Node"][] {
    const byId = new Map(r.nodes.map((n) => [n.id, n]));
    return ids.map((id) => byId.get(id)).filter((n): n is Schemas["Node"] => n !== undefined);
  }
</script>

<section class="start">
  <h2>Start here</h2>
  {#await repo}
    <p class="muted">Loading the repository summary...</p>
  {:then r}
    <h3>{r.name}</h3>
    <!-- Only the README's first paragraph, as text, so areas and entry points stay on the first screen (#73). -->
    {@const intro = r.readme ? firstParagraph(r.readme) : ""}
    {#if intro}<p class="readme">{intro}</p>{/if}
    <p class="muted">
      {r.stats.nodes} nodes, {r.stats.edges} edges, {r.stats.files} files. graphify {r.graphify_version}.
      Press Ctrl+K (Cmd+K on Mac) to search any symbol.
    </p>

    <h4>Areas</h4>
    {#if r.areas.length}
      <ul class="areas">
        {#each r.areas as a (a.id)}
          <li>
            <a href={mapHash({ frame: null, node: null, item: a.id })}>{a.name}</a>
            <span class="muted">{a.size} nodes</span>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="muted">No areas found.</p>
    {/if}

    {#each [["Entry points", r.entry_points], ["Top hubs", r.hubs]] as const as [title, ids] (title)}
      <h4>{title}</h4>
      {@const nodes = pick(r, ids)}
      {#if nodes.length}
        <ul class="symbols">
          {#each nodes as n (n.id)}
            <li>
              <a href={nodeHref(n.id)}>{n.label}</a>
              <span class="muted">{n.kind} in {n.file}</span>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="muted">None found.</p>
      {/if}
    {/each}

    <h4>Suggested paths</h4>
    <div class="cards">
      {#each ["Follow a request", "Understand the data", "Read the entry point"] as t (t)}
        <div class="card"><strong>{t}</strong><p class="muted">Guided paths arrive in a later milestone.</p></div>
      {/each}
    </div>
  {:catch e}
    <p class="error" role="alert">Could not load the repository: {e.message}</p>
  {/await}
</section>

<style>
  .cards { display: flex; gap: 0.75rem; flex-wrap: wrap; }
  .card { border: 1px dashed var(--border); border-radius: 0.5rem; padding: 0.5rem 0.75rem; min-width: 12rem; }
  .readme { max-width: 70ch; }
</style>
