<script lang="ts">
  // Zoom in, zoom out and fit, in the workspace style.
  import { Panel, useSvelteFlow } from "@xyflow/svelte";

  let { onfit, onzoom }: { onfit: () => void; onzoom: () => void } = $props();
  const flow = useSvelteFlow();
</script>

<Panel position="bottom-left">
  <div class="zoom" role="group" aria-label="Zoom">
    <button type="button" title="Zoom in" aria-label="Zoom in" onclick={() => {
        onzoom();
        void flow.zoomIn({ duration: 160 });
      }}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 3.5v9M3.5 8h9" /></svg>
    </button>
    <button type="button" title="Zoom out" aria-label="Zoom out" onclick={() => {
        onzoom();
        void flow.zoomOut({ duration: 160 });
      }}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8h9" /></svg>
    </button>
    <button type="button" title="Fit to view" aria-label="Fit to view" onclick={onfit}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.5 6V3.5c0-.6.4-1 1-1H6M10 2.5h2.5c.6 0 1 .4 1 1V6M13.5 10v2.5c0 .6-.4 1-1 1H10M6 13.5H3.5c-.6 0-1-.4-1-1V10" /></svg>
    </button>
  </div>
</Panel>

<style>
  .zoom {
    display: flex;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  button {
    all: unset;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    color: var(--muted);
    cursor: pointer;
  }
  button + button {
    border-left: 1px solid var(--border);
  }
  button:hover {
    color: var(--accent);
    background: var(--surface-3);
  }
  button:focus-visible {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  svg {
    width: 16px;
    height: 16px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
