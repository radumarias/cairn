<script lang="ts">
  // The Path tool on the card canvas: pick two things (click cards or search),
  // and the route between them is drawn on the canvas with its weakest hop marked.
  import { onMount } from "svelte";
  import { Splitter, sizes } from "../../lib/split";
  import { addCanvasOverlay, fitCanvas, setCanvasInset, setCanvasPicker } from "../canvas/hooks.svelte";
  import type { Workspace } from "../../lib/workspace";
  import EndPicker from "./EndPicker.svelte";
  import { pathTool as path } from "./path.svelte";
  import { cardMark, edgeMark, hopLines } from "./marks";

  let { workspace: ws }: { workspace: Workspace } = $props();

  onMount(() => {
    const stop = [
      setCanvasPicker((card) => path.pick(card)),
      addCanvasOverlay({
        id: "path",
        card: (card) => {
          const r = path.route;
          if (r) return cardMark(r, card);
          // Only the start so far: say where it is.
          return path.from && card.node === path.from.id ? { tone: "accent", badge: "from" } : null;
        },
        edge: (edge) => (path.route ? edgeMark(path.route, edge) : null),
      }),
    ];
    return () => stop.forEach((f) => f());
  });

  // The route list can step aside to leave the canvas in view.
  let listed = $state(true);

  // The panel floats over the canvas's right side: keep the route clear of it.
  let width = $state(0);
  $effect(() => setCanvasInset(width ? width + 16 : 0));
  // A new route: fit the view to the cards on it that this level shows.
  $effect(() => {
    const r = path.route;
    fitCanvas(r ? r.places.flatMap((p) => [...p]) : null);
    return () => fitCanvas(null);
  });
  const lines = $derived(path.trace ? hopLines(path.trace) : []);
  const word = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
</script>

<aside class="path" aria-label="Path tool" data-testid="path-panel" bind:clientWidth={width} style:width="min({sizes.pathTool.value}px, calc(100% - 2rem))">
  <!-- Beside what scrolls, so that the handle stays at the panel's edge. -->
  <Splitter size={sizes.pathTool} label="Resize the path tool" floating />
  <div class="scroll">
  <header>
    <h2>Path</h2>
    <div class="switch" role="group" aria-label="Direction">
      <button type="button" aria-pressed={path.directed} onclick={() => path.setDirected(true)} title="Follow links in their direction only">Directed</button>
      <button type="button" aria-pressed={!path.directed} onclick={() => path.setDirected(false)} title="Follow links either way">Undirected</button>
    </div>
    <button type="button" class="icon" aria-label="Close the path tool" onclick={() => { ws.setTool("select"); }}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" /></svg>
    </button>
  </header>

  <EndPicker label="From" end={path.from} next={path.next === "from"} onpick={(e) => path.setEnd("from", e)} onclear={() => path.setEnd("from", null)} />
  <EndPicker label="To" end={path.to} next={path.next === "to"} onpick={(e) => path.setEnd("to", e)} onclear={() => path.setEnd("to", null)} />

  {#if path.hint}<p class="note" role="status">{path.hint}</p>{/if}

  {#if path.error}
    <p class="error note" role="alert">Could not trace: {path.error}</p>
  {:else if path.loading}
    <p class="note" role="status">Tracing</p>
  {:else if path.trace && path.trace.nodes.length === 0}
    <p class="note" role="status">
      No path connects these two{path.directed ? " following the direction of links." : "."}
      {#if path.directed}<button type="button" class="link" onclick={() => path.setDirected(false)}>Try undirected</button>{/if}
    </p>
  {:else if path.trace}
    <p class="summary" role="status" data-testid="path-summary">
      <span>
        {word(path.trace.edges.length, "hop")}
        {#if path.trace.weakest !== null}<span class="amber">· weakest is hop {path.trace.weakest + 1}</span>{/if}
      </span>
      <button type="button" class="link" aria-expanded={listed} onclick={() => (listed = !listed)}>{listed ? "Hide hops" : "Show hops"}</button>
    </p>
    <ol class="hops" aria-label="Route" hidden={!listed}>
      {#each lines as h (h.index)}
        <li class:weakest={h.weakest} data-testid="path-hop">
          <span class="step">{h.index + 1}</span>
          <div class="body">
            <div class="names"><span>{h.from.label}</span> <span class="arrow" aria-hidden="true">{h.forward ? "→" : "←"}</span> <span>{h.to.label}</span></div>
            <div class="meta">
              <span class="rel">{h.edge.relation}</span>
              <span class="conf" data-confidence={h.edge.confidence}>{h.edge.confidence.toLowerCase()}{h.edge.score !== null ? ` ${h.edge.score.toFixed(2)}` : ""}</span>
              {#if h.weakest}<strong class="flag">weakest hop</strong>{/if}
              {#if !h.forward}<span class="back">followed backwards</span>{/if}
            </div>
          </div>
        </li>
      {/each}
    </ol>
  {:else if !path.hint}
    <p class="note">Click a card for the start, then another for the end. Containers open when clicked; pick a file or symbol inside.</p>
  {/if}

  {#if path.from || path.to}
    <footer>
      <button type="button" class="ghost" disabled={!path.from || !path.to} onclick={() => path.swap()}>Swap ends</button>
      <button type="button" class="ghost" onclick={() => path.clear()}>Clear</button>
    </footer>
  {/if}
  </div>
</aside>

<style>
  .path {
    position: absolute;
    z-index: 5;
    top: 3.6rem;
    right: var(--space-4);
    max-height: calc(100% - 13.5rem);
    display: flex;
    flex-direction: column;
    background: color-mix(in srgb, var(--surface) 94%, transparent);
    backdrop-filter: blur(8px);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
  }
  .scroll {
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: inherit;
  }
  header { display: flex; align-items: center; gap: var(--space-2); margin-bottom: var(--space-1); }
  h2 { margin: 0; font-size: var(--text-lg); flex: 1; }
  .switch { display: inline-flex; padding: 2px; gap: 2px; background: var(--bg); border: 1px solid var(--border); border-radius: var(--radius); }
  .switch button { padding: 0.15rem 0.6rem; font-size: var(--text-sm); border-color: transparent; background: transparent; color: var(--muted); }
  .switch button[aria-pressed="true"] { background: var(--surface-3); color: var(--accent); }
  .icon { width: 1.8rem; height: 1.8rem; }
  .note { margin: 0; font-size: var(--text-sm); color: var(--muted); }
  .link { background: none; border: 0; padding: 0; color: var(--accent); text-decoration: underline; font-size: inherit; }
  .summary { display: flex; justify-content: space-between; align-items: baseline; margin: var(--space-1) 0 0; font-size: var(--text-sm); color: var(--muted); font-weight: 600; }
  .amber { color: var(--warn); }
  .hops[hidden] { display: none; }
  .hops { list-style: none; margin: 0; padding: 0; display: grid; gap: var(--space-2); }
  .hops li {
    display: flex;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .hops li.weakest { border-color: var(--warn); background: var(--warn-soft); }
  .step {
    flex: none;
    width: 1.4rem;
    height: 1.4rem;
    border-radius: 50%;
    background: var(--accent-soft);
    color: var(--accent);
    font-size: var(--text-xs);
    font-weight: 650;
    display: grid;
    place-items: center;
  }
  li.weakest .step { background: var(--warn-soft); color: var(--warn); outline: 1px solid var(--warn); }
  .body { min-width: 0; display: grid; gap: 2px; }
  .names { font-family: var(--mono); font-size: var(--text-sm); overflow-wrap: anywhere; }
  .arrow { color: var(--faint); }
  .meta { display: flex; flex-wrap: wrap; gap: 0.2rem 0.6rem; font-size: var(--text-xs); color: var(--muted); }
  .rel { font-family: var(--mono); color: var(--text); }
  .conf[data-confidence="INFERRED"], .conf[data-confidence="AMBIGUOUS"] { color: var(--warn); }
  .flag { color: var(--warn); }
  footer { display: flex; justify-content: flex-end; gap: var(--space-2); }
  footer button { font-size: var(--text-sm); color: var(--muted); }
</style>
