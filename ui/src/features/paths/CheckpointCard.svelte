<script lang="ts">
  import { confidenceLabel, question } from "./checkpoint";
  import type { Checkpoint } from "./api";
  import type { Player } from "./playerState.svelte";

  let { player, cp }: { player: Player; cp: Checkpoint } = $props();
  const result = $derived(player.result);
  const chosen = $derived(player.chosen);
  const single = $derived(cp.expected.length === 1);
</script>

<form class="check" aria-label="Checkpoint" onsubmit={(e) => { e.preventDefault(); void player.submit(); }}>
  <h3>Check yourself</h3>
  <p class="q">{question(cp, player.label(cp.subject))}</p>
  <p class="hint">
    {single ? "Press a number (1 to 9) to choose" : "Press numbers (1 to 9) to choose every one that applies"}, then Enter to check.
  </p>
  <ul>
    {#each cp.choices as id, n (id)}
      {@const right = result?.expected.includes(id) ?? false}
      <li>
        <button
          type="button"
          aria-pressed={chosen.includes(id)}
          disabled={!!result}
          class:picked={chosen.includes(id)}
          class:right={!!result && right}
          class:wrong={!!result && !right && chosen.includes(id)}
          onclick={() => player.choose(n)}
        >
          {#if n < 9}<kbd>{n + 1}</kbd>{/if}
          <span class="l">{player.label(id)}</span>
          {#if result && right}<span class="tag">right answer</span>{/if}
        </button>
      </li>
    {/each}
  </ul>

  {#if result}
    <div class="verdict" class:ok={result.correct} role="status" data-testid="verdict">
      <p><strong>{result.correct ? "Correct." : "Not quite."}</strong> The graph says:</p>
      <ul class="edges">
        {#each result.edges as e, i (i)}
          <li>
            <span class="l">{player.label(e.source)} {e.relation} {player.label(e.target)}</span>
            <span class="chip" class:inferred={e.confidence === "INFERRED"} class:ambiguous={e.confidence === "AMBIGUOUS"}>{confidenceLabel(e)}</span>
            {#if e.file}<code class="at">{e.file}{e.line ? `:${e.line}` : ""}</code>{/if}
          </li>
        {/each}
      </ul>
    </div>
    {#if !result.correct}<button type="button" onclick={() => player.retry()}><kbd>r</kbd> Try again</button>{/if}
  {:else}
    <button type="submit" class="primary" disabled={!chosen.length || player.answering}>Check answer</button>
  {/if}
</form>

<style>
  .check { padding-top: var(--space-3); border-top: 1px solid var(--border); }
  h3 { font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.07em; color: var(--muted); margin: 0 0 var(--space-2); }
  .q { font-weight: 600; margin: 0 0 var(--space-1); }
  .hint { color: var(--muted); font-size: var(--text-xs); margin: 0 0 var(--space-2); }
  ul { list-style: none; margin: 0 0 var(--space-3); padding: 0; display: grid; gap: 4px; }
  li > button { display: flex; width: 100%; align-items: center; gap: var(--space-2); text-align: left; padding: 0.4rem var(--space-2); border: 1px solid var(--border); border-radius: var(--radius); background: var(--bg); cursor: pointer; color: inherit; }
  li > button:hover:not(:disabled) { border-color: var(--border-strong); }
  button:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  button.picked { border-color: var(--accent-line); background: var(--accent-soft); }
  button.right { border-color: var(--accent); background: var(--accent-soft); }
  button.wrong { border-color: var(--danger); background: var(--danger-soft); }
  kbd { font-family: var(--mono); font-size: var(--text-xs); border: 1px solid var(--border-strong); border-radius: 4px; padding: 0 0.35rem; color: var(--muted); }
  .l { font-family: var(--mono); font-size: var(--text-sm); overflow-wrap: anywhere; }
  .tag { margin-left: auto; font-size: var(--text-xs); color: var(--accent); }
  .verdict { border: 1px solid var(--danger); background: var(--danger-soft); border-radius: var(--radius); padding: var(--space-2) var(--space-3); margin-bottom: var(--space-2); }
  .verdict.ok { border-color: var(--accent-line); background: var(--accent-soft); }
  .verdict p { margin: 0 0 var(--space-1); }
  .edges { margin: 0; }
  .edges li { display: flex; flex-wrap: wrap; gap: var(--space-2); align-items: baseline; }
  .at { font-size: var(--text-xs); color: var(--muted); }
  .chip { font-family: var(--mono); font-size: 0.6875rem; padding: 0 0.4rem; border-radius: 4px; border: 1px solid var(--border-strong); color: var(--muted); }
  .chip.inferred { color: var(--warn); border-color: var(--warn); }
  .chip.ambiguous { color: var(--danger); border-color: var(--danger); }
  .primary { background: var(--accent); color: var(--accent-text); border-color: var(--accent); }
  .primary:disabled { opacity: 0.5; }
</style>
