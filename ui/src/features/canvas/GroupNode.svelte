<script lang="ts">
  import type { NodeProps } from "@xyflow/svelte";
  import Handles from "./Handles.svelte";
  import type { CardMark } from "./hooks.svelte";
  import KindIcon from "./KindIcon.svelte";
  import { countLine, isMore, type Block } from "./model";
  import { useCanvasUi } from "./ui.svelte";

  type Data = { block: Block; mark: CardMark | null };
  let { data }: NodeProps & { data: Data } = $props();
  const ui = useCanvasUi();

  const card = $derived(data.block.card);
  const counts = $derived(countLine(card));
  const shown = $derived(data.block.inner.filter((c) => !isMore(c)).length);
  const lit = $derived(ui.lit(card.id) || data.block.inner.some((c) => ui.lit(c.id)));
  const selected = $derived(card.node !== null && card.node === ui.selection);
  const sizeText = $derived.by(() => {
    const total = data.block.innerTotal;
    const noun = card.level === "file" || card.level === "symbol" ? "symbols" : "items";
    return shown < total ? `${shown} of ${total} ${noun}` : `${total} ${noun}`;
  });
</script>

<Handles />
<div
  class="group"
  class:lit
  class:selected
  class:dim={ui.hover !== null && !lit}
  class:focused={ui.focused.has(card.id)}
  data-tone={data.mark?.tone}
  data-group={card.id}
>
  <button
    type="button"
    class="head nodrag nopan"
    aria-label="Open {card.kind} {card.label}"
    onclick={() => ui.open(card, null)}
    onpointerenter={() => (ui.hover = card.id)}
    onpointerleave={() => ui.hover === card.id && (ui.hover = null)}
    onfocus={() => (ui.hover = card.id)}
    onblur={() => ui.hover === card.id && (ui.hover = null)}
  >
    <span class="row">
      <span class="kind"><KindIcon kind={card.kind} level={card.level} />{card.kind}</span>
      <span class="label" title={card.label}>{card.label}</span>
      {#if data.mark?.badge}<span class="badge" data-tone={data.mark.tone}>{data.mark.badge}</span>{/if}
      {#if card.complexity}<span class="cx {card.complexity}">{card.complexity}</span>{/if}
      <span class="open">Open<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M6 3.5L10.5 8 6 12.5" /></svg></span>
    </span>
    <span class="sub">
      {#if card.summary}
        <span class="summary" title={card.summary}>{card.summary}</span>
      {:else}
        <span class="summary faint">{card.level === "area" && card.detail ? card.detail : sizeText}</span>
      {/if}
      {#each counts.slice(0, 4) as c (c.category)}
        <span class="count" data-category={c.category}><i aria-hidden="true"></i>{c.text}</span>
      {/each}
    </span>
  </button>
</div>

<style>
  .group {
    --cat-code: var(--syn-fn);
    --cat-test: var(--syn-type);
    --cat-config: var(--syn-string);
    --cat-docs: var(--syn-keyword);
    --cat-infra: var(--syn-macro);
    --cat-data: var(--syn-number);
    box-sizing: border-box;
    width: 100%;
    height: 100%;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--surface) 45%, transparent);
    transition:
      border-color 120ms var(--ease),
      opacity 160ms var(--ease);
  }
  .group.lit {
    border-color: var(--accent-line);
  }
  .group.selected,
  .group.focused,
  .group[data-tone="accent"] {
    border-color: var(--accent);
  }
  .group[data-tone="warn"] { border-color: var(--warn); }
  .group[data-tone="danger"] { border-color: var(--danger); }
  .group.dim {
    opacity: 0.45;
  }
  .head {
    all: unset;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 3px;
    width: 100%;
    height: 56px;
    padding: 10px 14px 0;
    cursor: pointer;
    border-radius: var(--radius-lg) var(--radius-lg) 0 0;
    font-family: var(--font);
    color: var(--text);
  }
  .head:focus-visible {
    box-shadow: var(--focus-ring);
  }
  .row,
  .sub {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .kind {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.6875rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--accent);
    flex: none;
  }
  .label {
    font-size: 0.9375rem;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  .badge {
    font-size: 0.6875rem;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent);
    flex: none;
  }
  .badge[data-tone="warn"] { background: var(--warn-soft); color: var(--warn); }
  .badge[data-tone="danger"] { background: var(--danger-soft); color: var(--danger); }
  .cx {
    font-size: 0.6875rem;
    padding: 0 7px;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    color: var(--muted);
    flex: none;
  }
  .cx.moderate { color: var(--accent); border-color: var(--accent-line); }
  .cx.complex { color: var(--warn); border-color: var(--warn); background: var(--warn-soft); }
  .open {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 2px;
    font-size: var(--text-xs);
    color: var(--faint);
    flex: none;
  }
  .open svg {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .head:hover .open {
    color: var(--accent);
  }
  .sub {
    font-size: var(--text-xs);
    color: var(--muted);
  }
  .summary {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    margin-right: auto;
  }
  .faint {
    color: var(--faint);
  }
  .count {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
    flex: none;
  }
  .count i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--cat-code);
  }
  .count[data-category="test"] i { background: var(--cat-test); }
  .count[data-category="config"] i { background: var(--cat-config); }
  .count[data-category="docs"] i { background: var(--cat-docs); }
  .count[data-category="infra"] i { background: var(--cat-infra); }
  .count[data-category="data"] i { background: var(--cat-data); }

  /* Zoomed out: the name alone, larger. */
  :global(.far) .label {
    font-size: 1.375rem;
  }
  :global(.far) .kind {
    font-size: 0.875rem;
  }
  :global(.far) .sub,
  :global(.far) .open {
    display: none;
  }
  :global(.farther) .label {
    font-size: 1.875rem;
  }
  :global(.far) .head {
    justify-content: center;
    padding-top: 0;
  }
</style>
