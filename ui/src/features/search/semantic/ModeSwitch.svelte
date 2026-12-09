<script lang="ts">
  import type { Availability } from "./agent";

  let {
    mode = $bindable("fuzzy"),
    availability,
    onchange,
  }: { mode: "fuzzy" | "semantic"; availability: Availability | null; onchange?: () => void } = $props();

  const ready = $derived(availability?.ready === true);
  const why = $derived(availability && !availability.ready ? availability.reason : "");

  function pick(m: "fuzzy" | "semantic") {
    if (m === "semantic" && !ready) return;
    if (mode === m) return;
    mode = m;
    onchange?.();
  }
</script>

<div class="switch" role="group" aria-label="Search mode">
  <button type="button" aria-pressed={mode === "fuzzy"} onclick={() => pick("fuzzy")}>Fuzzy</button>
  <button
    type="button"
    aria-pressed={mode === "semantic"}
    aria-disabled={!ready}
    aria-describedby={why ? "semantic-why" : undefined}
    class:off={!ready}
    title={why || "Rank results by meaning with your local agent"}
    onclick={() => pick("semantic")}
  >
    Semantic
  </button>
</div>
{#if why}
  <p id="semantic-why" class="why" data-testid="semantic-why">Semantic is off: {why}</p>
{/if}

<style>
  .switch {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 0.5rem;
  }
  button {
    padding: 0.25rem 0.75rem;
    border: 0;
    border-radius: 0.375rem;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 0.8125rem;
    cursor: pointer;
  }
  button:hover:not(.off) { color: var(--text); }
  button[aria-pressed="true"] { background: var(--accent-soft); color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent-line); }
  button.off { color: var(--faint); cursor: not-allowed; }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .why {
    margin: 0;
    padding: 0.5rem 0.75rem;
    flex-basis: 100%;
    font-size: 0.8125rem;
    color: var(--warn);
    background: var(--warn-soft);
    border-radius: 0.5rem;
  }
</style>
