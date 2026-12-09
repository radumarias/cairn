<script lang="ts">
  import DiffPanel from "../features/diff/DiffPanel.svelte";
  import NodeView from "../features/node/Route.svelte";
  import { live } from "../lib/live";
  import { tabOrder } from "../features/persona/modes";
  import { useWorkspace, type PanelTab, type WorkspaceData } from "../lib/workspace";
  import FilesTab from "./FilesTab.svelte";
  import ScopeInfo from "./ScopeInfo.svelte";

  let { data }: { data: WorkspaceData } = $props();
  const ws = useWorkspace();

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
      {#if ws.selection}
        {#key live.version}
          <NodeView id={ws.selection} />
        {/key}
      {:else}
        <ScopeInfo {data} />
      {/if}
    {:else if ws.tab === "files"}
      {#key data}
        <FilesTab {data} />
      {/key}
    {:else}
      <div class="empty">
        <svg viewBox="0 0 48 48" aria-hidden="true" class="art">
          <path d="M8 38c6-10 12-4 18-12s10-14 14-16" />
          <circle cx="8" cy="38" r="3" /><circle cx="26" cy="26" r="3" /><circle cx="40" cy="10" r="3" />
        </svg>
        <h2>{ws.persona === "learn" ? "Your tour will appear here" : "No tour yet"}</h2>
        <p class="muted">
          A tour walks you through the code one step at a time: each step moves the canvas, opens the code
          it talks about and asks a short question. Tours for this repository will be listed here.
        </p>
        {#if ws.persona === "learn"}
          <p class="muted">
            Nothing to walk through yet. Click a card on the canvas to read it in the Info tab, or
            <button type="button" class="link" onclick={() => ws.setTab("files")}>browse the files</button>.
          </p>
        {/if}
      </div>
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
  .empty { text-align: center; padding: var(--space-6) var(--space-3); }
  .empty h2 { font-size: var(--text-lg); margin-top: var(--space-3); }
  .empty p { max-width: 22rem; margin: 0 auto var(--space-2); }
  .link { all: unset; color: var(--accent); cursor: pointer; text-decoration: underline; }
  .link:hover:not(:disabled) { background: transparent; border-color: transparent; }
  .link:focus-visible { box-shadow: var(--focus-ring); border-radius: 2px; }
  .art { width: 3rem; height: 3rem; fill: none; stroke: var(--accent); stroke-width: 1.6; }
  .art circle { fill: var(--surface); }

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
