<script lang="ts">
  // The Domain view: the product's domains as cards, joined where a flow crosses
  // from one to the next, and the flows step by step. Every card and step cites
  // nodes of the graph; a chip opens the node. Text is plain and never HTML.
  import { tick, untrack } from "svelte";
  import { plural } from "../../lib/atlas/labels";
  import { hasWords } from "../../lib/atlas/text";
  import { live } from "../../lib/live";
  import { Splitter, sizes } from "../../lib/split";
  import { viewKeyBlocked } from "../shortcuts/shortcuts";
  import { nodeHash, type CanvasProps } from "../../lib/workspace";
  import { domains } from "./domains.svelte";
  import GraphOnly from "./GraphOnly.svelte";
  import { BADGE, DOMAIN_CARD, badges, domainsOf, LEAST_SCALE, fitScale, flowCounts, hops, place, stepCounts, type Crossing, type DomainFlow, type Node } from "./model";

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
  const roundW = $derived(Math.round(stageW / 40) * 40);
  const roundH = $derived(Math.round(stageH / 40) * 40);
  const stage = $derived(roundW > 0 ? { width: roundW, height: roundH } : undefined);
  const placed = $derived(ready ? place(ready, stage) : null);
  /** Shrink to fit the stage, but never below what stays readable; past that the stage scrolls. */
  const scale = $derived(placed && stage ? Math.max(LEAST_SCALE, fitScale(placed, stageW, stageH)) : 1);
  const counts = $derived(ready ? stepCounts(ready) : new Map<string, number>());
  const passing = $derived(ready ? flowCounts(ready) : new Map<string, number>());
  const nodeById = $derived(new Map<string, Node>((ready?.nodes ?? []).map((n) => [n.id, n])));
  const nameOf = $derived(new Map((ready?.domains ?? []).map((d) => [d.id, d.name])));

  /** Of many flows, those with all of these words in their name or in the domains they pass through. */
  const MANY_FLOWS = 12;
  let wanted = $state("");
  const listed = $derived.by(() => {
    const flows = ready?.flows ?? [];
    // With few flows there is no field to clear.
    const has = hasWords(flows.length > MANY_FLOWS ? wanted : "");
    return flows.filter((f) => has(`${f.name} ${routes.get(f.id)}`));
  });

  /** The flow under the pointer in the list. */
  let hovered = $state<string | null>(null);
  /** The domain picked on the canvas: the flows through it are marked. */
  let focusDomain = $state<string | null>(null);

  const opened = $derived(ready?.flows.find((f) => f.id === domains.open) ?? null);
  /** The flow drawn on the map: the open one, or the one under the pointer in the list. */
  const flow = $derived(opened ?? ready?.flows.find((f) => f.id === hovered) ?? null);
  const flowDomains = $derived(new Set(flow ? domainsOf(flow) : []));
  /** The step the reader is on. */
  const at = $derived(opened ? domains.step : 0);
  const current = $derived(opened?.steps[at] ?? null);
  const flowHops = $derived(opened ? hops(opened) : []);
  /** The move into another domain that the current step makes, if it makes one. */
  const landing = $derived(flowHops.find((h) => h.step === at) ?? null);
  /** The number of each move, where it covers no card and no other number. */
  const numbers = $derived(placed ? badges(placed, flowHops) : []);
  /** The open flow's steps in each domain, by index. */
  const stepsAt = $derived(
    new Map((opened ? domainsOf(opened) : []).map((d) => [d, opened!.steps.flatMap((s, i) => (s.within === d ? [i] : []))])),
  );
  const throughFocus = (f: DomainFlow) => focusDomain !== null && f.steps.some((s) => s.within === focusDomain);
  /** The names of the domains that each flow passes through. */
  const routes = $derived(new Map((ready?.flows ?? []).map((f) => [f.id, domainsOf(f).map((id) => nameOf.get(id) ?? id).join(" → ")])));
  const isOn = (e: Crossing) => (flow ? e.flows.includes(flow.id) : focusDomain !== null && (e.from === focusDomain || e.to === focusDomain));
  /** With very many arrows, only those of what is looked at. */
  const drawn = $derived(placed ? (placed.many ? placed.edges.filter(isOn) : placed.edges) : []);

  let panel = $state<HTMLElement>();
  let stageEl = $state<HTMLElement>();

  async function openFlow(id: string) {
    domains.listScroll = panel?.scrollTop ?? 0;
    hovered = null;
    focusDomain = null;
    domains.open = id;
    domains.step = 0;
    await tick();
    if (panel) panel.scrollTop = 0;
    panel?.querySelector<HTMLElement>(".back")?.focus();
    showStep();
  }
  async function back() {
    const id = domains.open;
    domains.open = null;
    await tick();
    if (!panel) return;
    panel.scrollTop = domains.listScroll;
    [...panel.querySelectorAll<HTMLElement>("[data-flow]")].find((b) => b.dataset.flow === id)?.focus({ preventScroll: true });
  }
  async function goTo(i: number) {
    if (!opened) return;
    const from = document.activeElement;
    domains.step = Math.max(0, Math.min(i, opened.steps.length - 1));
    await tick();
    // Previous or Next, pressed to the end of the flow, is disabled now and drops focus: keep it in the panel.
    if (from instanceof HTMLButtonElement && from.disabled && panel?.contains(from)) {
      (panel.querySelector<HTMLElement>(".nav button:not(:disabled)") ?? panel.querySelector<HTMLElement>(".back"))?.focus();
    }
    showStep();
  }
  const focusin = () => (domains.focused = true);
  function focusout(e: FocusEvent) {
    // An element that is removed may say so too; only one that is still there was left by the reader.
    const left = e.target as HTMLElement;
    queueMicrotask(() => {
      if (left.isConnected && !document.activeElement?.closest(".flows, .dots")) domains.focused = false;
    });
  }
  // A new graph draws the view again, and its answer can move the step: the step stays in view, and keeps the focus if the flow had it.
  $effect(() => {
    if (ready) untrack(() => { refocus(); showStep(); });
  });
  function refocus() {
    const on = document.activeElement;
    if (!opened || !domains.focused || (on !== document.body && !on?.matches(".steps .text"))) return;
    panel?.querySelector<HTMLElement>('.steps li[aria-current="step"] .text')?.focus({ preventScroll: true });
  }
  // Its card stays in view when the cards are laid out for another size.
  $effect(() => {
    if (placed) untrack(showCard);
  });
  /** Scrolls the current step and its domain card into view where they are not; `showCard` only the card. */
  function showStep() {
    panel?.querySelector<HTMLElement>('.steps li[aria-current="step"]')?.scrollIntoView?.({ block: "nearest" });
    showCard();
  }
  function showCard() {
    const card = [...(stageEl?.querySelectorAll<HTMLElement>("[data-domain]") ?? [])].find((c) => c.dataset.domain === current?.within);
    card?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  }
  /** Arrow keys move through the open flow's steps; Escape goes back to the list. */
  function keys(e: KeyboardEvent) {
    if (!opened || viewKeyBlocked(e)) return;
    if (e.key === "ArrowRight" || e.key === "ArrowDown") void goTo(at + 1);
    else if (e.key === "ArrowLeft" || e.key === "ArrowUp") void goTo(at - 1);
    else if (e.key === "Escape") void back();
    else return;
    e.preventDefault();
  }
  function pickDomain(id: string) {
    if (opened) {
      // On an open flow, a card goes to the flow's next step in that domain.
      const here = stepsAt.get(id);
      if (here?.length) void goTo(here.find((i) => i > at) ?? here[0]!);
      return;
    }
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
    <div class="body" style:--flows-w="{sizes.flows.value}px">
      <div class="stage" role="region" aria-label="Domain map" bind:this={stageEl} bind:clientWidth={stageW} bind:clientHeight={stageH}>
        <div class="fit" style:width="{placed.width * scale}px" style:height="{placed.height * scale}px">
        <div class="plane" style:width="{placed.width}px" style:height="{placed.height}px" style:transform="scale({scale})">
          <svg class="edges" class:stepping={opened !== null} width={placed.width} height={placed.height} aria-hidden="true">
            <defs>
              <marker id="domain-arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                <path d="M0,1 L9,5 L0,9 z" />
              </marker>
              <marker id="domain-arrow-on" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
                <path d="M0,1 L9,5 L0,9 z" />
              </marker>
            </defs>
            {#each drawn as e (`${e.from}\u0000${e.to}`)}
              {@const on = isOn(e)}
              {@const off = (flow || focusDomain) && !on}
              {@const cur = landing !== null && landing.from === e.from && landing.to === e.to}
              <path class="edge" class:on class:off class:cur d={e.path} marker-end={on ? "url(#domain-arrow-on)" : "url(#domain-arrow)"} />
              {#if !(opened && on) && !placed.many && e.flows.length > 1}
                <text class="count" class:off x={e.mid.x} y={e.mid.y - 6}>{e.flows.length} flows</text>
              {/if}
            {/each}
          </svg>
          {#each ready.domains as d (d.id)}
            {@const p = placed.positions[d.id]!}
            {@const dim = (flow && !flowDomains.has(d.id)) || (focusDomain !== null && focusDomain !== d.id && !flow)}
            {@const here = current?.within === d.id}
            <article
              class="card"
              class:dim
              class:focus={focusDomain === d.id}
              class:inflow={flow && flowDomains.has(d.id)}
              class:here
              class:from={landing?.from === d.id}
              class:quiet={opened && !here && landing?.from !== d.id && flowDomains.has(d.id)}
              style:left="{p.x}px"
              style:top="{p.y}px"
              style:width="{DOMAIN_CARD.width}px"
              style:height="{DOMAIN_CARD.height}px"
              aria-labelledby="dom-{d.id}"
              aria-current={here ? "step" : undefined}
              data-domain={d.id}
            >
              <button
                type="button"
                class="head"
                aria-pressed={opened ? undefined : focusDomain === d.id}
                onclick={() => pickDomain(d.id)}
                title={opened ? (stepsAt.has(d.id) ? `Go to the next step of ${opened.name} in ${d.name}` : `${opened.name} does not pass through ${d.name}`) : `Mark the flows through ${d.name}`}
              >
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
                {plural(counts.get(d.id) ?? 0, "step")} · {plural(passing.get(d.id) ?? 0, "flow")}
              </footer>
            </article>
            {#if opened && stepsAt.has(d.id)}
              <!-- The open flow's steps in this domain, on the card's top edge. -->
              <div class="dots" role="group" onfocusin={focusin} onfocusout={focusout} aria-label="Steps in {d.name}" style:left="{p.x + 12}px" style:top="{p.y - 12}px" style:max-width="{DOMAIN_CARD.width - 24}px">
                {#each stepsAt.get(d.id)! as i (i)}
                  <button type="button" class:cur={i === at} class:done={i < at} aria-current={i === at ? "step" : undefined} onclick={() => goTo(i)} onkeydown={keys} title={opened.steps[i]!.text}>
                    {i + 1}
                  </button>
                {/each}
              </div>
            {/if}
          {/each}
          <!-- Above the cards: the open flow's moves, numbered as the steps in the panel. -->
          <svg class="edges over" width={placed.width} height={placed.height} aria-hidden="true">
            {#each numbers as m (m.step)}
              <g class="hop" class:cur={m.step === at} transform="translate({m.x},{m.y})">
                <circle r={BADGE} />
                <text dy="4">{m.step + 1}</text>
              </g>
            {/each}
          </svg>
        </div>
        </div>
      </div>

      <Splitter size={sizes.flows} label="Resize the flows panel" />
      <aside class="flows" aria-label="Flows" bind:this={panel} onfocusin={focusin} onfocusout={focusout}>
        {#if opened}
          <div class="detail">
            <button type="button" class="back" onclick={back} onkeydown={keys}>← Back to flows</button>
            <h3 class="title">{opened.name}</h3>
            <p class="route">{routes.get(opened.id)}</p>
            <div class="nav">
              <button type="button" onclick={() => goTo(at - 1)} onkeydown={keys} disabled={at === 0}>← Previous</button>
              <span class="where" aria-live="polite">Step {at + 1} of {opened.steps.length}</span>
              <button type="button" onclick={() => goTo(at + 1)} onkeydown={keys} disabled={at === opened.steps.length - 1}>Next →</button>
            </div>
            <ol class="steps" aria-label="Steps of {opened.name}">
              {#each opened.steps as s, i (i)}
                {@const crossed = i > 0 && opened.steps[i - 1]!.within !== s.within}
                <li class:crossed class:cur={i === at} class:done={i < at} aria-current={i === at ? "step" : undefined}>
                  {#if crossed}<span class="cross">into {nameOf.get(s.within) ?? s.within}</span>{/if}
                  <button type="button" class="text" onclick={() => goTo(i)} onkeydown={keys}>{s.text}</button>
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
          </div>
        {:else}
          <h3>Flows</h3>
          {#if ready.flows.length === 0}
            <p class="muted">The agent named no flow that cites code.</p>
          {/if}
          {#if ready.flows.length > MANY_FLOWS}
            <input class="find" type="search" bind:value={wanted} placeholder="Find a flow" aria-label="Find a flow" />
            {#if !listed.length}<p class="muted">No flow matches.</p>{/if}
          {/if}
          <ul class="list">
            {#each listed as f (f.id)}
              <li>
                <button
                  type="button"
                  class="flow"
                  class:through={throughFocus(f)}
                  data-flow={f.id}
                  onclick={() => openFlow(f.id)}
                  onpointerenter={() => (hovered = f.id)}
                  onpointerleave={() => (hovered = null)}
                >
                  <span class="fname">{f.name}</span>
                  <span class="route">{routes.get(f.id)}</span>
                </button>
              </li>
            {/each}
          </ul>
          {#if ready.flows.length}
            <p class="hint">Pick a flow to follow it step by step.</p>
          {/if}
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

  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr) auto min(var(--flows-w), 60%); border-top: 1px solid var(--border); }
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
  .edge.on.cur {
    stroke-width: 3.2;
    stroke-dasharray: 9 6;
    animation: along 0.9s linear infinite;
  }
  /* While a flow is open, its moves stay visible but quiet; the current one stands out. */
  .edges.over { pointer-events: none; }
  .edges.stepping .edge.on:not(.cur) { opacity: 0.5; }
  @keyframes along { from { stroke-dashoffset: 15; } to { stroke-dashoffset: 0; } }
  @media (prefers-reduced-motion: reduce) { .edge.on.cur { animation: none; } }
  marker path { fill: var(--muted); }
  #domain-arrow-on path { fill: var(--accent); }
  .hop circle { fill: var(--surface); stroke: var(--accent-line); stroke-width: 1.5; }
  .hop text { font-size: 11px; font-weight: 600; fill: var(--accent); text-anchor: middle; }
  .hop.cur circle { fill: var(--accent); stroke: var(--accent); }
  .hop.cur text { fill: var(--surface); }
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
  .card.dim { opacity: 0.35; }
  .card.quiet { opacity: 0.7; }
  .card.from { border-color: var(--accent-line); }
  .card.here { border-color: var(--accent); border-top-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft), var(--shadow); }
  .dots { position: absolute; z-index: 2; display: flex; flex-wrap: wrap; gap: 4px; }
  .dots button {
    min-width: 1.4rem;
    height: 1.4rem;
    padding: 0 0.3rem;
    font-size: var(--text-xs);
    font-weight: 600;
    line-height: 1;
    color: var(--accent);
    background: var(--surface);
    border: 1.5px solid var(--accent-line);
    border-radius: 999px;
  }
  .dots button.done { background: var(--accent-soft); }
  .dots button.cur { color: var(--surface); background: var(--accent); border-color: var(--accent); }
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
  .flows > h3 { margin: 0 0 var(--space-2); font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); }
  .find { width: 100%; margin-bottom: var(--space-2); }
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
  .steps .text {
    display: block;
    width: 100%;
    margin: 0 0 var(--space-1);
    padding: var(--space-1) var(--space-2);
    font-size: var(--text-sm);
    line-height: 1.45;
    text-align: left;
    color: var(--text);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius);
  }
  .steps .text:hover { background: var(--surface-2); }
  .steps li.done::before { background: var(--accent-soft); }
  .steps li.done { border-left-color: var(--accent-line); }
  .steps li.cur::before { color: var(--surface); background: var(--accent); box-shadow: 0 0 0 4px var(--accent-soft); }
  .steps li.cur .text { background: var(--accent-soft); border-color: var(--accent-line); }
  .steps li:not(.cur) .cites { opacity: 0.75; }

  .detail { display: flex; flex-direction: column; gap: var(--space-2); }
  .back { align-self: flex-start; font-size: var(--text-sm); padding: 0.2rem 0.6rem; }
  .detail .title { margin: var(--space-1) 0 0; font-size: var(--text-lg); }
  .detail .route { margin: 0; }
  .nav { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); margin-bottom: var(--space-2); }
  .nav button { font-size: var(--text-sm); padding: 0.2rem 0.6rem; }
  .where { font-size: var(--text-xs); color: var(--muted); }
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
