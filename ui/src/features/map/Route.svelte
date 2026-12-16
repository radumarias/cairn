<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { Splitter, sizes } from "../../lib/split";
  import { isSystem } from "../../lib/workspace/repos";
  import { MapData, httpApi, type Crumb, type MapApi } from "./data";
  import { LEVELS, relationCounts, type Frame, type MapItem } from "./model";
  import { overlays as registeredOverlays } from "./overlay-registry";
  import { sigmaRenderer, type MapRenderer, type RendererFactory, type ScreenPoint } from "./renderer";
  import { styleFrame, type Overlay } from "./style";
  import { mapHash, parseMapHash, type MapLocation } from "./url";

  interface Props {
    api?: MapApi;
    renderer?: RendererFactory;
    overlays?: Overlay[];
  }
  let { api = httpApi, renderer = sigmaRenderer, overlays = registeredOverlays }: Props = $props();

  // svelte-ignore state_referenced_locally
  const data = new MapData(api);

  let frame = $state<Frame | null>(null);
  let trail = $state<Crumb[]>([]);
  let selected = $state<string | null>(null);
  let error = $state<string | null>(null);
  let drawError = $state<string | null>(null);
  let straightened = $state(false);
  let active = $state<string[]>([]);
  /** The summary lists repositories: overlays that only make sense there are offered. */
  let system = $state(false);
  let hover = $state<{ kind: "node" | "edge"; key: string; at: ScreenPoint } | null>(null);
  let container: HTMLDivElement;

  let view: MapRenderer | null = null;
  let viewReady: Promise<MapRenderer | null> = Promise.resolve(null);
  let seq = 0;
  let destroyed = false;
  /** For each overlay, the frame its `prepare` last ran for; styling uses only overlays prepared for the frame. */
  const prepared: Record<string, string> = {};
  const frameKey = (f: Frame) => f.id ?? "";
  /** The last fragment the map wrote itself, so its own writes are not applied twice. */
  let written = "";

  const selectedItem = $derived(frame?.items.find((i) => i.key === selected) ?? null);
  const activeOverlays = $derived(overlays.filter((o) => active.includes(o.id) && (system || !o.systemOnly)));
  const optionId = (i: number) => `map-item-${i}`;
  const selectedIndex = $derived(frame && selected ? frame.items.findIndex((i) => i.key === selected) : -1);

  function styled(f: Frame) {
    const ready = activeOverlays.filter((o) => prepared[o.id] === frameKey(f));
    const s = styleFrame(f, { selected, overlays: ready, areaColor: (a) => data.colorOf(a) });
    straightened = s.straightened;
    return s;
  }

  /**
   * Run `prepare` of every active overlay not yet prepared for `f`, until none
   * is left. An overlay that fails is turned off; its error is returned.
   */
  async function prepareFor(f: Frame): Promise<string | null> {
    let failed: string | null = null;
    for (;;) {
      const todo = activeOverlays.filter((o) => prepared[o.id] !== frameKey(f));
      if (todo.length === 0) return failed;
      await Promise.all(
        todo.map(async (o) => {
          try {
            await o.prepare?.(f);
            prepared[o.id] = frameKey(f);
          } catch (e) {
            active = active.filter((id) => id !== o.id);
            failed = `${o.label} is off: ${message(e)}`;
          }
        }),
      );
    }
  }

  function message(e: unknown) {
    return e instanceof Error ? e.message : String(e);
  }

  function locationOf(frameId: string | null, item: MapItem | null): MapLocation {
    return { frame: frameId, node: item?.node ?? null, item: item && !item.node ? item.key : null };
  }

  /** Write the fragment. A push makes a history entry (opening and closing frames); selection replaces it. */
  function write(loc: MapLocation, push: boolean) {
    const h = mapHash(loc);
    if (h === location.hash) return;
    written = h;
    if (push) history.pushState(null, "", h);
    else history.replaceState(null, "", h);
    // Let other listeners (the shell, the node panel) see the new fragment.
    window.dispatchEvent(new HashChangeEvent("hashchange"));
  }

  /** Show a location. `push` records it in history once it has loaded (opening and closing frames). */
  async function apply(loc: MapLocation, push = false) {
    const my = ++seq;
    try {
      let frameId = loc.frame;
      let key = loc.item;
      if (loc.node && !loc.frame) ({ frame: frameId, key } = await data.locate(loc.node));
      else if (loc.item && !loc.frame) frameId = await data.parentOf(loc.item);
      const next = await data.frame(frameId);
      system = isSystem(await data.repo());
      if (loc.node && loc.frame) key = next.items.find((i) => i.node === loc.node)?.key ?? null;
      const crumbs = await data.trail(frameId);
      const overlayError = await prepareFor(next);
      if (my !== seq) return;

      const prev = frame;
      let transition: "in" | "out" | "none" = "none";
      let focus: string | null = null;
      if (prev && prev.id !== next.id) {
        if (prev.items.some((i) => i.key === next.id)) [transition, focus] = ["in", next.id];
        else if (next.items.some((i) => i.key === prev.id)) [transition, focus] = ["out", prev.id];
      }
      const sameFrame = prev !== null && prev.id === next.id;
      error = overlayError;
      if (!sameFrame) hover = null;
      frame = next;
      trail = crumbs;
      selected = key && next.items.some((i) => i.key === key) ? key : null;
      write(locationOf(frameId, selectedItem), push);
      const r = await viewReady;
      if (!r || my !== seq) return;
      // A link into the frame on screen keeps the camera where the reader left it.
      if (sameFrame) r.restyle(styled(next));
      else await r.show(styled(next), transition, focus, next.id !== null);
      if (selected && my === seq) r.reveal(selected);
    } catch (e) {
      if (my !== seq) return;
      error = message(e);
      // A link or Back already changed the URL: put it back on the frame still on screen.
      if (frame) write(locationOf(frame.id, selectedItem), false);
    }
  }

  function navigate(loc: MapLocation) {
    void apply(loc, true);
  }

  function restyle() {
    if (frame) view?.restyle(styled(frame));
  }

  function select(key: string | null) {
    if (!frame) return;
    selected = key;
    write(locationOf(frame.id, selectedItem), false);
    restyle();
    if (key) {
      view?.reveal(key);
      document.getElementById(optionId(frame.items.findIndex((i) => i.key === key)))?.scrollIntoView?.({ block: "nearest" });
    }
  }

  function open(key: string) {
    const item = frame?.items.find((i) => i.key === key);
    if (item?.openable) navigate({ frame: key, node: null, item: null });
  }

  async function up() {
    if (!frame || frame.id === null) return;
    const from = frame.id;
    try {
      const [parent, node] = await Promise.all([data.parentOf(from), data.nodeOf(from)]);
      if (!destroyed && frame?.id === from) navigate({ frame: parent, node, item: node ? null : from });
    } catch (e) {
      error = message(e);
    }
  }

  function onKey(e: KeyboardEvent) {
    if (!frame || e.altKey || e.ctrlKey || e.metaKey) return;
    const items = frame.items;
    const n = items.length;
    const i = selectedIndex;
    const to = (j: number) => n > 0 && select(items[(j + n) % n]!.key);
    switch (e.key) {
      case "ArrowDown":
      case "ArrowRight":
        to(i < 0 ? 0 : i + 1);
        break;
      case "ArrowUp":
      case "ArrowLeft":
        to(i < 0 ? n - 1 : i - 1);
        break;
      case "Home":
        to(0);
        break;
      case "End":
        to(n - 1);
        break;
      case "Enter":
      case "+":
      case "=":
        if (selected) open(selected);
        break;
      case "Escape":
      case "Backspace":
      case "-":
        // At the top there is nothing to go up to: leave the key to the workspace.
        if (frame.id === null) return;
        void up();
        break;
      default:
        return;
    }
    e.preventDefault();
  }

  async function toggleOverlay(o: Overlay) {
    const on = !active.includes(o.id);
    active = on ? [...active, o.id] : active.filter((id) => id !== o.id);
    if (on && frame) error = await prepareFor(frame);
    restyle();
  }

  function onHashChange() {
    if (location.hash === written) return;
    written = location.hash;
    if (!location.hash.startsWith("#/map")) return;
    void apply(parseMapHash(location.hash));
  }

  onMount(() => {
    viewReady = (async () => {
      try {
        const v = await renderer(container, {
          select: (key) => !destroyed && select(key),
          open: (key) => !destroyed && open(key),
          up: () => !destroyed && void up(),
          hoverNode: (key, at) => (hover = key && at ? { kind: "node", key, at } : null),
          hoverEdge: (key, at) => (hover = key && at ? { kind: "edge", key, at } : null),
        });
        // The view went away while Sigma was loading.
        if (destroyed) {
          v.destroy();
          return null;
        }
        view = v;
        return v;
      } catch (e) {
        drawError = message(e);
        return null;
      }
    })();
    written = location.hash;
    void apply(parseMapHash(location.hash));
  });

  onDestroy(() => {
    destroyed = true;
    seq++;
    view?.destroy();
  });

  const hoveredItem = $derived(hover?.kind === "node" ? (frame?.items.find((i) => i.key === hover!.key) ?? null) : null);
  const hoveredEdge = $derived(hover?.kind === "edge" ? (frame?.edges.find((e) => e.key === hover!.key) ?? null) : null);
  const labelOf = (key: string) => frame?.items.find((i) => i.key === key)?.label ?? key;
</script>

<svelte:window onhashchange={onHashChange} onpopstate={onHashChange} />

<section class="map">
  <div class="bar">
    <h2>Map</h2>
    <nav aria-label="Map levels" class="crumbs">
      {#each trail as c, i (c.id ?? "")}
        {#if i > 0}<span aria-hidden="true">/</span>{/if}
        {#if i === trail.length - 1}
          <span aria-current="location">{c.label}</span>
        {:else}
          <button type="button" class="link" onclick={() => navigate({ frame: c.id, node: null, item: null })}>{c.label}</button>
        {/if}
      {/each}
    </nav>
    {#if frame}
      <span class="level" data-testid="map-level">Level {frame.level + 1} of 4: {LEVELS[frame.level]}</span>
    {/if}
    <span class="tools">
      <button type="button" onclick={() => selected && open(selected)} disabled={!selectedItem?.openable} title="Open the selected item (Enter)">Zoom in</button>
      <button type="button" onclick={() => void up()} disabled={!frame || frame.id === null} title="Go up a level (Escape)">Zoom out</button>
      {#each overlays.filter((o) => system || !o.systemOnly) as o (o.id)}
        <label title={o.description}>
          <input type="checkbox" checked={active.includes(o.id)} onchange={() => void toggleOverlay(o)} />
          {o.label}
        </label>
      {/each}
    </span>
  </div>

  {#if error}<p class="error" role="alert">Could not load the map: {error}</p>{/if}

  <div class="body" style:--items-w="{sizes.mapItems.value}px">
    <div class="stage">
      <!-- The canvas takes the same keys as the list; the list is the accessible equivalent. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div
        class="canvas"
        bind:this={container}
        tabindex="0"
        role="application"
        aria-label="Map canvas. Arrow keys move between items, Enter opens, Escape goes up."
        onkeydown={onKey}
      ></div>
      {#if drawError}
        <p class="muted overlay-msg">The map cannot draw here ({drawError}). The list beside it still works.</p>
      {/if}
      {#if hover && (hoveredItem || hoveredEdge)}
        <div class="tip" role="tooltip" style:left="{hover.at.x + 12}px" style:top="{hover.at.y + 12}px">
          {#if hoveredItem}
            <strong>{hoveredItem.label}</strong> <span class="muted">{hoveredItem.detail}</span>
            {@render counts(hoveredItem.key)}
          {:else if hoveredEdge}
            <strong>{labelOf(hoveredEdge.source)} to {labelOf(hoveredEdge.target)}</strong>
            <ul>
              {#each hoveredEdge.relations as r (r.relation)}
                <li>{r.relation}: {r.count} <span class="muted">({r.confidence.toLowerCase()})</span></li>
              {/each}
            </ul>
            {#if hoveredEdge.crossing}<p class="muted crossing">Crosses repositories</p>{/if}
          {/if}
        </div>
      {/if}
    </div>

    <Splitter size={sizes.mapItems} label="Resize the list beside the map" />
    <aside>
      {#if frame}
        <h3 id="map-items-label">{frame.title}</h3>
        <ul
          class="items"
          role="listbox"
          tabindex="0"
          aria-labelledby="map-items-label"
          aria-activedescendant={selectedIndex >= 0 ? optionId(selectedIndex) : undefined}
          onkeydown={onKey}
        >
          {#each frame.items as it, i (it.key)}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <li
              id={optionId(i)}
              role="option"
              aria-selected={it.key === selected}
              onclick={() => select(it.key)}
              ondblclick={() => open(it.key)}
            >
              <span class="dot" style:background={data.colorOf(it.area)}></span>
              {it.label}
              <span class="muted">{it.detail}{it.openable ? " +" : ""}</span>
            </li>
          {/each}
        </ul>

        {#if selectedItem}
          <div class="selection" aria-live="polite">
            <h3>{selectedItem.label}</h3>
            <p class="muted">
              {selectedItem.detail}{#if selectedItem.node}, node <code>{selectedItem.node}</code>{/if}
            </p>
            {@render counts(selectedItem.key)}
            {#if selectedItem.openable}
              <button type="button" onclick={() => open(selectedItem.key)}>Open {selectedItem.label}</button>
            {/if}
          </div>
        {/if}

        {#if straightened}
          <p class="muted note">This level has many uncertain edges, so they are drawn straight rather than curved.</p>
        {/if}
        {#each activeOverlays as o (o.id)}
          {@const legend = (frame && o.legendFor?.(frame)) || o.legend}
          {#if legend?.length}
            <div class="legend" aria-label="{o.label} legend">
              {#each legend as l (l.label)}
                <span>
                  <svg class="swatch" viewBox="0 0 24 10" aria-hidden="true">
                    <path
                      d={l.shape === "curved" ? "M1 9 Q12 -3 23 9" : "M1 5 L23 5"}
                      stroke={l.color}
                      stroke-width="2"
                      fill="none"
                    />
                    {#if l.arrow !== false}<circle cx="23" cy={l.shape === "curved" ? 9 : 5} r="1.8" fill={l.color} />{/if}
                  </svg>
                  {l.label}
                </span>
              {/each}
            </div>
          {/if}
        {/each}
      {:else if !error}
        <p class="muted">Loading the map...</p>
      {/if}
    </aside>
  </div>
</section>

{#snippet counts(key: string)}
  {@const rows = frame ? relationCounts(key, frame.edges) : []}
  {#if rows.length}
    <table class="counts">
      <thead><tr><th scope="col">Relation</th><th scope="col">Out</th><th scope="col">In</th></tr></thead>
      <tbody>
        {#each rows as r (r.relation)}
          <tr><td>{r.relation}</td><td>{r.out}</td><td>{r.in}</td></tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="muted">No edges at this level.</p>
  {/if}
{/snippet}

<style>
  .map { display: flex; flex-direction: column; gap: 0.5rem; }
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem; }
  .bar h2 { margin: 0; }
  .crumbs { display: flex; gap: 0.35rem; align-items: center; flex-wrap: wrap; }
  .link { background: none; border: none; padding: 0; color: var(--accent); cursor: pointer; font: inherit; text-decoration: underline; }
  .level { color: var(--muted); }
  .tools { display: flex; gap: 0.5rem; align-items: center; margin-left: auto; flex-wrap: wrap; }
  .body { display: grid; grid-template-columns: minmax(0, 1fr) auto min(var(--items-w), 60%); column-gap: 0.375rem; row-gap: 0.75rem; }
  .stage { position: relative; }
  .canvas {
    height: calc(100vh - 10rem);
    min-height: 420px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 0.375rem;
  }
  .canvas:focus-visible, .items:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .overlay-msg { position: absolute; top: 1rem; left: 1rem; right: 1rem; }
  .tip {
    position: absolute;
    z-index: 2;
    pointer-events: none;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 0.375rem;
    padding: 0.4rem 0.6rem;
    font-size: 0.85rem;
    box-shadow: 0 2px 8px rgb(0 0 0 / 0.15);
    max-width: 20rem;
  }
  .crossing { margin: 0.25rem 0 0; color: var(--warn); }
  .tip ul { margin: 0.25rem 0 0; padding-left: 1rem; }
  aside { display: flex; flex-direction: column; gap: 0.5rem; min-width: 0; }
  aside h3 { margin: 0; font-size: 1rem; }
  .items {
    list-style: none;
    margin: 0;
    padding: 0.25rem;
    max-height: 40vh;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 0.375rem;
    background: var(--surface);
  }
  .items li { display: flex; gap: 0.4rem; align-items: center; padding: 0.15rem 0.35rem; border-radius: 0.25rem; cursor: pointer; overflow-wrap: anywhere; }
  .items li[aria-selected="true"] { background: var(--accent); color: var(--accent-text); }
  .items li[aria-selected="true"] .muted { color: inherit; }
  .dot { width: 0.6rem; height: 0.6rem; border-radius: 50%; flex: none; }
  .counts { border-collapse: collapse; font-size: 0.85rem; }
  .counts th, .counts td { padding: 0.1rem 0.5rem 0.1rem 0; text-align: left; }
  .note { margin: 0; font-size: 0.85rem; }
  .legend { display: flex; flex-direction: column; gap: 0.2rem; font-size: 0.85rem; }
  .swatch { width: 1.5rem; height: 0.7rem; margin-right: 0.4rem; vertical-align: middle; }
  @media (max-width: 800px) {
    .body { grid-template-columns: 1fr; }
    .body > :global(.splitter) { display: none; }
  }
</style>
