<script lang="ts">
  // The Domain view: the product's domains as cards, joined where a flow crosses
  // from one to the next, and the flows step by step. Every card and step cites
  // nodes of the graph; a chip opens the node. Text is plain and never HTML.
  import { untrack } from "svelte";
  import { live } from "../../lib/live";
  import { nodeHash, type CanvasProps } from "../../lib/workspace";
  import { domains } from "./domains.svelte";
  import GraphOnly from "./GraphOnly.svelte";
  import { DOMAIN_CARD, domainsOf, fitScale, place, stepCounts, type DomainFlow, type Node } from "./model";

  // Optional so tests can render the view alone; the shell always passes it.
  let { workspace }: Partial<CanvasProps> = $props();
  const selected = $derived(workspace?.selection ?? null);

  $effect(() => {
    const v = live.version;
    untrack(() => domains.ensure(v));
  });

  const view = $derived(domains.view);
  const ready = $derived(view && domains.available ? view : null);
  let stageW = $state(0);
  let stageH = $state(0);
  // Re-laid out only when the stage changes by a noticeable step, not on every pixel of a resize.
  const stage = $derived(stageW > 0 ? { width: Math.round(stageW / 40) * 40, height: Math.round(stageH / 40) * 40 } : undefined);
  const placed = $derived(ready ? place(ready, stage) : null);
  /** Shrink to fit the stage, but never below what stays readable; past that the stage scrolls. */
  const scale = $derived(placed && stage ? Math.max(0.75, fitScale(placed, stageW, stageH)) : 1);
  const counts = $derived(ready ? stepCounts(ready) : new Map<string, number>());
  const nodeById = $derived(new Map<string, Node>((ready?.nodes ?? []).map((n) => [n.id, n])));
  const nameOf = $derived(new Map((ready?.domains ?? []).map((d) => [d.id, d.name])));

  /** The flow picked in the list, and the one under the pointer (which wins while it is there). */
  let picked = $state<string | null>(null);
  let hovered = $state<string | null>(null);
  /** The domain picked on the canvas: the flows through it are marked. */
  let focusDomain = $state<string | null>(null);

  const flow = $derived(ready?.flows.find((f) => f.id === (hovered ?? picked)) ?? null);
  const flowDomains = $derived(new Set(flow ? domainsOf(flow) : []));
  const throughFocus = (f: DomainFlow) => focusDomain !== null && f.steps.some((s) => s.within === focusDomain);
  const flowsOf = (domain: string) => (ready?.flows ?? []).filter((f) => f.steps.some((s) => s.within === domain)).length;

  function pickFlow(id: string) {
    picked = picked === id ? null : id;
  }
  function pickDomain(id: string) {
    focusDomain = focusDomain === id ? null : id;
  }
  const label = (id: string) => nodeById.get(id)?.label ?? id;
  const where = (id: string) => {
    const n = nodeById.get(id);
    return n?.file ? `${n.file}${n.span ? `:${n.span.start}` : ""}` : id;
  };
  /** What a step's citation shows: the file and line, or the file and that the node has no line. */
  const citedAt = (id: string) => {
    const n = nodeById.get(id);
    if (!n?.file) return id;
    return n.span ? `${n.file}:${n.span.start}` : `${n.file} (no line)`;
  };
</script>

<section class="domain-view" aria-labelledby="domain-title">
  <header class="bar">
    <div>
      <h2 id="domain-title">Domains</h2>
      <p class="lead">
        What the product does, in its own words,
        {ready ? "as a local agent read the graph. Every domain and step cites the code it rests on." : "once a local agent has read the graph."}
      </p>
    </div>
    {#if ready}
      <span class="status" data-status={ready.status}>
        {ready.status === "stale" ? "Built for an earlier graph" : "Built by a local agent"}
      </span>
    {/if}
  </header>

  {#if domains.error && !view}
    <div class="empty">
      <GraphOnly title="The domain view could not be loaded" reason={domains.reason ?? undefined} />
      <p class="retry"><button type="button" onclick={() => void domains.load()}>Try again</button></p>
    </div>
  {:else if !view}
    <p class="loading" role="status">Loading the domain view…</p>
  {:else if !ready || !placed}
    <div class="empty">
      <GraphOnly
        title={view.status === "stale" ? "The domain view no longer matches the code" : undefined}
        reason={domains.reason ?? undefined}
      />
    </div>
  {:else}
    {#if domains.error}
      <p class="stale" role="alert">
        The domain view could not be loaded again ({domains.error}); this is the last one loaded, which may be out of date.
        <button type="button" onclick={() => void domains.load()}>Try again</button>
      </p>
    {/if}
    {#if ready.status === "stale"}
      <p class="stale" role="status">
        The code changed since this view was built. What cited code that is gone has been dropped, and code added since is not in it. Run <code>cairn bake</code> again to rebuild it.
      </p>
    {/if}
    <div class="body">
      <div class="stage" role="region" aria-label="Domain map" bind:clientWidth={stageW} bind:clientHeight={stageH}>
        <div class="fit" style:width="{placed.width * scale}px" style:height="{placed.height * scale}px">
        <div class="plane" style:width="{placed.width}px" style:height="{placed.height}px" style:transform="scale({scale})">
          <svg class="edges" width={placed.width} height={placed.height} aria-hidden="true">
            <defs>
              <marker id="domain-arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                <path d="M0,1 L9,5 L0,9 z" />
              </marker>
            </defs>
            {#each placed.edges as e (`${e.from}\u0000${e.to}`)}
              {@const on = flow ? e.flows.includes(flow.id) : focusDomain ? e.from === focusDomain || e.to === focusDomain : false}
              {@const off = (flow || focusDomain) && !on}
              <path class="edge" class:on class:off d={e.path} marker-end="url(#domain-arrow)" />
              {#if e.flows.length > 1}
                <text class="count" class:off x={e.mid.x} y={e.mid.y - 6}>{e.flows.length} flows</text>
              {/if}
            {/each}
          </svg>
          {#each ready.domains as d (d.id)}
            {@const p = placed.positions[d.id]!}
            {@const dim = (flow && !flowDomains.has(d.id)) || (focusDomain !== null && focusDomain !== d.id && !flow)}
            <article
              class="card"
              class:dim
              class:focus={focusDomain === d.id}
              class:inflow={flow && flowDomains.has(d.id)}
              style:left="{p.x}px"
              style:top="{p.y}px"
              style:width="{DOMAIN_CARD.width}px"
              style:height="{DOMAIN_CARD.height}px"
              aria-labelledby="dom-{d.id}"
              data-domain={d.id}
            >
              <button type="button" class="head" aria-pressed={focusDomain === d.id} onclick={() => pickDomain(d.id)} title="Mark the flows through {d.name}">
                <span class="name" id="dom-{d.id}">{d.name}</span>
                <span class="tag" title="Written by a local agent, checked against the graph">agent</span>
              </button>
              <p class="summary">{d.summary.text}</p>
              <ul class="entities" aria-label="Code in {d.name}">
                {#each d.entities.slice(0, 4) as id (id)}
                  <li><a href={nodeHash(id)} title={where(id)} aria-current={selected === id || undefined}>{label(id)}</a></li>
                {/each}
                {#if d.entities.length > 4}<li class="more">+{d.entities.length - 4}</li>{/if}
              </ul>
              <footer>
                {counts.get(d.id) ?? 0} {counts.get(d.id) === 1 ? "step" : "steps"} · {flowsOf(d.id)} {flowsOf(d.id) === 1 ? "flow" : "flows"}
              </footer>
            </article>
          {/each}
        </div>
        </div>
      </div>

      <aside class="flows" aria-label="Flows">
        <h3>Flows</h3>
        {#if ready.flows.length === 0}
          <p class="muted">The agent named no flow that cites code.</p>
        {/if}
        <ul class="list">
          {#each ready.flows as f (f.id)}
            <li>
              <button
                type="button"
                class="flow"
                class:through={throughFocus(f)}
                aria-pressed={picked === f.id}
                onclick={() => pickFlow(f.id)}
                onpointerenter={() => (hovered = f.id)}
                onpointerleave={() => (hovered = null)}
              >
                <span class="fname">{f.name}</span>
                <span class="route">{domainsOf(f).map((id) => nameOf.get(id) ?? id).join(" → ")}</span>
              </button>
            </li>
          {/each}
        </ul>
        {#if flow}
          <ol class="steps" aria-label="Steps of {flow.name}">
            {#each flow.steps as s, i (i)}
              {@const crossed = i > 0 && flow.steps[i - 1]!.within !== s.within}
              <li class:crossed>
                {#if crossed}<span class="cross">into {nameOf.get(s.within) ?? s.within}</span>{/if}
                <p>{s.text}</p>
                <div class="cites">
                  {#if i === 0}<span class="in">{nameOf.get(s.within) ?? s.within}</span>{/if}
                  {#each s.cites as id (id)}
                    <a class="cite" href={nodeHash(id)} title={where(id)} aria-current={selected === id || undefined}>
                      <span class="lbl">{label(id)}</span>
                      <span class="at">{citedAt(id)}</span>
                    </a>
                  {/each}
                </div>
              </li>
            {/each}
          </ol>
        {:else if ready.flows.length}
          <p class="hint">Pick a flow to follow it step by step.</p>
        {/if}
      </aside>
    </div>
  {/if}
</section>

<style>
  .domain-view { height: 100%; display: flex; flex-direction: column; min-height: 0; }
  .bar {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-4) var(--space-5) var(--space-3);
  }
  h2 { margin: 0; font-size: var(--text-xl); }
  .lead { margin: var(--space-1) 0 0; color: var(--muted); font-size: var(--text-sm); max-width: 48rem; }
  .status {
    flex: none;
    font-size: var(--text-xs);
    padding: 0.2rem 0.6rem;
    border-radius: 999px;
    color: var(--accent);
    background: var(--accent-soft);
    border: 1px solid var(--accent-line);
  }
  .status[data-status="stale"] { color: var(--warn); background: var(--warn-soft); border-color: var(--warn); }
  .stale {
    margin: 0 var(--space-5) var(--space-3);
    padding: var(--space-2) var(--space-3);
    font-size: var(--text-sm);
    background: var(--warn-soft);
    border: 1px solid var(--warn);
    border-radius: var(--radius);
  }
  .loading, .muted, .hint { color: var(--muted); font-size: var(--text-sm); }
  .loading { padding: 0 var(--space-5); }
  .empty { overflow: auto; min-height: 0; }
  .retry { max-width: 64rem; margin: 0 auto; padding: 0 var(--space-6) var(--space-6); }

  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr) 21rem; border-top: 1px solid var(--border); }
  .stage {
    overflow: auto;
    min-height: 0;
    background-color: var(--bg);
    background-image: radial-gradient(circle, var(--border) 1px, transparent 1px);
    background-size: 22px 22px;
  }
  .fit { margin: 0 auto; }
  .plane { position: relative; transform-origin: 0 0; }
  .edges { position: absolute; inset: 0; overflow: visible; }
  .edge { fill: none; stroke: var(--border-strong); stroke-width: 1.6; transition: stroke 120ms var(--ease), opacity 120ms var(--ease); }
  .edge.on { stroke: var(--accent); stroke-width: 2.4; }
  .edge.off, .count.off { opacity: 0.25; }
  marker path { fill: var(--muted); }
  .count { font-size: 11px; fill: var(--muted); text-anchor: middle; paint-order: stroke; stroke: var(--bg); stroke-width: 4px; }

  .card {
    position: absolute;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    background: var(--surface);
    border: 1px solid var(--border);
    border-top: 3px solid var(--accent-line);
    border-radius: var(--radius);
    transition: opacity 120ms var(--ease), border-color 120ms var(--ease);
    overflow: hidden;
  }
  .card:hover { border-color: var(--border-strong); border-top-color: var(--accent); }
  .card.focus, .card.inflow { border-color: var(--accent-line); border-top-color: var(--accent); }
  .card.dim { opacity: 0.4; }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text);
    text-align: left;
  }
  .head:hover { background: transparent; }
  .name { font-weight: 600; font-size: var(--text-lg); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tag {
    flex: none;
    font-size: 0.6875rem;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 0 0.35rem;
  }
  .summary {
    flex: none;
    margin: 0;
    color: var(--muted);
    font-size: var(--text-sm);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .entities { flex: none; list-style: none; margin: 0; padding: 0; display: flex; flex-wrap: wrap; gap: var(--space-1); max-height: 3.7rem; overflow: hidden; }
  .entities a, .cites a, .more, .in {
    display: inline-block;
    max-width: 11rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--mono);
    font-size: var(--text-xs);
    padding: 0.1rem 0.45rem;
    color: var(--muted);
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    text-decoration: none;
  }
  .entities a:hover, .cites a:hover { color: var(--accent); border-color: var(--accent-line); }
  .entities a[aria-current], .cites a[aria-current] { color: var(--accent); background: var(--accent-soft); border-color: var(--accent); }
  .more { color: var(--faint); background: transparent; }
  .card footer { margin-top: auto; font-size: var(--text-xs); color: var(--faint); }

  .flows { overflow: auto; min-height: 0; padding: var(--space-4); background: var(--surface); border-left: 1px solid var(--border); }
  .flows h3 { margin: 0 0 var(--space-2); font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); }
  .list { list-style: none; margin: 0 0 var(--space-4); padding: 0; display: grid; gap: var(--space-1); }
  .flow {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    padding: var(--space-2) var(--space-3);
    text-align: left;
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius);
  }
  .flow:hover { background: var(--surface-2); }
  .flow.through { border-color: var(--border-strong); }
  .flow[aria-pressed="true"] { background: var(--accent-soft); border-color: var(--accent-line); }
  .fname { font-weight: 600; color: var(--text); }
  .route { font-size: var(--text-xs); color: var(--muted); }
  .steps { list-style: none; margin: 0; padding: 0; counter-reset: step; }
  .steps li {
    position: relative;
    counter-increment: step;
    padding: 0 0 var(--space-3) var(--space-6);
    border-left: 2px solid var(--border-strong);
    margin-left: 0.7rem;
  }
  .steps li:last-child { border-left-color: transparent; }
  .steps li::before {
    content: counter(step);
    position: absolute;
    left: -0.8rem;
    top: 0;
    width: 1.5rem;
    height: 1.5rem;
    display: grid;
    place-items: center;
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--accent);
    background: var(--surface);
    border: 2px solid var(--accent);
    border-radius: 50%;
  }
  .steps p { margin: 0 0 var(--space-1); font-size: var(--text-sm); line-height: 1.45; }
  .cross {
    display: inline-block;
    margin-bottom: var(--space-1);
    font-size: var(--text-xs);
    color: var(--accent);
  }
  .cross::before { content: "→ "; }
  .cites { display: flex; flex-wrap: wrap; gap: var(--space-1); }
  .cites a.cite { display: inline-flex; flex-direction: column; max-width: 100%; }
  .cites .at { font-size: 0.6875rem; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .in { color: var(--accent); border-color: var(--accent-line); background: var(--accent-soft); font-family: var(--font); }
  code { font-family: var(--mono); }
</style>
