<script lang="ts">
  // A handle between a panel and what it sits beside: drag it, or focus it and
  // use the arrow keys, to make the panel wider or narrower. A double click
  // gives the panel back its first width.
  import type { PanelSize } from "./size.svelte";

  let {
    size,
    label,
    grows = "left",
    floating = false,
  }: {
    size: PanelSize;
    /** What the handle resizes, for screen readers: "Resize the side panel". */
    label: string;
    /** The way the pointer moves to make the panel wider: left for a panel on the right of the handle. */
    grows?: "left" | "right";
    /** Sits on the left edge of a panel that floats over the canvas, not in a grid column. */
    floating?: boolean;
  } = $props();

  const sign = $derived(grows === "left" ? -1 : 1);
  let start: { x: number; width: number } | null = $state(null);

  // While dragging, the whole page shows the resize cursor and selects no text.
  $effect(() => {
    if (!start) return;
    document.body.classList.add("resizing");
    return () => document.body.classList.remove("resizing");
  });

  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    start = { x: e.clientX, width: size.value };
  }
  function move(e: PointerEvent) {
    if (start) size.set(start.width + sign * (e.clientX - start.x), false);
  }
  function up(e: PointerEvent) {
    (e.currentTarget as HTMLElement).releasePointerCapture?.(e.pointerId);
    if (start) size.save();
    start = null;
  }
  function key(e: KeyboardEvent) {
    const step = e.shiftKey ? 64 : 16;
    if (e.key === "ArrowLeft") size.set(size.value - sign * step);
    else if (e.key === "ArrowRight") size.set(size.value + sign * step);
    else if (e.key === "Home") size.set(size.min);
    else if (e.key === "End") size.set(size.max);
    else if (e.key === "Enter") size.reset();
    else return;
    e.preventDefault();
  }
</script>

<!-- A focusable separator is a widget (WAI-ARIA window splitter), so it takes focus and keys. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="splitter"
  class:floating
  class:dragging={start !== null}
  role="separator"
  aria-orientation="vertical"
  aria-label={label}
  aria-valuenow={size.value}
  aria-valuemin={size.min}
  aria-valuemax={size.max}
  tabindex="0"
  title="Drag to resize; double-click for the first width"
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  ondblclick={() => size.reset()}
  onkeydown={key}
></div>

<style>
  .splitter {
    position: relative;
    align-self: stretch;
    width: 0;
    z-index: 6;
    cursor: col-resize;
    touch-action: none;
    outline: none;
  }
  /* A wider grip than the line it draws. */
  .splitter::before {
    content: "";
    position: absolute;
    inset: 0 -4px;
  }
  .splitter::after {
    content: "";
    position: absolute;
    inset: 0 -1px;
    background: transparent;
    transition: background 120ms var(--ease);
  }
  .splitter:hover::after,
  .splitter.dragging::after,
  .splitter:focus-visible::after { background: var(--accent); }
  .splitter.floating { position: absolute; top: 0; bottom: 0; left: 0; }
  :global(body.resizing) { cursor: col-resize; user-select: none; }
</style>
