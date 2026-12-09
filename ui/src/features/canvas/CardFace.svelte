<script lang="ts">
  import type { CardMark } from "./hooks.svelte";
  import KindIcon from "./KindIcon.svelte";
  import { countLine, isMore, type Card } from "./model";
  import { useCanvasUi } from "./ui.svelte";

  interface Props {
    card: Card;
    /** The container the card sits in, if any. */
    container: Card | null;
    mark: CardMark | null;
  }
  let { card, container, mark }: Props = $props();
  const ui = useCanvasUi();

  const more = $derived(isMore(card));
  /** Inside a container a card is a chip: kind, name and one fact; the summary is in its tooltip. */
  const compact = $derived(container !== null);
  const code = $derived(card.level === "symbol" || card.level === "file");
  const counts = $derived(countLine(card));
  const selected = $derived(card.node !== null && card.node === ui.selection);
  const action = $derived(
    more ? "Show all" : card.children > 0 ? "Open" : card.node ? "Select" : "Open",
  );
  /** The card's size when nothing better is known: its children, by what they are. */
  const sizeText = $derived.by(() => {
    const n = card.children;
    if (n === 0 || card.level === "area") return "";
    const noun = card.level === "file" ? "symbol" : "item";
    return `${n} ${noun}${n === 1 ? "" : "s"}`;
  });
</script>

<button
  type="button"
  class="card nodrag nopan"
  class:more
  class:compact
  class:selected
  class:lit={ui.lit(card.id) && ui.hover !== card.id}
  class:hovered={ui.hover === card.id}
  class:dim={ui.dim(card.id) || mark?.dim}
  class:focused={ui.focused.has(card.id)}
  data-tone={mark?.tone}
  data-card={card.id}
  data-kind={card.kind}
  aria-label="{action} {card.kind} {card.label}"
  title={compact && !more ? [card.label, card.summary ?? card.detail].filter(Boolean).join("\n") : undefined}
  aria-current={selected ? "true" : undefined}
  onclick={() => ui.open(card, container)}
  onpointerenter={() => (ui.hover = card.id)}
  onpointerleave={() => ui.hover === card.id && (ui.hover = null)}
  onfocus={() => (ui.hover = card.id)}
  onblur={() => ui.hover === card.id && (ui.hover = null)}
>
  {#if more}
    <span class="more-label">{card.label}</span>
    {#if !compact}
      <span class="more-names">
        {card.folded!.slice(0, 3).map((c) => c.label).join(", ")}{card.folded!.length > 3 ? ", …" : ""}
      </span>
    {/if}
    <span class="more-hint">Show all</span>
  {:else if compact}
    <span class="name" class:code title={card.label}>{card.label}</span>
    <span class="chip-meta">
      <span class="kind"><KindIcon kind={card.kind} level={card.level} />{card.kind}</span>
      {#if card.complexity}<span class="dot {card.complexity}" title="Complexity: {card.complexity}"></span>{/if}
      {#if sizeText}<span class="size">{sizeText}</span>{/if}
    </span>
  {:else}
    <span class="top">
      <span class="kind"><KindIcon kind={card.kind} level={card.level} />{card.kind}</span>
      {#if mark?.badge}
        <span class="badge" data-tone={mark.tone}>{mark.badge}</span>
      {/if}
      {#if card.complexity}
        <span class="cx {card.complexity}" title="Complexity: {card.complexity}">
          <span class="bars" aria-hidden="true"><i></i><i></i><i></i></span>{card.complexity}
        </span>
      {/if}
    </span>
    <span class="name" class:code title={card.label}>{card.label}</span>
    {#if card.summary}
      <span class="summary">{card.summary}</span>
    {:else if card.detail}
      <span class="detail" class:code={card.level === "symbol" || card.level === "file"} title={card.detail}>{card.detail}</span>
    {:else}
      <span class="detail"></span>
    {/if}
    <span class="foot">
      {#if counts.length}
        <span class="counts">
          {#each counts.slice(0, 3) as c (c.category)}
            <span class="count" data-category={c.category}><i aria-hidden="true"></i>{c.text}</span>
          {/each}
        </span>
      {:else if sizeText}
        <span class="size">{sizeText}</span>
      {:else}
        <span></span>
      {/if}
      {#if card.children > 0}
        <svg class="chev" viewBox="0 0 16 16" aria-hidden="true"><path d="M6 3.5L10.5 8 6 12.5" /></svg>
      {/if}
    </span>
  {/if}
</button>

<style>
  .card {
    --cat-code: var(--syn-fn);
    --cat-test: var(--syn-type);
    --cat-config: var(--syn-string);
    --cat-docs: var(--syn-keyword);
    --cat-infra: var(--syn-macro);
    --cat-data: var(--syn-number);
    all: unset;
    box-sizing: border-box;
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 12px 14px 10px;
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    color: var(--text);
    font-family: var(--font);
    cursor: pointer;
    transition:
      border-color 120ms var(--ease),
      background 120ms var(--ease),
      opacity 160ms var(--ease),
      box-shadow 120ms var(--ease);
  }
  .card:hover,
  .card.hovered {
    background: var(--surface-3);
    border-color: var(--accent-line);
  }
  .card:focus-visible {
    box-shadow: var(--focus-ring);
  }
  .card.lit {
    border-color: var(--accent-line);
  }
  .card.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent), 0 0 0 5px var(--accent-soft);
  }
  .card.focused {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }
  .card[data-tone="accent"] { border-color: var(--accent); }
  .card[data-tone="warn"] { border-color: var(--warn); }
  .card[data-tone="danger"] { border-color: var(--danger); }
  .card.dim {
    opacity: 0.32;
  }

  .top {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 18px;
  }
  .kind {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.6875rem;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
    margin-right: auto;
    white-space: nowrap;
    overflow: hidden;
  }
  .card[data-kind="area"] .kind,
  .card[data-kind="package"] .kind,
  .card[data-kind="module"] .kind {
    color: var(--accent);
  }
  .badge {
    font-size: 0.6875rem;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .badge[data-tone="warn"] { background: var(--warn-soft); color: var(--warn); }
  .badge[data-tone="danger"] { background: var(--danger-soft); color: var(--danger); }
  .badge[data-tone="muted"] { background: var(--surface-3); color: var(--muted); }

  .cx {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.6875rem;
    padding: 1px 7px 1px 6px;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    color: var(--muted);
  }
  .bars {
    display: inline-flex;
    align-items: flex-end;
    gap: 1.5px;
    height: 9px;
  }
  .bars i {
    width: 2.5px;
    border-radius: 1px;
    background: var(--border-strong);
  }
  .bars i:nth-child(1) { height: 4px; }
  .bars i:nth-child(2) { height: 6.5px; }
  .bars i:nth-child(3) { height: 9px; }
  .cx.simple .bars i:nth-child(1),
  .cx.moderate .bars i:nth-child(-n + 2),
  .cx.complex .bars i {
    background: currentColor;
  }
  .cx.moderate {
    color: var(--accent);
    border-color: var(--accent-line);
  }
  .cx.complex {
    color: var(--warn);
    border-color: var(--warn);
    background: var(--warn-soft);
  }

  .name {
    font-size: 1rem;
    font-weight: 600;
    line-height: 1.3;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .name.code {
    font-family: var(--mono);
    font-size: 0.9375rem;
  }
  .summary,
  .detail {
    font-size: var(--text-sm);
    line-height: 1.4;
    color: var(--muted);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    min-height: 2.8em;
    max-height: 2.8em;
    flex: none;
  }
  .detail {
    color: var(--faint);
  }
  .detail.code {
    font-family: var(--mono);
    font-size: 0.6875rem;
    word-break: break-all;
  }
  .foot {
    margin-top: auto;
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 0.6875rem;
    color: var(--muted);
    min-height: 16px;
  }
  .counts {
    display: flex;
    gap: 10px;
    overflow: hidden;
    margin-right: auto;
  }
  .count {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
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
  .size {
    margin-right: auto;
  }
  .chev {
    margin-left: auto;
    width: 14px;
    height: 14px;
    fill: none;
    stroke: var(--faint);
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .card:hover .chev {
    stroke: var(--accent);
  }

  .card.compact {
    padding: 8px 12px;
    gap: 3px;
    justify-content: center;
  }
  .compact .name {
    font-size: 0.875rem;
  }
  .compact .name.code {
    font-size: 0.8125rem;
  }
  .chip-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: 0.6875rem;
    color: var(--faint);
  }
  .chip-meta .kind {
    margin-right: 0;
  }
  .chip-meta .size {
    margin-left: auto;
    white-space: nowrap;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    border: 1px solid var(--muted);
    flex: none;
  }
  .dot.moderate { background: var(--accent); border-color: var(--accent); }
  .dot.complex { background: var(--warn); border-color: var(--warn); }
  .card.more {
    background: var(--surface);
    border-style: dashed;
    border-color: var(--accent-line);
    justify-content: center;
    gap: 6px;
  }
  .more-label {
    font-size: 1rem;
    font-weight: 600;
    color: var(--accent);
  }
  .more-names {
    font-size: var(--text-xs);
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .more-hint {
    font-size: 0.6875rem;
    color: var(--faint);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .compact.more {
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
  }
  .compact .more-label {
    font-size: 0.875rem;
  }

  /* Zoomed out: fewer, larger words. */
  :global(.far) .card .name,
  :global(.far) .card .name.code {
    font-size: 1.375rem;
  }
  :global(.far) .card .kind {
    font-size: 0.875rem;
  }
  :global(.far) .card .summary,
  :global(.far) .card .detail {
    font-size: 1rem;
    -webkit-line-clamp: 1;
    line-clamp: 1;
    min-height: 1.4em;
    max-height: 1.4em;
  }
  :global(.far) .card .foot {
    display: none;
  }
  :global(.far) .card.compact .name,
  :global(.far) .card.compact .name.code {
    font-size: 1.25rem;
  }
  :global(.far) .card.compact .chip-meta {
    display: none;
  }
  :global(.far) .more-names {
    display: none;
  }
  :global(.far) .more-label {
    font-size: 1.375rem;
  }
  :global(.farther) .card .name,
  :global(.farther) .card .name.code,
  :global(.farther) .more-label {
    font-size: 1.875rem;
    white-space: normal;
    line-height: 1.15;
  }
  :global(.farther) .card .top,
  :global(.farther) .card .summary,
  :global(.farther) .card .detail,
  :global(.farther) .more-hint {
    display: none;
  }
  :global(.farther) .card {
    justify-content: center;
  }
</style>
