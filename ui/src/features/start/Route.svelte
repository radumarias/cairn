<script lang="ts">
  import { api, get, type Schemas } from "../../api/client";
  import { mapHash } from "../map/url";
  import { nodeHref } from "../search/nav";
  import { loadProgress } from "../progress/model";
  import { firstParagraph } from "./readme";
  import { startCard } from "./continue";
  import { pathHref } from "../paths/url";
  import { crumbHash } from "../canvas/url";

  const repo = api.getRepo();
  // The way into the paths; with no paths or no progress service, the card is left out.
  const data = loadProgress();
  const card = data.then(startCard).catch(() => null);
  // Without a progress service nothing is known to be read, so the plan is offered as a start.
  const recorded = data.then((d) => new Set(d.report.progress.map((r) => r.step))).catch(() => new Set<string>());

  // The team's plan, when a lead committed one with steps; an unreadable plan has none and is skipped.
  const plan = get("/api/paths")
    .then((l) => l.paths.find((p) => p.kind === "plan" && p.steps.length > 0) ?? null)
    .catch(() => null);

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

    {#await Promise.all([plan, recorded]) then [p, seen]}
      {#if p}
        <p class="plan">
          Your team has a plan for this repository: {p.title}
          <a href={pathHref(p.id)}>{p.steps.some((s) => seen.has(s.id)) ? "Continue" : "Start"}</a>
        </p>
      {/if}
    {/await}

    {#await card then c}
      {#if c}
        <div class="go">
          <a class="primary" href={c.href}>{c.label}</a>
          <span class="muted">{c.note}</span>
        </div>
      {/if}
    {/await}

    {#if r.repos.length}
      <!-- A system: one section per repository, its README opening and entry points. -->
      {#each r.repos as entry (entry.item)}
        {@const text = entry.readme ? firstParagraph(entry.readme) : ""}
        {@const eps = pick(r, entry.entry_points)}
        <section class="repo" aria-label="Repository {entry.name}">
          <h4><a href={crumbHash({ id: entry.item, node: null })}>{entry.name}</a></h4>
          {#if text}<p class="readme">{text}</p>{/if}
          <p class="muted">{entry.areas.length} {entry.areas.length === 1 ? "area" : "areas"}</p>
          <h5>Entry points</h5>
          {#if eps.length}
            <ul class="symbols">
              {#each eps as n (n.id)}
                <li>
                  <a href={nodeHref(n.id)}>{n.label}</a>
                  <span class="muted">{n.kind} in {n.file}</span>
                </li>
              {/each}
            </ul>
          {:else}
            <p class="muted">None found.</p>
          {/if}
        </section>
      {/each}
      <h4>Top hubs</h4>
      {@const hubs = pick(r, r.hubs)}
      {#if hubs.length}
        <ul class="symbols">
          {#each hubs as n (n.id)}
            <li>
              <a href={nodeHref(n.id)}>{n.label}</a>
              <span class="muted">{n.kind} in {n.file}</span>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="muted">None found.</p>
      {/if}
    {:else}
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

    {/if}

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
  .repo { margin: var(--space-3) 0; padding: var(--space-3); border: 1px solid var(--border); border-radius: var(--radius); background: var(--surface); }
  h5 { margin: var(--space-2) 0 var(--space-1); font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.07em; color: var(--muted); }
  .plan { margin: var(--space-3) 0; }
  .go { display: flex; align-items: center; gap: var(--space-3); flex-wrap: wrap; margin: var(--space-3) 0; padding: var(--space-3); border: 1px solid var(--accent-line); background: var(--accent-soft); border-radius: var(--radius); }
  .primary { padding: var(--space-2) var(--space-4); border-radius: var(--radius); background: var(--accent); color: var(--accent-text); text-decoration: none; font-weight: 600; }
  .primary:focus-visible { outline: none; box-shadow: var(--focus-ring); }
</style>
