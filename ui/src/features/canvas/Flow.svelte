<script lang="ts">
  import "@xyflow/svelte/dist/style.css";
  import {
    Background,
    BackgroundVariant,
    MiniMap,
    Panel,
    SvelteFlow,
    useSvelteFlow,
    useViewport,
    type Edge,
    type Node,
  } from "@xyflow/svelte";
  import { tick, untrack } from "svelte";
  import { parseLocation, type Crumb, type Workspace } from "../../lib/workspace";
  import CardNode from "./CardNode.svelte";
  import type { CanvasData } from "./data";
  import GroupNode from "./GroupNode.svelte";
  import { canvasHooks } from "./hooks.svelte";
  import { CARD, CHIP, type LayoutInput, type LayoutResult, type Placed } from "./layout";
  import LinkEdge from "./LinkEdge.svelte";
  import { MAX_CARDS, foldLevel, isMore, neighbours, type Block, type CanvasEdge, type Card, type Level } from "./model";
  import { runLayout } from "./run-layout";
  import { crumbHash, levelIn } from "./url";
  import { CanvasUi, provideCanvasUi } from "./ui.svelte";
  import ZoomControls from "./ZoomControls.svelte";

  interface Props {
    workspace: Workspace;
    data: CanvasData;
  }
  let { workspace: ws, data }: Props = $props();

  const flow = useSvelteFlow();
  const ui = provideCanvasUi(new CanvasUi(open));

  const nodeTypes = { card: CardNode, group: GroupNode };
  const edgeTypes = { link: LinkEdge };
  /** Edge labels are always drawn up to this many edges; above it, on hover. */
  const LABELS_UP_TO = 14;
  /** Deep dive labels more edges, with their confidence; above this still on hover. */
  const DEEP_LABELS_UP_TO = 40;

  let nodes = $state.raw<Node[]>([]);
  let edges = $state.raw<Edge[]>([]);
  let level = $state.raw<Level | null>(null);
  let placed = $state.raw<LayoutResult | null>(null);
  /** The breadcrumb down to the level on screen (the trail it was loaded from may have moved on since). */
  let shownTrail: readonly Crumb[] = [];
  let loading = $state(false);
  let error = $state<string | null>(null);
  /** Per level key, what the reader unfolded there. */
  let unfolded = $state.raw(new Map<string, ReadonlySet<string>>());
  let host = $state<HTMLDivElement>();
  let retry = $state(0);
  /** Whether the whole level is in view (after a fit); the minimap shows once the reader zooms or pans away. */
  let fitted = $state(true);
  const FAR_BELOW = 0.72;
  const viewport = useViewport();
  /** Zoomed out far enough that small text is unreadable: cards show fewer, larger words. */
  const far = $derived(viewport.current.zoom < FAR_BELOW);
  /** Further out still: names only. */
  const farther = $derived(viewport.current.zoom < 0.45);

  /** The deepest breadcrumb step that is not a symbol: the level to show. */
  const scopeIndex = $derived.by(() => {
    for (let i = ws.trail.length - 1; i >= 0; i--) if (ws.trail[i]!.level !== "symbol") return i;
    return -1;
  });
  /** Whether the breadcrumb is resolved for the selection (it is cut to the root while it loads). */
  const settled = $derived(ws.selection === null || ws.trail.at(-1)?.node === ws.selection);
  const pathKey = $derived(
    ws.trail
      .slice(0, scopeIndex + 1)
      .map((c) => c.id)
      .join("\u0000"),
  );

  $effect(() => {
    ui.selection = ws.selection;
  });

  let seq = 0;
  $effect(() => {
    void [pathKey, ws.granularity, ws.hidden, unfolded, retry];
    const ready = settled;
    untrack(() => {
      // While the breadcrumb of a new selection loads, keep the level on screen.
      if (!ready && level !== null) return;
      void load([...ws.trail], scopeIndex);
    });
  });

  function expandedFor(key: string | undefined): ReadonlySet<string> {
    return (key !== undefined && unfolded.get(key)) || new Set();
  }

  async function load(trail: Crumb[], index: number) {
    const my = ++seq;
    loading = true;
    error = null;
    try {
      let i = index;
      const opts = () => ({ granularity: ws.granularity, hidden: ws.hidden, expanded: expandedFor(trail[i]?.id ?? trail[0]?.id) });
      let src = await data.level(trail[i] ?? null, opts());
      // A step with nothing inside (a file with no symbols) shows the level it sits in.
      while (src.items.length === 0 && i > 0) {
        i--;
        src = await data.level(trail[i]!, opts());
      }
      if (my !== seq) return;
      const lv = foldLevel(src, { expanded: expandedFor(src.key), hidden: ws.hidden });
      const result = await runLayout(layoutInput(lv));
      if (my !== seq) return;
      const changed = level?.key !== lv.key;
      level = lv;
      placed = result;
      // Before the breadcrumb is known (a selection still resolving, or one outside the
      // hierarchy) the top is on screen: its step is the root, whose id is the level's key.
      shownTrail = i >= 0 ? trail.slice(0, i + 1) : [{ id: src.key, level: src.system ? "system" : "repo", label: src.title, node: null }];
      ui.near = neighbours([...lv.edges, ...lv.blocks.flatMap((b) => b.innerEdges)]);
      ui.hover = null;
      await fit(changed);
    } catch (e) {
      if (my === seq) error = e instanceof Error ? e.message : String(e);
    } finally {
      if (my === seq) loading = false;
    }
  }

  function layoutInput(lv: Level): LayoutInput {
    const w = host?.clientWidth || 1200;
    const h = host?.clientHeight || 750;
    return {
      aspect: w / h,
      boxes: lv.blocks.map((b) => ({
        id: b.card.id,
        width: CARD.width,
        height: CARD.height,
        inner: b.inner.length
          ? {
              boxes: b.inner.map((c) => ({ id: c.id, width: CHIP.width, height: CHIP.height })),
              edges: b.innerEdges,
            }
          : undefined,
      })),
      edges: lv.edges,
    };
  }

  /** The sides an edge leaves and enters by: the ones that face each other. */
  function sides(a: Placed | undefined, b: Placed | undefined): { sourceHandle: string; targetHandle: string } {
    if (!a || !b) return { sourceHandle: "s-r", targetHandle: "t-l" };
    const dx = b.x + b.width / 2 - (a.x + a.width / 2);
    const dy = b.y + b.height / 2 - (a.y + a.height / 2);
    // Horizontal unless the cards are clearly stacked; cards are wider than tall.
    const across = Math.abs(dx) - (a.width + b.width) / 2;
    const down = Math.abs(dy) - (a.height + b.height) / 2;
    if (across > 0 && across >= down) return dx > 0 ? { sourceHandle: "s-r", targetHandle: "t-l" } : { sourceHandle: "s-l", targetHandle: "t-r" };
    if (down > 0) return dy > 0 ? { sourceHandle: "s-b", targetHandle: "t-t" } : { sourceHandle: "s-t", targetHandle: "t-b" };
    return dx >= 0 ? { sourceHandle: "s-r", targetHandle: "t-l" } : { sourceHandle: "s-l", targetHandle: "t-r" };
  }

  function edgeWidth(count: number): number {
    return Math.min(4, 1.25 + Math.log2(count) * 0.55);
  }

  /** The xyflow nodes and edges for the level on screen, with the overlays' marks. */
  function build() {
    const lv = level;
    const res = placed;
    if (!lv || !res) {
      nodes = [];
      edges = [];
      return;
    }
    const ns: Node[] = [];
    const es: Edge[] = [];
    const total = lv.edges.length + lv.blocks.reduce((n, b) => n + b.innerEdges.length, 0);
    const edge = (e: CanvasEdge): Edge => ({
      id: e.id,
      source: e.source,
      target: e.target,
      ...sides(res.placed[e.source], res.placed[e.target]),
      type: "link",
      // Under the cards (a container's cards included), so an edge never hides a name.
      zIndex: 0,
      selectable: false,
      focusable: false,
      data: { edge: e, mark: canvasHooks.edgeMark(e), label: ws.persona !== "overview" && total <= (ws.persona === "deep" ? DEEP_LABELS_UP_TO : LABELS_UP_TO), full: ws.persona === "deep", width: edgeWidth(e.count) },
    });
    const card = (c: Card, container: Block | null): Node => {
      const p = res.placed[c.id]!;
      return {
        id: c.id,
        type: "card",
        position: { x: p.x, y: p.y },
        width: p.width,
        height: p.height,
        ...(container ? { parentId: container.card.id, extent: "parent" as const } : {}),
        draggable: false,
        selectable: false,
        focusable: false,
        class: isMore(c) ? "is-more" : undefined,
        data: { card: c, container: container?.card ?? null, mark: isMore(c) ? null : canvasHooks.cardMark(c) },
      };
    };
    for (const b of lv.blocks) {
      if (!b.inner.length) {
        ns.push(card(b.card, null));
        continue;
      }
      const p = res.placed[b.card.id]!;
      ns.push({
        id: b.card.id,
        type: "group",
        position: { x: p.x, y: p.y },
        width: p.width,
        height: p.height,
        draggable: false,
        selectable: false,
        focusable: false,
        data: { block: b, mark: canvasHooks.cardMark(b.card) },
      });
      for (const c of b.inner) ns.push(card(c, b));
      for (const e of b.innerEdges) es.push(edge(e));
    }
    for (const e of lv.edges) es.push(edge(e));
    nodes = ns;
    edges = es;
  }

  // The level, its layout or an overlay changed: redraw. Reading the marks in
  // build() tracks the overlays' own state too, so the layout is kept.
  $effect(() => {
    void canvasHooks.overlays;
    build();
  });

  async function fit(instant: boolean, only?: readonly string[]) {
    await tick();
    await new Promise((r) => requestAnimationFrame(() => r(null)));
    const cards = only ?? [...ui.focused];
    const focus = cards.length ? cards.map((id) => ({ id })) : undefined;
    // Room for the level header above and the controls and minimap below,
    // and for a floating panel (the Path tool) on the right.
    await flow.fitView({
      padding: { top: "64px", bottom: "56px", left: "32px", right: `${32 + canvasHooks.inset}px` },
      maxZoom: 1,
      minZoom: 0.15,
      duration: instant ? 0 : 220,
      nodes: focus,
    });
    // Fitted to a few focused cards, the rest of the level is off screen: keep the minimap.
    fitted = !focus;
  }

  /** Every card on screen, containers included. */
  function cardsOf(lv: Level): Card[] {
    return lv.blocks.flatMap((b) => [b.card, ...b.inner]);
  }

  /** The ids of the cards on screen that stand for `ids` (card ids or node ids). */
  function cardsFor(lv: Level | null, ids: readonly string[]): string[] {
    const want = new Set(ids);
    return (lv ? cardsOf(lv) : []).filter((c) => want.has(c.id) || (c.node !== null && want.has(c.node))).map((c) => c.id);
  }

  // A tour step asked to focus some cards: ring them and fit the view to them.
  $effect(() => {
    const f = canvasHooks.focus;
    const lv = level;
    untrack(() => {
      ui.focused = new Set(cardsFor(lv, f?.ids ?? []));
      if (f && ui.focused.size) void fit(false);
    });
  });

  // A tool asked to show some cards (the Path tool's route): fit to them once,
  // with no ring; a level that comes later fits as usual.
  // A canvas drawn again (a live refresh) does not take up a route asked of the one before.
  let fittedSeq = untrack(() => canvasHooks.fitTo?.seq ?? 0);
  $effect(() => {
    const f = canvasHooks.fitTo;
    const lv = level;
    untrack(() => {
      // Asked once, on the level on screen: a level opened later fits as usual,
      // even when the route has cards there.
      if (!f || f.seq === fittedSeq || !lv) return;
      fittedSeq = f.seq;
      const cards = cardsFor(lv, f.ids);
      if (cards.length) void fit(false, cards);
    });
  });

  /** Open a card: unfold a `+N more`, else go down into it (a leaf is selected). */
  function open(card: Card, container: Card | null) {
    // A tool (the Path tool) may take the click.
    if (canvasHooks.picker?.(card)) return;
    if (isMore(card)) {
      const key = level?.key;
      if (!key) return;
      const owner = container?.id ?? key;
      unfolded = new Map([...unfolded, [key, new Set([...expandedFor(key), owner])]]);
      return;
    }
    // From the level on screen: put the breadcrumb back to it first (a selected
    // symbol below it, or a selection still loading, may have moved it on).
    if (shownTrail.length === 0 || !goTo(shownTrail)) return;
    // Name the level being left in the fragment, so Back returns to it.
    const here = shownTrail.at(-1);
    if (here && !hasPlace(location.hash)) history.replaceState(history.state, "", crumbHash(here));
    if (container) ws.drill(crumbOf(container));
    ws.drill(crumbOf(card));
    const href = crumbHash(card);
    if (location.hash !== href) location.hash = href;
  }

  /** Whether a fragment already says where the reader is: a selection or a level. */
  function hasPlace(hash: string): boolean {
    return !!parseLocation(hash).node || levelIn(hash) !== null;
  }

  /** Move the breadcrumb to `to` by the workspace's own steps: back to the shared part, then down. */
  function goTo(to: readonly Crumb[]): boolean {
    let common = 0;
    while (common < to.length && common < ws.trail.length && ws.trail[common]!.id === to[common]!.id) common++;
    if (common === 0 && ws.trail.length > 0) return false;
    if (common > 0) ws.jump(common - 1);
    for (const c of to.slice(common)) ws.drill(c);
    return true;
  }

  // A fragment that names a level (`#/explore?in=`: Back, Forward, reload, a breadcrumb
  // link) opens it; the breadcrumb to it is rebuilt from the graph when it is not on screen.
  let placeSeq = 0;
  async function followHash() {
    const id = levelIn(location.hash);
    if (id === null) return;
    const my = ++placeSeq;
    const at = ws.trail.findIndex((c) => c.id === id);
    if (at >= 0) {
      const crumb = ws.trail[at]!;
      if (at < ws.trail.length - 1 || ws.selection === crumb.node) ws.jump(at);
      // The step is the last one but the selection is something else (a node outside
      // the hierarchy, on a root-only breadcrumb): select the step itself.
      else if (at === 0) ws.select(null);
      else {
        ws.jump(at - 1);
        ws.drill(crumb);
      }
      return;
    }
    try {
      const trail = await data.trailTo(id);
      if (trail && my === placeSeq && levelIn(location.hash) === id) goTo(trail);
    } catch {
      // An id the graph does not know: stay where the reader is.
    }
  }

  $effect(() => {
    untrack(() => void followHash());
    const on = () => void followHash();
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  });

  function crumbOf(c: Card): Crumb {
    return { id: c.id, level: c.level, label: c.label, node: c.node };
  }

  function fold() {
    const key = level?.key;
    if (!key) return;
    unfolded = new Map([...unfolded].filter(([k]) => k !== key));
  }

  const unfoldedHere = $derived(level ? (unfolded.get(level.key)?.size ?? 0) > 0 : false);
  const minimapClass = (n: Node) => (n.type === "group" ? "mm-group" : n.class === "is-more" ? "mm-more" : "mm-card");
</script>

<div class="canvas" class:far class:farther bind:this={host} data-testid="card-canvas" data-level={level?.key} aria-busy={loading}>
  {#if loading}<div class="progress" aria-hidden="true"></div>{/if}
  <SvelteFlow
    bind:nodes
    bind:edges
    {nodeTypes}
    {edgeTypes}
    nodesDraggable={false}
    nodesConnectable={false}
    elementsSelectable={false}
    nodesFocusable={false}
    edgesFocusable={false}
    minZoom={0.08}
    maxZoom={2}
    zoomOnDoubleClick={false}
    proOptions={{ hideAttribution: true }}
    onpaneclick={() => (ui.hover = null)}
    onmove={(e) => {
      // Moves the reader makes (not a fit) bring the minimap.
      if (e) fitted = false;
    }}
    ariaLabelConfig={{ "node.a11yDescription.default": "Cards of the codebase. Tab to a card, Enter to open it." }}
  >
    <Background variant={BackgroundVariant.Dots} gap={22} size={1.2} />
    <svg class="defs" aria-hidden="true">
      <defs>
        <marker id="cairn-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" orient="auto-start-reverse">
          <path d="M0 1L9 5L0 9z" class="arrow" />
        </marker>
        <marker id="cairn-arrow-lit" viewBox="0 0 10 10" refX="9" refY="5" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" orient="auto-start-reverse">
          <path d="M0 1L9 5L0 9z" class="arrow lit" />
        </marker>
        <marker id="cairn-arrow-warn" viewBox="0 0 10 10" refX="9" refY="5" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" orient="auto-start-reverse">
          <path d="M0 1L9 5L0 9z" class="arrow warn" />
        </marker>
      </defs>
    </svg>
    {#if level}
      <Panel position="top-left">
        <div class="head" data-testid="canvas-level">
          <span class="title">{level.title}</span>
          <span class="meta">
            {level.total.toLocaleString("en")} {level.total === 1 ? level.noun.replace(/s$/, "") : level.noun}{#if level.folded}&nbsp;· {level.cards} cards shown{/if}
          </span>
          {#if unfoldedHere}
            <button type="button" class="fold" onclick={fold}>Fold to {MAX_CARDS} cards</button>
          {/if}
        </div>
      </Panel>
      <Panel position="top-right">
        <ul class="legend" aria-label="Edge confidence">
          <li><svg viewBox="0 0 28 6" aria-hidden="true"><path d="M1 3H27" class="sample extracted" /></svg>extracted</li>
          <li><svg viewBox="0 0 28 6" aria-hidden="true"><path d="M1 3H27" class="sample inferred" /></svg>inferred</li>
          <li><svg viewBox="0 0 28 6" aria-hidden="true"><path d="M1 3H27" class="sample ambiguous" /></svg>ambiguous</li>
        </ul>
      </Panel>
    {/if}
    <ZoomControls onfit={() => void fit(false)} onzoom={() => (fitted = false)} />
    {#if !fitted}
      <MiniMap position="bottom-right" pannable zoomable nodeClass={minimapClass} nodeBorderRadius={6} ariaLabel="Minimap" width={180} height={120} />
    {/if}
  </SvelteFlow>
  {#if error}
    <div class="notice" role="alert">
      <p>The canvas could not load this level: {error}</p>
      <button type="button" onclick={() => retry++}>Try again</button>
    </div>
  {:else if level && level.total === 0 && !loading}
    <div class="notice">
      <p>Nothing to show here{ws.hidden.length ? ": every item is in a hidden category" : ""}.</p>
    </div>
  {/if}
</div>

<style>
  .canvas {
    position: relative;
    height: 100%;
    min-height: 0;
    background: var(--bg);
  }
  .canvas :global(.svelte-flow) {
    --xy-background-color: var(--bg);
    --xy-background-pattern-dots-color: var(--border);
    --xy-edge-label-background-color: var(--surface-2);
    --xy-edge-label-color: var(--muted);
    --xy-minimap-background-color: var(--surface);
    --xy-minimap-mask-background-color: rgb(0 0 0 / 0.35);
    --xy-minimap-mask-stroke-color: var(--accent-line);
    --xy-minimap-mask-stroke-width: 2;
    --xy-node-border-radius: var(--radius);
    font-family: var(--font);
  }
  :global(:root[data-theme="light"]) .canvas :global(.svelte-flow) {
    --xy-minimap-mask-background-color: rgb(20 26 33 / 0.12);
  }
  .canvas :global(.svelte-flow__node) {
    background: transparent;
    border: 0;
    padding: 0;
    box-shadow: none;
    border-radius: var(--radius);
  }
  .canvas :global(.svelte-flow__node-group) {
    border-radius: var(--radius-lg);
  }
  .canvas :global(.cairn-handle) {
    opacity: 0;
    width: 1px;
    height: 1px;
    min-width: 0;
    min-height: 0;
    border: 0;
    pointer-events: none;
  }
  .canvas :global(.svelte-flow__minimap) {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .canvas :global(.svelte-flow__minimap-node.mm-card) { fill: var(--border-strong); }
  .canvas :global(.svelte-flow__minimap-node.mm-more) { fill: var(--surface-3); }
  .canvas :global(.svelte-flow__minimap-node.mm-group) { fill: var(--surface-2); stroke: var(--border-strong); stroke-width: 4; }

  /* Edges: width by count, dash by confidence; amber for the weakest. */
  .canvas :global(.cairn-edge) {
    stroke: var(--faint);
    stroke-opacity: 0.7;
    transition: stroke-opacity 160ms var(--ease), stroke 120ms var(--ease);
  }
  /* A link between two repositories: the accent, with the confidence dash kept. */
  .canvas :global(.cairn-edge.crossing) { stroke: var(--accent); stroke-opacity: 0.85; }
  .canvas :global(.cairn-edge.inferred) { stroke-dasharray: 7 5; }
  .canvas :global(.cairn-edge.ambiguous) { stroke-dasharray: 2 5; stroke-linecap: round; stroke: var(--warn); }
  .canvas :global(.cairn-edge.lit) { stroke: var(--accent); stroke-opacity: 1; }
  .canvas :global(.cairn-edge.dim) { stroke-opacity: 0.12; }
  .canvas :global(.cairn-edge.tone-accent) { stroke: var(--accent); stroke-opacity: 1; }
  .canvas :global(.cairn-edge.tone-warn) { stroke: var(--warn); stroke-opacity: 1; }
  .canvas :global(.cairn-edge.tone-danger) { stroke: var(--danger); stroke-opacity: 1; }
  .canvas :global(.arrow) { fill: var(--faint); }
  .canvas :global(.arrow.lit) { fill: var(--accent); }
  .canvas :global(.arrow.warn) { fill: var(--warn); }
  .canvas :global(.cairn-edge-label) {
    font-size: 0.6875rem;
    font-family: var(--font);
    color: var(--muted);
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 1px 8px;
    white-space: nowrap;
    /* xyflow sets pointer-events inline; a label (above the cards when lit) must never take a card's click. */
    pointer-events: none !important;
  }
  /* A lit label sits above the cards (its inline z-index is the edge's, under them). */
  .canvas :global(.cairn-edge-label.lit) { color: var(--accent); border-color: var(--accent-line); z-index: 1000 !important; }
  .canvas :global(.cairn-edge-label.crossing) { color: var(--accent); }
  .canvas :global(.cairn-edge-label.ambiguous) { color: var(--warn); }
  .canvas :global(.cairn-edge-label.dim) { opacity: 0.2; }
  .defs {
    position: absolute;
    width: 0;
    height: 0;
  }

  .head {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
    padding: 6px 12px;
    background: color-mix(in srgb, var(--surface) 88%, transparent);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    backdrop-filter: blur(6px);
  }
  .title {
    font-weight: 600;
    font-size: var(--text-md);
  }
  .meta {
    font-size: var(--text-xs);
    color: var(--muted);
  }
  .fold {
    all: unset;
    font-size: var(--text-xs);
    color: var(--accent);
    cursor: pointer;
  }
  .fold:focus-visible {
    box-shadow: var(--focus-ring);
    border-radius: 4px;
  }
  .legend {
    display: flex;
    gap: var(--space-3);
    margin: 0;
    padding: 6px 12px;
    list-style: none;
    font-size: 0.6875rem;
    color: var(--muted);
    background: color-mix(in srgb, var(--surface) 88%, transparent);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .legend li {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .legend svg {
    width: 28px;
    height: 6px;
  }
  .sample {
    stroke: var(--faint);
    stroke-width: 1.6;
  }
  .sample.inferred { stroke-dasharray: 5 3; }
  .sample.ambiguous { stroke: var(--warn); stroke-dasharray: 1.5 3; stroke-linecap: round; }

  .progress {
    position: absolute;
    inset: 0 0 auto 0;
    height: 2px;
    z-index: 10;
    background: linear-gradient(90deg, transparent, var(--accent), transparent);
    background-size: 40% 100%;
    background-repeat: no-repeat;
    animation: slide 1s var(--ease) infinite;
  }
  @keyframes slide {
    from { background-position: -40% 0; }
    to { background-position: 140% 0; }
  }
  @media (prefers-reduced-motion: reduce) {
    .progress { animation: none; background: var(--accent-line); }
  }
  .notice {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: var(--space-3);
    color: var(--muted);
    pointer-events: none;
  }
  .notice button {
    pointer-events: auto;
  }
</style>
