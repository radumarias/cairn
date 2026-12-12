<script lang="ts">
  import type { Schemas } from "../api/client";
  import { nodeHash, repoLinks, repoOfItem, useWorkspace, type WorkspaceData } from "../lib/workspace";
  import { firstParagraph } from "../features/start/readme";
  import { viewById } from "./views";

  let { data }: { data: WorkspaceData } = $props();
  const ws = useWorkspace();
  const wholeRepo = $derived(viewById(ws.view)?.wholeRepo ?? false);
  const scope = $derived(wholeRepo ? null : ws.scope);

  let repo = $state<Schemas["RepoSummary"] | null>(null);
  $effect(() => {
    let live = true;
    data.repo().then(
      (r) => live && (repo = r),
      () => {},
    );
    return () => (live = false);
  });

  const area = $derived(scope?.level === "area" ? (repo?.areas.find((a) => a.id === scope!.id) ?? null) : null);
  // A repository of a system: its links to the others come from the links of the root.
  const entry = $derived(scope?.level === "repo" ? repoOfItem(repo?.repos, scope.id) : null);
  let rootLinks = $state<Schemas["Link"][] | null>(null);
  let linksFailed = $state(false);
  $effect(() => {
    if (!entry) return;
    let live = true;
    rootLinks = null;
    linksFailed = false;
    data.hierarchy().then(
      (v) => live && (rootLinks = v.links),
      () => live && (linksFailed = true),
    );
    return () => (live = false);
  });
  const links = $derived(entry && rootLinks ? repoLinks(entry.item, rootLinks) : null);
  const intro = $derived(entry?.readme ? firstParagraph(entry.readme) : "");
  const repoName = (item: string) => repo?.repos.find((r) => r.item === item)?.name ?? item;
  const label = (id: string) => repo?.nodes.find((n) => n.id === id)?.label ?? id;
</script>

<div class="scope">
  {#if area}
    <p class="eyebrow">Area</p>
    <h2>{area.name}</h2>
    <p class="muted">
      {area.size} nodes in {area.members.length} {area.members.length === 1 ? "part" : "parts"}, cohesion {Math.round(area.cohesion * 100)}%.
    </p>
    {#if area.hubs.length}
      <h3>Most connected</h3>
      <ul>
        {#each area.hubs as h (h)}
          <li><a href={nodeHash(h)}>{label(h)}</a></li>
        {/each}
      </ul>
    {/if}
  {:else if entry && !links}
    <p class="eyebrow">Repository</p>
    <h2>{entry.name}</h2>
    {#if linksFailed}
      <p class="error" role="alert">Could not load the links between repositories.</p>
    {:else}
      <p class="muted" role="status">Loading...</p>
    {/if}
  {:else if entry && links}
    <p class="eyebrow">Repository</p>
    <h2>{entry.name}</h2>
    {#if intro}<p class="readme">{intro}</p>{/if}
    <h3>Entry points</h3>
    {#if entry.entry_points.length}
      <ul>
        {#each entry.entry_points as id (id)}
          <li><a href={nodeHash(id)}>{label(id)}</a></li>
        {/each}
      </ul>
    {:else}
      <p class="muted">None found.</p>
    {/if}
    {#each [["Depends on", links.dependsOn], ["Used by", links.usedBy], ["Shares types with", links.sharesTypes]] as const as [title, list] (title)}
      <h3>{title}</h3>
      {#if list.length}
        <ul>
          {#each list as l (l.repo)}
            <li>{repoName(l.repo)} <span class="muted">{l.count}</span></li>
          {/each}
        </ul>
      {:else}
        <p class="muted">None.</p>
      {/if}
    {/each}
  {:else}
    {#if scope && scope.level !== "repo" && scope.level !== "system"}
      <p class="eyebrow">{scope.level}</p>
      <h2 class="mono">{scope.label}</h2>
    {:else}
      <h2>Nothing selected</h2>
    {/if}
    <p class="muted">Pick something to read it here: its signature, docs, code and how it connects.</p>
    <ul class="hints">
      <li><span class="dot" aria-hidden="true"></span><span>Click an item on the canvas, or browse the <button type="button" class="link" onclick={() => ws.setTab("files")}>file tree</button></span></li>
      <li><span class="dot" aria-hidden="true"></span><span>Press <kbd>/</kbd> to search any symbol by name or path</span></li>
      {#if !wholeRepo}
        <li><span class="dot" aria-hidden="true"></span><span>Press <kbd>Esc</kbd> to step back up the breadcrumb</span></li>
      {/if}
    </ul>
  {/if}
</div>

<style>
  .eyebrow {
    margin: 0 0 var(--space-1);
    font-size: var(--text-xs);
    text-transform: uppercase;
    letter-spacing: 0.07em;
    color: var(--accent);
    font-weight: 600;
  }
  h2 { font-size: 1.25rem; }
  .readme { max-width: 70ch; }
  .mono { font-family: var(--mono); }
  h3 { font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.07em; color: var(--muted); }
  ul { list-style: none; margin: 0; padding: 0; }
  li { padding: 0.25rem 0; }
  .hints { margin-top: var(--space-4); display: grid; gap: var(--space-2); }
  .hints li { display: flex; align-items: baseline; gap: var(--space-2); color: var(--muted); }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--accent); flex: none; transform: translateY(-1px); }
  .link { padding: 0; border: 0; background: none; color: var(--accent); font: inherit; display: inline; }
  .link:hover:not(:disabled) { background: none; text-decoration: underline; }
</style>
