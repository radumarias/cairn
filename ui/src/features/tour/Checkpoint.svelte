<script lang="ts">
  import type { Checkpoint, Step } from "./api";
  import { confidenceLabel, question, type Tour } from "./tour.svelte";

  let { tour, step, checkpoint, label }: { tour: Tour; step: Step; checkpoint: Checkpoint; label: (id: string) => string } = $props();
  const result = $derived(tour.results[step.id]);
  const chosen = $derived(tour.answers[step.id] ?? []);
  const single = $derived(checkpoint.expected.length === 1);
  const text = $derived(question(checkpoint, label(checkpoint.subject)));

  function toggle(id: string) {
    if (result) return;
    tour.choose(step.id, single ? [id] : chosen.includes(id) ? chosen.filter((x) => x !== id) : [...chosen, id]);
  }
</script>

<form class="check" aria-labelledby="q-{step.id}" onsubmit={(e) => { e.preventDefault(); void tour.answer(step.id); }}>
  <h4>Check yourself</h4>
  <p id="q-{step.id}" class="q">{text}</p>
  {#if !single}<p class="hint">Choose every one that applies.</p>{/if}
  <ul>
    {#each checkpoint.choices as id (id)}
      {@const isExpected = result?.expected.includes(id) ?? false}
      <li>
        <label class:picked={chosen.includes(id)} class:right={result && isExpected} class:wrong={result && !isExpected && chosen.includes(id)}>
          <input type={single ? "radio" : "checkbox"} name="a-{step.id}" checked={chosen.includes(id)} disabled={!!result} onchange={() => toggle(id)} />
          <span class="l">{label(id)}</span>
          {#if result && isExpected}<span class="tag ok">right answer</span>{/if}
        </label>
      </li>
    {/each}
  </ul>

  {#if result}
    <div class="verdict" class:ok={result.correct} role="status" data-testid="verdict">
      <p><strong>{result.correct ? "Correct." : "Not quite."}</strong> The graph says:</p>
      <ul class="edges">
        {#each result.edges as e (`${e.source}|${e.relation}|${e.target}|${e.file}:${e.line}`)}
          <li>
            <span class="l">{label(e.source)} {e.relation} {label(e.target)}</span>
            <span class="chip" class:inferred={e.confidence === "INFERRED"} class:ambiguous={e.confidence === "AMBIGUOUS"}>{confidenceLabel(e)}</span>
            {#if e.file}<code class="at">{e.file}{e.line ? `:${e.line}` : ""}</code>{/if}
          </li>
        {/each}
      </ul>
    </div>
    {#if !result.correct}
      <button type="button" onclick={() => tour.choose(step.id, [])}>Try again</button>
    {/if}
  {:else}
    <button type="submit" class="primary" disabled={!chosen.length || tour.answering}>Check answer</button>
  {/if}
</form>

<style>
  .check { margin-top: var(--space-4); padding-top: var(--space-3); border-top: 1px solid var(--border); }
  h4 { font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.07em; color: var(--muted); margin: 0 0 var(--space-2); }
  .q { font-weight: 600; margin: 0 0 var(--space-2); }
  .hint { color: var(--muted); font-size: var(--text-xs); margin: 0 0 var(--space-2); }
  ul { list-style: none; margin: 0 0 var(--space-3); padding: 0; display: grid; gap: 4px; }
  label { display: flex; align-items: center; gap: var(--space-2); padding: 0.4rem var(--space-2); border: 1px solid var(--border); border-radius: var(--radius); background: var(--bg); cursor: pointer; }
  label:hover { border-color: var(--border-strong); }
  label:has(input:focus-visible) { box-shadow: var(--focus-ring); }
  label.picked { border-color: var(--accent-line); background: var(--accent-soft); }
  label.right { border-color: var(--accent); background: var(--accent-soft); }
  label.wrong { border-color: var(--danger); background: var(--danger-soft); }
  input { accent-color: var(--accent); }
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
