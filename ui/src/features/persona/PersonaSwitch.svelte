<script lang="ts">
  import type { Persona } from "../../lib/workspace";
  import { MODES, type EdgeDetail } from "./modes";

  interface Props {
    persona: Persona;
    onchange: (p: Persona) => void;
  }
  let { persona, onchange }: Props = $props();

  let help = $state<HTMLDetailsElement>();
  const buttons = $state<Record<string, HTMLButtonElement>>({});

  const EDGES: Record<EdgeDetail, string> = {
    hover: "On hover",
    labels: "Labelled when few",
    full: "All, with confidence",
  };
  const DENSITY = { roomy: "Roomy", normal: "Normal", compact: "Compact" } as const;

  function onHelpKey(e: KeyboardEvent) {
    if (e.key !== "Escape" || !help?.open) return;
    // Esc closes the sheet only; the shell's Esc would also go up a breadcrumb level.
    e.preventDefault();
    help.open = false;
    help.querySelector("summary")?.focus();
  }

  function onKey(e: KeyboardEvent, i: number) {
    const n = MODES.length;
    const next = e.key === "ArrowRight" || e.key === "ArrowDown";
    const prev = e.key === "ArrowLeft" || e.key === "ArrowUp";
    const to = next ? (i + 1) % n : prev ? (i - 1 + n) % n : e.key === "Home" ? 0 : e.key === "End" ? n - 1 : -1;
    if (to < 0) return;
    e.preventDefault();
    const id = MODES[to]!.id;
    onchange(id);
    buttons[id]?.focus();
  }
</script>

<svelte:window onclick={(e) => help?.open && !help.contains(e.target as Node) && (help.open = false)} />

<div class="persona">
  <div class="seg" role="radiogroup" aria-label="Mode">
    {#each MODES as m, i (m.id)}
      <button
        type="button"
        role="radio"
        aria-checked={persona === m.id}
        tabindex={persona === m.id ? 0 : -1}
        title={m.blurb}
        bind:this={buttons[m.id]}
        onclick={() => onchange(m.id)}
        onkeydown={(e) => onKey(e, i)}
      >
        {m.label}
      </button>
    {/each}
  </div>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <details class="help" bind:this={help} onkeydown={onHelpKey}>
    <summary aria-label="What the modes change" title="What the modes change">
      <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6" /><path d="M6.4 6.3a1.7 1.7 0 1 1 2.4 1.5c-.5.3-.8.6-.8 1.2M8 11.4v.1" /></svg>
    </summary>
    <div class="sheet" role="region" aria-label="Modes">
      <p class="lead">A mode sets where the workspace starts. You can still change each setting afterwards.</p>
      <table>
        <thead>
          <tr><th scope="col">Mode</th><th scope="col">Shows</th><th scope="col">Panel</th><th scope="col">Edges</th><th scope="col">Cards</th></tr>
        </thead>
        <tbody>
          {#each MODES as m (m.id)}
            <tr>
              <th scope="row">{m.label}<span>{m.blurb}</span></th>
              <td>{m.granularity === "symbols" ? "Files and symbols" : "Files"}</td>
              <td>{m.tab === "tour" ? "Tour first" : "Info first"}</td>
              <td>{EDGES[m.edges]}</td>
              <td>{DENSITY[m.density]}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      <p class="foot">A link can open in a mode: add <code>?persona=deep</code> (or <code>overview</code>, <code>learn</code>) to the address after <code>#/explore</code>. The mode is remembered per repository, and the address is tidied once it is applied.</p>
    </div>
  </details>
</div>

<style>
  .persona { display: inline-flex; align-items: center; gap: var(--space-1); position: relative; }
  .seg {
    display: flex;
    gap: 2px;
    padding: 3px;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .seg button {
    padding: 0.25rem 0.7rem;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--muted);
    font-weight: 500;
    white-space: nowrap;
  }
  .seg button:hover:not(:disabled) { background: var(--surface-2); color: var(--text); }
  .seg button[aria-checked="true"],
  .seg button[aria-checked="true"]:hover:not(:disabled) { background: var(--accent-soft); color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent-line); }
  .help summary {
    list-style: none;
    display: inline-flex;
    padding: 0.3rem;
    border-radius: var(--radius-sm);
    color: var(--muted);
    cursor: pointer;
  }
  .help summary::-webkit-details-marker { display: none; }
  .help summary:hover { color: var(--text); background: var(--surface-2); }
  .help summary svg { width: 1rem; height: 1rem; fill: none; stroke: currentColor; stroke-width: 1.5; stroke-linecap: round; }
  .sheet {
    position: absolute;
    top: calc(100% + 8px);
    right: 0;
    z-index: 30;
    width: 40rem;
    max-width: 90vw;
    padding: var(--space-4);
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
  }
  .lead { margin: 0 0 var(--space-3); color: var(--muted); }
  table { width: 100%; border-collapse: collapse; font-size: var(--text-sm); }
  th, td { text-align: left; padding: var(--space-2); border-bottom: 1px solid var(--border); vertical-align: top; }
  thead th { color: var(--muted); font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.06em; }
  tbody th { font-weight: 600; }
  tbody th span { display: block; font-weight: 400; color: var(--muted); }
  .foot { margin: var(--space-3) 0 0; color: var(--muted); font-size: var(--text-sm); }
  @media (max-width: 1250px) {
    .seg button { padding: 0.25rem 0.5rem; }
  }
</style>
