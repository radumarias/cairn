<script lang="ts">
  import type { Crumb, CrumbLevel } from "../lib/workspace";

  interface Props {
    trail: readonly Crumb[];
    /** Go to step `index`. */
    onjump: (index: number) => void;
  }
  let { trail, onjump }: Props = $props();

  const LEVEL: Record<CrumbLevel, string> = {
    system: "System",
    repo: "Repository",
    area: "Area",
    package: "Package",
    module: "Module",
    file: "File",
    symbol: "Symbol",
  };
</script>

<nav class="crumbs" aria-label="Breadcrumb">
  <ol>
    {#each trail as c, i (c.id)}
      <li>
        {#if i > 0}
          <svg class="sep" viewBox="0 0 16 16" aria-hidden="true"><path d="M6 3.5L10.5 8 6 12.5" /></svg>
        {/if}
        {#if i === trail.length - 1}
          <span class="here {c.level}" aria-current="location" title={LEVEL[c.level]}>
            <span class="lvl" aria-hidden="true">{LEVEL[c.level]}</span>{c.label}
          </span>
        {:else}
          <button type="button" class="step {c.level}" title="{LEVEL[c.level]}: go up to {c.label}" onclick={() => onjump(i)}>
            {c.label}
          </button>
        {/if}
      </li>
    {/each}
  </ol>
  {#if trail.length > 1}
    <span class="tip" aria-hidden="true"><kbd>Esc</kbd> up a level</span>
  {/if}
</nav>

<style>
  .crumbs {
    height: var(--crumbs-h);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 0 var(--space-4);
    background: var(--bg);
    border-bottom: 1px solid var(--border);
    min-width: 0;
  }
  ol {
    display: flex;
    align-items: center;
    gap: 2px;
    list-style: none;
    margin: 0;
    padding: 0;
    min-width: 0;
    overflow: hidden;
    flex: 1;
  }
  li { display: flex; align-items: center; gap: 2px; min-width: 0; }
  li:last-child { flex-shrink: 0; }
  .sep { width: 0.85rem; height: 0.85rem; fill: none; stroke: var(--faint); stroke-width: 1.5; flex: none; }
  .step {
    padding: 0.15rem 0.45rem;
    border: 0;
    background: transparent;
    color: var(--muted);
    font-size: var(--text-sm);
    border-radius: var(--radius-sm);
    max-width: 16rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    display: block;
  }
  .step:hover:not(:disabled) { color: var(--text); background: var(--surface-2); }
  .here {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0.15rem 0.5rem;
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text);
    white-space: nowrap;
  }
  .lvl {
    font-size: 0.6875rem;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--accent);
    background: var(--accent-soft);
    border-radius: 4px;
    padding: 0 0.35rem;
  }
  .file, .symbol, .here.file, .here.symbol { font-family: var(--mono); }
  .tip { color: var(--faint); font-size: var(--text-xs); display: inline-flex; gap: var(--space-1); align-items: center; white-space: nowrap; }
</style>
