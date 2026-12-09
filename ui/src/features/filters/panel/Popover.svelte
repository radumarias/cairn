<script lang="ts">
  // A toolbar button that opens a panel under it. Closes on Escape and on a click outside.
  import type { Snippet } from "svelte";

  interface Props {
    label: string;
    /** A count drawn on the button, such as the filters in use. */
    badge?: number;
    /** Where the panel's right edge sits. */
    align?: "start" | "end";
    /** The panel's width. */
    width?: string;
    icon: Snippet;
    children: Snippet<[close: () => void]>;
    onopen?: () => void;
  }
  let { label, badge = 0, align = "end", width = "22rem", icon, children, onopen }: Props = $props();

  let open = $state(false);
  let root = $state<HTMLDivElement>();
  let button = $state<HTMLButtonElement>();

  function toggle() {
    open = !open;
    if (open) onopen?.();
  }
  function close() {
    open = false;
  }
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && open) {
      e.preventDefault();
      e.stopPropagation();
      close();
      button?.focus();
    }
  }
</script>

<svelte:window onclick={(e) => open && root && !root.contains(e.target as Node) && close()} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="pop" bind:this={root} onkeydown={onKey}>
  <button type="button" class="trigger" bind:this={button} title={label} aria-haspopup="dialog" aria-expanded={open} onclick={toggle}>
    {@render icon()}
    <!-- The toolbar hides `.lbl` visually when space is short; the text stays the button's name. -->
    <span class="lbl">{label}</span>
    {#if badge > 0}<span class="badge" aria-label="{badge} in use">{badge}</span>{/if}
  </button>
  {#if open}
    <div class="panel" class:end={align === "end"} style:width role="dialog" aria-label={label}>
      {@render children(close)}
    </div>
  {/if}
</div>

<style>
  .pop { position: relative; }
  .trigger {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: 2.1rem;
    padding: 0 0.7rem;
    background: var(--bg);
    border: 1px solid var(--border);
    color: var(--muted);
    font-weight: 500;
  }
  .trigger:hover { color: var(--text); border-color: var(--border-strong); background: var(--surface-2); }
  .trigger[aria-expanded="true"] { color: var(--text); background: var(--surface-3); border-color: var(--border-strong); }
  .trigger :global(svg) { width: 0.95rem; height: 0.95rem; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }
  .badge {
    min-width: 1.15rem;
    padding: 0 0.3rem;
    border-radius: 999px;
    background: var(--accent);
    color: var(--accent-text);
    font-size: var(--text-xs);
    font-weight: 650;
    line-height: 1.15rem;
    text-align: center;
  }
  .panel {
    position: absolute;
    top: calc(100% + 8px);
    left: 0;
    z-index: 30;
    max-height: min(34rem, calc(100vh - 6rem));
    overflow: auto;
    padding: var(--space-4);
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
  }
  .panel.end { left: auto; right: 0; }
</style>
