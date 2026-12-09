<script lang="ts">
  // The toolbar's Filter button and its panel: kind, category, complexity, area
  // and confidence. Choices combine, are kept in the URL, and the count under
  // them is what `exportGraph` would return for them right now.
  import { onMount } from "svelte";
  import { get, type Schemas } from "../../../api/client";
  import { live } from "../../../lib/live";
  import { CATEGORIES, useWorkspace, type Category } from "../../../lib/workspace";
  import { addCanvasOverlay } from "../../canvas/hooks.svelte";
  import { exportGraph, type GraphExport } from "../../export/graph";
  import { COMPLEXITIES, CONFIDENCES, isActive, keepsCard, keepsEdge, tally, toGraphFilter } from "./filter";
  import { filters } from "./filter.svelte";
  import Popover from "./Popover.svelte";

  const ws = useWorkspace();

  // The URL says what is filtered when the page opens; changes are written back.
  for (const c of filters.readUrl()) if (!ws.hidden.includes(c)) ws.toggleCategory(c);
  $effect(() => filters.writeUrl(ws.hidden));

  const active = $derived(
    filters.values.kinds.length +
      filters.values.complexities.length +
      filters.values.areas.length +
      filters.values.confidences.length +
      ws.hidden.length,
  );

  // The canvas keeps what the filter keeps and fades the rest; categories are hidden by the canvas itself.
  onMount(() =>
    addCanvasOverlay({
      id: "filter",
      card: (card) => (isActive(filters.values, []) && !keepsCard(filters.values, card) ? { dim: true } : null),
      edge: (edge) => (isActive(filters.values, []) && !keepsEdge(filters.values, edge) ? { dim: true } : null),
    }),
  );

  // What there is to choose from: the whole graph, read when the panel first opens.
  let all = $state<GraphExport | null>(null);
  let areas = $state<Schemas["Area"][]>([]);
  let loadError = $state<string | null>(null);
  let loadedFor = -1;

  async function load() {
    if (loadedFor === live.version) return;
    const mine = (loadedFor = live.version);
    try {
      const [g, repo] = await Promise.all([
        exportGraph(toGraphFilter({ kinds: [], complexities: [], areas: [], confidences: [] }, [])),
        get("/api/repo"),
      ]);
      if (mine !== loadedFor) return;
      all = g;
      areas = repo.areas;
      loadError = null;
    } catch (e) {
      if (mine === loadedFor) loadedFor = -1;
      loadError = e instanceof Error ? e.message : "could not read the graph";
    }
  }

  // A new graph while the panel has been opened: read the choices again.
  $effect(() => {
    void live.version;
    if (loadedFor !== -1 && all) void load();
  });

  const kinds = $derived([...tally(all?.nodes.map((n) => n.kind) ?? [])].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])));
  const categoryCounts = $derived(tally(all?.nodes.map((n) => n.category) ?? []));
  const complexityCounts = $derived(tally(all?.nodes.map((n) => n.complexity) ?? []));
  const confidenceCounts = $derived(tally(all?.edges.map((e) => e.confidence) ?? []));

  // What the filter keeps, as the server counts it; a newer answer replaces an older one.
  let kept = $state<{ nodes: number; edges: number } | null>(null);
  let seq = 0;
  $effect(() => {
    const request = toGraphFilter(filters.values, ws.hidden);
    void live.version;
    if (!all) return;
    const mine = ++seq;
    const timer = setTimeout(() => {
      exportGraph(request).then(
        (g) => {
          if (mine === seq) kept = { nodes: g.nodes.length, edges: g.edges.length };
        },
        () => {
          if (mine === seq) kept = null;
        },
      );
    }, 120);
    return () => clearTimeout(timer);
  });

  const fmt = (n: number) => n.toLocaleString("en");
  const nodeTotal = $derived(all?.nodes.length ?? 0);
  const edgeTotal = $derived(all?.edges.length ?? 0);

  function clear() {
    filters.clear();
    ws.showAllCategories();
  }
  const shown = (c: Category) => !ws.hidden.includes(c);
  // Hiding every category leaves nothing, which `exportGraph` cannot ask for: the last one stays.
  const lastShown = (c: Category) => shown(c) && ws.hidden.length === CATEGORIES.length - 1;
</script>

{#snippet icon()}
  <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2 3.5h12L9.5 9v4l-3 1.5V9z" /></svg>
{/snippet}

{#snippet chip(label: string, count: number | undefined, on: boolean, toggle: () => void, name: string)}
  <button type="button" class="chip" role="checkbox" aria-checked={on} aria-label="{name} {label}" onclick={toggle}>
    <span class="dot" aria-hidden="true"></span>
    <span class="name">{label}</span>
    {#if count !== undefined}<span class="n">{fmt(count)}</span>{/if}
  </button>
{/snippet}

<Popover label="Filter" badge={active} {icon} onopen={() => void load()}>
  <div class="head">
    <h2>Filter</h2>
    <button type="button" class="ghost" disabled={active === 0} onclick={clear}>Clear all</button>
  </div>

  {#if loadError}
    <p class="error" role="alert">Could not read the graph: {loadError}</p>
  {/if}

  <section aria-labelledby="f-cat">
    <h3 id="f-cat">Category</h3>
    <div class="chips">
      {#each CATEGORIES as c (c)}
        {@render chip(c, categoryCounts.get(c), shown(c), () => lastShown(c) || ws.toggleCategory(c), "Category")}
      {/each}
    </div>
  </section>

  <section aria-labelledby="f-kind">
    <h3 id="f-kind">Kind</h3>
    <div class="chips">
      {#each kinds as [k, n] (k)}
        {@render chip(k, n, filters.values.kinds.includes(k), () => filters.toggle("kinds", k), "Kind")}
      {:else}
        <span class="muted">{all ? "No kinds" : "Loading"}</span>
      {/each}
    </div>
  </section>

  <section aria-labelledby="f-cx">
    <h3 id="f-cx">Complexity</h3>
    <div class="chips">
      {#each COMPLEXITIES as c (c)}
        {@render chip(c, complexityCounts.get(c), filters.values.complexities.includes(c), () => filters.toggle("complexities", c), "Complexity")}
      {/each}
    </div>
  </section>

  {#if areas.length}
    <section aria-labelledby="f-area">
      <h3 id="f-area">Area</h3>
      <div class="chips">
        {#each areas as a (a.id)}
          {@render chip(a.name, a.size, filters.values.areas.includes(a.id), () => filters.toggle("areas", a.id), "Area")}
        {/each}
      </div>
    </section>
  {/if}

  <section aria-labelledby="f-conf">
    <h3 id="f-conf">Confidence of links</h3>
    <div class="chips">
      {#each CONFIDENCES as c (c)}
        {@render chip(c.toLowerCase(), confidenceCounts.get(c), filters.values.confidences.includes(c), () => filters.toggle("confidences", c), "Confidence")}
      {/each}
    </div>
  </section>

  <p class="foot" role="status" aria-live="polite" data-testid="filter-count">
    {#if kept}
      <strong>{fmt(kept.nodes)}</strong> of {fmt(nodeTotal)} nodes · <strong>{fmt(kept.edges)}</strong> of {fmt(edgeTotal)} links
    {:else if all}
      {fmt(nodeTotal)} nodes · {fmt(edgeTotal)} links
    {:else}
      Counting
    {/if}
  </p>
</Popover>

<style>
  .head { display: flex; align-items: center; justify-content: space-between; margin-bottom: var(--space-3); }
  h2 { margin: 0; font-size: var(--text-lg); }
  .head button { font-size: var(--text-sm); color: var(--muted); }
  section { margin-bottom: var(--space-4); }
  h3 { margin: 0 0 var(--space-2); font-size: var(--text-xs); font-weight: 600; letter-spacing: 0.06em; text-transform: uppercase; color: var(--faint); }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip {
    gap: 0.4rem;
    padding: 0.2rem 0.6rem 0.2rem 0.45rem;
    border-radius: 999px;
    background: transparent;
    border-color: var(--border);
    color: var(--muted);
    font-size: var(--text-sm);
  }
  .chip:hover:not(:disabled) { background: var(--surface-2); border-color: var(--border-strong); color: var(--text); }
  .chip[aria-checked="true"] { background: var(--accent-soft); border-color: var(--accent-line); color: var(--text); }
  .dot { width: 0.5rem; height: 0.5rem; border-radius: 50%; border: 1.5px solid var(--faint); }
  .chip[aria-checked="true"] .dot { background: var(--accent); border-color: var(--accent); }
  .n { font-family: var(--mono); font-size: var(--text-xs); color: var(--faint); }
  .foot {
    margin: var(--space-2) 0 0;
    padding-top: var(--space-3);
    border-top: 1px solid var(--border);
    font-size: var(--text-sm);
    color: var(--muted);
  }
  .foot strong { color: var(--text); font-variant-numeric: tabular-nums; }
</style>
