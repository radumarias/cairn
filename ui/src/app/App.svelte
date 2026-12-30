<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { DEFAULT_PERSONA, applyPersona, loadPersona, modeOf, personaFromHash, savePersona } from "../features/persona/modes";
  import PersonaSwitch from "../features/persona/PersonaSwitch.svelte";
  import DomainSwitch from "../features/domain/DomainSwitch.svelte";
  import "../features/persona/density.css";
  import PathPanel from "../features/trace/PathPanel.svelte";
  import Search from "../features/learn/search/Search.svelte";
  import Palette from "../features/search/Palette.svelte";
  import Overlay from "../features/shortcuts/Overlay.svelte";
  import { commandFor } from "../features/shortcuts/shortcuts";
  import { LiveNotice, live } from "../lib/live";
  import { Splitter, sizes } from "../lib/split";
  import { theme } from "../lib/theme";
  import {
    NO_SELECTION,
    Workspace,
    WorkspaceData,
    nodeHash,
    parseLocation,
    provideWorkspace,
    viewHash,
    type Crumb,
    type Persona,
    type WorkspaceApi,
  } from "../lib/workspace";
  import Breadcrumb from "./Breadcrumb.svelte";
  import FilterBar from "../features/filters/categories/FilterBar.svelte";
  import SidePanel from "./SidePanel.svelte";
  import Toolbar from "./Toolbar.svelte";
  import { DEFAULT_VIEW, NODE_VIEW, canvasViews, viewById } from "./views";
  import Welcome, { welcomeSeen } from "./Welcome.svelte";

  interface Props {
    /** Reads for the shell itself (breadcrumb, Files, repository name). Tests pass a fake. */
    api?: WorkspaceApi;
    /** Show the first-run welcome when it was never closed. */
    welcome?: boolean;
  }
  let { api, welcome = true }: Props = $props();

  /** The canvas view of this tab's last visit, for fragments that name none. */
  const VIEW_KEY = "cairn.view";

  const ws = provideWorkspace(new Workspace({ view: DEFAULT_VIEW, persona: DEFAULT_PERSONA, tab: modeOf(DEFAULT_PERSONA).tab, granularity: modeOf(DEFAULT_PERSONA).granularity }));
  // A new graph (live refresh) starts with a fresh cache.
  const data = $derived.by(() => {
    void live.version;
    return new WorkspaceData(api);
  });

  let palette = $state<{ show: () => Promise<void> }>();
  let helpOpen = $state(false);
  let welcomeOpen = $state(false);
  let repoName = $state<string | null>(null);

  const view = $derived(viewById(ws.view) ?? viewById(DEFAULT_VIEW)!);
  const View = $derived(view.component);

  function applyHash() {
    const asked = personaFromHash(location.hash);
    if (asked) {
      linked = asked;
      choosePersona(asked);
      // The link has done its work: the fragment no longer repeats it, so later fragments cannot undo a choice.
      history.replaceState(null, "", location.hash.replace(/([?&])persona=[^&]*&?/, "$1").replace(/[?&]$/, ""));
    }
    const loc = parseLocation(location.hash);
    if (loc.view !== undefined && !viewById(loc.view)) loc.view = DEFAULT_VIEW;
    if (loc.view === undefined && loc.node && viewById(ws.view)?.wide) loc.view = NODE_VIEW;
    ws.applyLocation(loc);
  }

  /**
   * On load, a fragment that names no view (`#/node?id=`) reopens the view of the last visit
   * in this tab; a view that keeps its place in the fragment (the map) gets it written first.
   * An empty fragment becomes the address of the view that opens, so that the browser's Back leads to it again.
   */
  function restoreView() {
    const { view: named, node } = parseLocation(location.hash);
    if (named !== undefined) return;
    const last = viewById(session("get") ?? "") ?? viewById(DEFAULT_VIEW)!;
    // A view that fills the page shows no node: `applyHash` opens the link in one that does.
    if (node && last.wide) return;
    // The rest of the fragment (`?persona=`) is for `applyHash`.
    const href = node === undefined ? viewHash(last.id) + (/\?.*$/.exec(location.hash)?.[0] ?? "") : last.href?.(node, true);
    if (href) history.replaceState(null, "", href);
    ws.setView(last.id);
  }

  function session(op: "get"): string | null;
  function session(op: "set", value: string): void;
  function session(op: "get" | "set", value?: string): string | null | void {
    try {
      if (op === "get") return sessionStorage.getItem(VIEW_KEY);
      sessionStorage.setItem(VIEW_KEY, value!);
    } catch {
      return null;
    }
  }

  // Before the effect below records the current view.
  restoreView();
  $effect(() => session("set", ws.view));

  let repoKey: string | null = null;
  /** The mode a link asked for, or a choice made before the repository name is known; saved once it is. */
  let linked: Persona | null = null;
  let restored = false;
  /** Switch mode (with its defaults) and remember it for this repository. */
  function choosePersona(p: Persona) {
    applyPersona(ws, p);
    linked = repoKey ? null : p;
    if (repoKey) savePersona(repoKey, p);
  }

  /** Where a breadcrumb step leads: the view's own place for it, its node, or no selection. */
  function hrefFor(crumb: Crumb | undefined): string {
    if (!crumb) return view.href?.(null, true) ?? NO_SELECTION;
    return view.crumbHref?.(crumb) ?? (crumb.node ? nodeHash(crumb.node) : NO_SELECTION);
  }

  function navigate(href: string) {
    if (href !== location.hash) location.hash = href;
  }

  /** Go to breadcrumb step `index`: the store first, then the URL, so both agree. */
  function jump(index: number) {
    const crumb = ws.trail[index];
    if (!crumb || index === ws.trail.length - 1) return;
    ws.jump(index);
    navigate(hrefFor(crumb));
  }

  function up() {
    // A view about the whole repository shows no breadcrumb below it: there is no level to go up.
    if (view.wholeRepo) return;
    if (ws.trail.length > 1) return jump(ws.trail.length - 2);
    if (ws.selection === null) return;
    ws.up();
    navigate(hrefFor(ws.trail[0]));
  }

  function onKey(e: KeyboardEvent) {
    // A dialog is open: it takes the keys. Esc closes it even when focus has left it.
    if (helpOpen || welcomeOpen) {
      if (e.key === "Escape" && !e.defaultPrevented) {
        e.preventDefault();
        helpOpen = false;
        welcomeOpen = false;
      }
      return;
    }
    switch (commandFor(e)) {
      case "search":
        e.preventDefault();
        void palette?.show();
        break;
      case "help":
        e.preventDefault();
        helpOpen = !helpOpen;
        break;
      case "up":
        // A view that fills the page takes back its own last step.
        if (view.wide) return;
        e.preventDefault();
        up();
        break;
    }
  }

  // Keep the breadcrumb in step with the selection.
  const selection = $derived(ws.selection);
  const trailKey = $derived(ws.trail.map((c) => c.id).join("\u0000"));
  $effect(() => {
    void [selection, trailKey];
    const d = data;
    // A new graph: the breadcrumb is resolved again.
    untrack(() =>
      ws.resolveTrail(d).catch(() => {
        // The breadcrumb stays at what is known; the Info tab shows the error.
      }),
    );
  });

  $effect(() => {
    let current = true;
    data.repo().then(
      (r) => {
        if (!current) return;
        repoName = r.name;
        repoKey = r.name;
        // Once per page: a live refresh must not undo what the reader chose since.
        if (restored) return;
        restored = true;
        // A link or an early choice wins; otherwise the repository's last choice.
        if (linked) savePersona(r.name, linked);
        else {
          const saved = loadPersona(r.name);
          if (saved) applyPersona(ws, saved);
        }
        linked = null;
      },
      () => {},
    );
    return () => (current = false);
  });

  onMount(() => {
    applyHash();
    // Learn starts with its own first page, so nothing covers it.
    if (welcome && !view.wide && !welcomeSeen()) welcomeOpen = true;
  });
</script>

<svelte:window onhashchange={applyHash} onkeydown={onKey} />

<div class="shell" inert={helpOpen || welcomeOpen}>
  <Toolbar
    views={canvasViews}
    active={view.id}
    selection={ws.selection}
    {repoName}
    onsearch={() => void palette?.show()}
    onhelp={() => (helpOpen = true)}
    onwelcome={() => (welcomeOpen = true)}
  />
  {#if !view.wide}
    <FilterBar {data}>
      {#snippet controls()}
        <DomainSwitch />
        <PersonaSwitch persona={ws.persona} onchange={choosePersona} />
      {/snippet}
    </FilterBar>
    <Breadcrumb trail={view.wholeRepo ? ws.trail.slice(0, 1) : ws.trail} onjump={jump} />
  {/if}
  <div class="body" class:wide={view.wide} style:--side-w="{sizes.side.value}px">
    <main class="ws-canvas" aria-label={view.wide ? view.label : `${view.label} canvas`} data-view={view.id} data-persona={ws.persona}>
      {#key live.version}
        <!-- Sigma reads its colours once: draw the map again when the theme changes. -->
        {#key view.id === "map" ? theme.resolved : ""}
          <View workspace={ws} />
        {/key}
      {/key}
      {#if ws.tool === "path" && view.id === "explore"}
        <PathPanel workspace={ws} />
      {/if}
    </main>
    {#if !view.wide}
      <Splitter size={sizes.side} label="Resize the side panel" />
      <SidePanel {data} />
    {/if}
  </div>
</div>

<!-- The views that fill the page have their own search. In the others a result is a node to open. -->
{#if view.wide}
  <Search bind:this={palette} />
{:else}
  {#key live.version}<Palette bind:this={palette} />{/key}
{/if}
<LiveNotice />
<Overlay bind:open={helpOpen} />
<Welcome bind:open={welcomeOpen} />

<style>
  .shell {
    height: 100vh;
    height: 100dvh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .body {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto min(var(--side-w), 70vw);
    flex: 1;
    min-height: 0;
  }
  .body.wide { grid-template-columns: minmax(0, 1fr); }
  .ws-canvas {
    position: relative;
    min-width: 0;
    min-height: 0;
    overflow: auto;
    background: var(--bg);
  }

  /* The search palette, in the workspace style. */
  :global(div.palette) { border-radius: var(--radius-lg); box-shadow: var(--shadow); padding: var(--space-2); }
  :global(div.palette #palette-results) { margin-top: var(--space-2); }
  :global(div.palette #palette-results button) { border-radius: var(--radius-sm); align-items: baseline; }
  :global(div.palette #palette-results button.active) { background: var(--accent-soft); color: var(--text); box-shadow: inset 2px 0 0 var(--accent); }
  :global(div.palette #palette-results .kind) { font-family: var(--mono); font-size: var(--text-xs); color: var(--accent); }
  :global(div.palette #palette-results .label) { font-family: var(--mono); }
  :global(div.palette #palette-results .path) { font-size: var(--text-sm); }

  /* Pages that read top to bottom get a comfortable column. */
  .ws-canvas[data-view="start"] > :global(section),
  .ws-canvas[data-view="trace"] > :global(section),
  .ws-canvas[data-view="paths"] > :global(section),
  .ws-canvas[data-view="ask"] > :global(section),
  .ws-canvas[data-view="change"] > :global(section),
  .ws-canvas[data-view="progress"] > :global(section),
  .ws-canvas[data-view="settings"] > :global(section) {
    max-width: 60rem;
    margin: 0 auto;
    padding: var(--space-6) var(--space-6) var(--space-6);
  }

  /* The map fills the canvas. */
  .ws-canvas[data-view="map"] { overflow: hidden; padding: var(--space-3) var(--space-4); }
  .ws-canvas[data-view="map"] :global(.map) { height: 100%; }
  .ws-canvas[data-view="map"] :global(.map .body) { flex: 1; min-height: 0; }
  .ws-canvas[data-view="map"] :global(.map .stage) { min-height: 0; }
  .ws-canvas[data-view="map"] :global(.map .canvas) {
    height: 100%;
    min-height: 0;
    background: var(--surface);
    border-radius: var(--radius);
    background-image: radial-gradient(circle, var(--border) 1px, transparent 1px);
    background-size: 22px 22px;
  }
  .ws-canvas[data-view="map"] :global(.map .bar h2) { font-size: var(--text-lg); }
  .ws-canvas[data-view="map"] :global(.map aside) { overflow: auto; }
  .ws-canvas[data-view="map"] :global(.map .items) { max-height: none; flex: 0 1 auto; min-height: 6rem; background: var(--surface); border-radius: var(--radius); }
  .ws-canvas[data-view="map"] :global(.map .items li[aria-selected="true"]) { background: var(--accent-soft); color: var(--text); box-shadow: inset 2px 0 0 var(--accent); }
  .ws-canvas[data-view="map"] :global(.map .tip) { background: var(--surface-2); border-color: var(--border-strong); border-radius: var(--radius); box-shadow: var(--shadow); }
  .ws-canvas[data-view="map"] :global(.map .link) { color: var(--accent); text-decoration: none; }

  /* Start here: cards and lists in the Cairn style. */
  .ws-canvas[data-view="start"] :global(.start h3) { font-size: 1.75rem; margin-top: var(--space-2); }
  .ws-canvas[data-view="start"] :global(.start ul) { list-style: none; padding: 0; margin: 0; display: grid; gap: 2px; }
  .ws-canvas[data-view="start"] :global(.start ul.areas) { grid-template-columns: repeat(auto-fill, minmax(15rem, 1fr)); gap: var(--space-2); }
  .ws-canvas[data-view="start"] :global(.start ul.areas li) {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-3) var(--space-4);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .ws-canvas[data-view="start"] :global(.start ul.areas li a) { font-weight: 600; }
  .ws-canvas[data-view="start"] :global(.start ul.symbols li) {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
  }
  .ws-canvas[data-view="start"] :global(.start ul.symbols li:hover) { background: var(--surface); }
  .ws-canvas[data-view="start"] :global(.start ul.symbols a) { font-family: var(--mono); font-size: var(--text-md); }
  .ws-canvas[data-view="start"] :global(.start ul.symbols .muted) { font-size: var(--text-sm); }
  .ws-canvas[data-view="start"] :global(.start .card) {
    flex: 1;
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius);
    padding: var(--space-3) var(--space-4);
    background: transparent;
  }
  .ws-canvas[data-view="start"] :global(.start .card p) { margin: var(--space-1) 0 0; font-size: var(--text-sm); }

  /* Trace: the chain as a timeline, the weakest hop in amber. */
  .ws-canvas[data-view="trace"] :global(form.picker) {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    margin-bottom: var(--space-2);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .ws-canvas[data-view="trace"] :global(form.picker > label) { font-weight: 600; min-width: 3rem; }
  .ws-canvas[data-view="trace"] :global(form.picker p) { flex-basis: 100%; margin: 0; }
  .ws-canvas[data-view="trace"] :global(form.picker ul) { flex-basis: 100%; list-style: none; padding: 0; margin: 0; display: grid; gap: 2px; }
  .ws-canvas[data-view="trace"] :global(form.picker ul button) { width: 100%; justify-content: flex-start; background: transparent; border-color: transparent; }
  .ws-canvas[data-view="trace"] :global(form.picker ul button:hover) { background: var(--surface-2); }
  .ws-canvas[data-view="trace"] :global(ol.chain) { list-style: none; padding: 0; margin: var(--space-5) 0 0; }
  .ws-canvas[data-view="trace"] :global(ol.chain li.hop) {
    position: relative;
    padding: 0 0 var(--space-2) var(--space-5);
    border-left: 2px solid var(--border-strong);
    margin-left: var(--space-2);
  }
  .ws-canvas[data-view="trace"] :global(ol.chain li.hop:last-child) { border-left-color: transparent; }
  .ws-canvas[data-view="trace"] :global(ol.chain li.hop::before) {
    content: "";
    position: absolute;
    left: -7px;
    top: 0.3rem;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: var(--bg);
    border: 2px solid var(--accent);
  }
  .ws-canvas[data-view="trace"] :global(ol.chain li.hop > a) { font-family: var(--mono); font-weight: 600; margin-right: var(--space-2); }
  .ws-canvas[data-view="trace"] :global(ol.chain .edge) {
    margin: var(--space-2) 0 var(--space-3);
    padding: var(--space-2) var(--space-3);
    font-size: var(--text-sm);
    color: var(--muted);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .ws-canvas[data-view="trace"] :global(ol.chain .edge.weakest) { border-color: var(--warn); background: var(--warn-soft); color: var(--text); }
  .ws-canvas[data-view="trace"] :global(ol.chain .edge.weakest strong) { color: var(--warn); }
</style>
