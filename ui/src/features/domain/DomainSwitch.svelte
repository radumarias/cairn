<script lang="ts">
  import { untrack } from "svelte";
  import { live } from "../../lib/live";
  import { useWorkspace } from "../../lib/workspace";
  import { VIEW_ID as STRUCTURE } from "../canvas/url";
  import { domains } from "./domains.svelte";

  /** The canvas view the Domain side opens; the Structure side opens the card canvas. */
  const DOMAIN = "domain";
  /** Where the reader last was on the card canvas, so Structure goes back there. */
  let lastStructure = `#/${STRUCTURE}`;

  const ws = useWorkspace();
  $effect(() => {
    const v = live.version;
    untrack(() => domains.ensure(v));
  });

  const onDomain = $derived(ws.view === DOMAIN);
  const onStructure = $derived(ws.view === STRUCTURE);
  // After a failed load the side stays open: the view says why and offers to try again.
  const disabled = $derived(!domains.available && !domains.loading && !domains.error);
  const reason = $derived(domains.reason ?? "");
  const reasonId = "domain-switch-reason";

  $effect(() => {
    if (ws.view !== STRUCTURE) return;
    const remember = () => {
      // A `#/node?id=` fragment keeps whatever view is open, so only the canvas's own fragments are kept.
      if (location.hash === `#/${STRUCTURE}` || location.hash.startsWith(`#/${STRUCTURE}?`)) lastStructure = location.hash;
    };
    remember();
    addEventListener("hashchange", remember);
    return () => removeEventListener("hashchange", remember);
  });

  function go(view: string) {
    if (view === DOMAIN && disabled) return;
    if (view === STRUCTURE && onStructure) return;
    const hash = view === STRUCTURE ? lastStructure : `#/${view}`;
    if (location.hash !== hash) location.hash = hash;
  }

  function onKey(e: KeyboardEvent) {
    if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(e.key)) return;
    e.preventDefault();
    const toDomain = e.key === "End" || ((e.key === "ArrowRight" || e.key === "ArrowDown") && !onDomain);
    const next = toDomain && !disabled ? DOMAIN : STRUCTURE;
    go(next);
    (e.currentTarget as HTMLElement).parentElement?.querySelector<HTMLElement>(`[data-side="${next}"]`)?.focus();
  }
</script>

<div class="lens" role="radiogroup" aria-label="Lens">
  <button
    type="button"
    role="radio"
    data-side={STRUCTURE}
    aria-checked={onStructure}
    tabindex={onDomain ? -1 : 0}
    title="The code as it is laid out: areas, directories, files and symbols"
    onclick={() => go(STRUCTURE)}
    onkeydown={onKey}
  >
    Structure
  </button>
  <button
    type="button"
    role="radio"
    data-side={DOMAIN}
    aria-checked={onDomain}
    aria-disabled={disabled || undefined}
    aria-describedby={disabled ? reasonId : undefined}
    tabindex={onDomain ? 0 : -1}
    title={disabled ? reason : "What the product does: domains and the flows through them, each tied to code"}
    onclick={() => go(DOMAIN)}
    onkeydown={onKey}
  >
    Domain
    {#if domains.view?.status === "stale"}<span class="dot" aria-label="(stale)"></span>{/if}
  </button>
  {#if disabled}
    <span class="tip" id={reasonId} role="tooltip">{reason}</span>
  {/if}
</div>

<style>
  .lens {
    position: relative;
    display: flex;
    gap: 2px;
    padding: 3px;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  button {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: 0.25rem 0.7rem;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--muted);
    font-weight: 500;
    white-space: nowrap;
  }
  button:hover:not([aria-disabled]) { background: var(--surface-2); color: var(--text); }
  button[aria-checked="true"],
  button[aria-checked="true"]:hover { background: var(--accent-soft); color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent-line); }
  button[aria-disabled] { color: var(--faint); cursor: not-allowed; opacity: 0.7; }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--warn); }
  .tip {
    position: absolute;
    top: calc(100% + 8px);
    right: 0;
    z-index: 30;
    width: max-content;
    max-width: 22rem;
    padding: var(--space-2) var(--space-3);
    font-size: var(--text-sm);
    color: var(--text);
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
    opacity: 0;
    pointer-events: none;
    transition: opacity 120ms var(--ease);
  }
  .lens:hover .tip,
  .lens:focus-within .tip { opacity: 1; }
</style>
