<script lang="ts">
  import { untrack } from "svelte";
  import DiffPanel from "../features/diff/DiffPanel.svelte";
  import NodeView from "../features/node/Route.svelte";
  import TourTab from "../features/tour/TourTab.svelte";
  import { live } from "../lib/live";
  import { tabOrder } from "../features/persona/modes";
  import { useWorkspace, type PanelTab, type WorkspaceData } from "../lib/workspace";
  import FilesTab from "./FilesTab.svelte";
  import ScopeInfo from "./ScopeInfo.svelte";
  import { viewById } from "./views";

  let { data }: { data: WorkspaceData } = $props();
  const ws = useWorkspace();

  // A view about the whole repository (the Domain view) hides the node the
  // canvas had open when the view opened, but shows one opened from there
  // (a cited chip, a tour step, the file tree).
  const wholeRepo = $derived(viewById(ws.view)?.wholeRepo ?? false);
  let carried = $state<string | null>(null);
  $effect.pre(() => {
    const whole = wholeRepo;
    untrack(() => (carried = whole ? ws.selection : null));
  });
  // Once the reader opens something else there, any node shows, the carried one too.
  $effect.pre(() => {
    const selection = ws.selection;
    untrack(() => {
      if (carried !== null && selection !== carried) carried = null;
    });
  });
  const shown = $derived(wholeRepo && ws.selection === carried ? null : ws.selection);

  const LABEL: Record<PanelTab, string> = { info: "Info", files: "Files", tour: "Tour" };
  const order = $derived(tabOrder(ws.persona));
  const tabs = $state<Record<string, HTMLButtonElement>>({});

  function onTabKey(e: KeyboardEvent, i: number) {
    const n = order.length;
    const to = e.key === "ArrowRight" ? (i + 1) % n : e.key === "ArrowLeft" ? (i - 1 + n) % n : e.key === "Home" ? 0 : e.key === "End" ? n - 1 : -1;
    if (to < 0) return;
    e.preventDefault();
    const tab = order[to]!;
    ws.setTab(tab);
    tabs[tab]?.focus();
  }
</script>

<aside class="panel" aria-label="Side panel">
  <DiffPanel />
  <div class="tabs" role="tablist" aria-label="Side panel">
    {#each order as t, i (t)}
      <button
        type="button"
        role="tab"
        id="tab-{t}"
        aria-selected={ws.tab === t}
        aria-controls={ws.tab === t ? `panel-${t}` : undefined}
        tabindex={ws.tab === t ? 0 : -1}
        bind:this={tabs[t]}
        onclick={() => ws.setTab(t)}
        onkeydown={(e) => onTabKey(e, i)}
      >
        {LABEL[t]}
      </button>
    {/each}
  </div>

  <div class="body" role="tabpanel" id="panel-{ws.tab}" aria-labelledby="tab-{ws.tab}" tabindex="-1">
    {#if ws.tab === "info"}
      {#if shown}
        {#key live.version}
          <NodeView id={shown} />
        {/key}
      {:else}
        <ScopeInfo {data} />
      {/if}
    {:else if ws.tab === "files"}
      {#key data}
        <FilesTab {data} />
      {/key}
    {:else}
      <TourTab />
    {/if}
  </div>
</aside>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    background: var(--surface);
    border-left: 1px solid var(--border);
  }
  .tabs {
    display: flex;
    gap: var(--space-1);
    padding: 0 var(--space-3);
    border-bottom: 1px solid var(--border);
    flex: none;
  }
  [role="tab"] {
    position: relative;
    padding: 0.7rem 0.75rem 0.65rem;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--muted);
    font-weight: 500;
  }
  [role="tab"]:hover:not(:disabled) { background: transparent; color: var(--text); }
  [role="tab"][aria-selected="true"] { color: var(--text); }
  [role="tab"][aria-selected="true"]::after {
    content: "";
    position: absolute;
    left: 0.5rem;
    right: 0.5rem;
    bottom: -1px;
    height: 2px;
    border-radius: 2px;
    background: var(--accent);
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: var(--space-4) var(--space-5) var(--space-6);
  }
  .body:focus-visible { outline-offset: -2px; }

  /* The node view, fitted to the panel. */
  .body :global(section.node h2) { font-size: 1.25rem; display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--space-2); overflow-wrap: anywhere; }
  .body :global(section.node .kind) {
    font-family: var(--mono);
    font-size: var(--text-xs);
    color: var(--accent);
    background: var(--accent-soft);
    border: 0;
    border-radius: 4px;
    padding: 0.05rem 0.4rem;
  }
  .body :global(section.node .signature) {
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: var(--space-2) var(--space-3);
    font-size: var(--text-sm);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .body :global(section.node .doc) { color: var(--text); }
  .body :global(section.node .where) { color: var(--muted); font-size: var(--text-sm); }
  .body :global(section.node .where code) { color: var(--text); }
  .body :global(section.node h3) {
    font-size: var(--text-xs);
    text-transform: uppercase;
    letter-spacing: 0.07em;
    color: var(--muted);
    margin-top: var(--space-5);
  }
  .body :global(section.node h4) { margin: var(--space-3) 0 var(--space-1); text-transform: none; letter-spacing: 0; font-size: var(--text-sm); color: var(--text); font-family: var(--mono); }
  .body :global(section.node li) { display: flex; align-items: baseline; gap: var(--space-1); padding: 0.2rem 0; font-size: var(--text-sm); }
  .body :global(section.node li a) { overflow-wrap: anywhere; }
  .body :global(section.node .badge) { font-family: var(--mono); font-size: 0.6875rem; border-radius: 4px; padding: 0 0.35rem; color: var(--muted); margin-left: auto; white-space: nowrap; }
  .body :global(section.node .badge.inferred) { color: var(--warn); border-color: var(--warn); }
  .body :global(section.node .badge.ambiguous) { color: var(--danger); border-color: var(--danger); }
  .body :global(.code-view) { border-radius: var(--radius); background: var(--bg); }
</style>
