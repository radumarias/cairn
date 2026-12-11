<script lang="ts">
  import { NarrationSlot } from "../../lib/narration";
  import type { Node, Step } from "./api";

  // The lesson of one step: the narration of the step's slot, written by the
  // local agent with a citation on every sentence. With no agent (or none that
  // cited the code) it shows what the graph knows of the step's nodes.
  let {
    pathId,
    step,
    nodes = {},
    oncite,
    onclose,
  }: {
    pathId: string;
    step: Step;
    nodes?: Record<string, Node>;
    /** Return true when the player's own code view shows the cited line. */
    oncite?: (c: { file: string; line: number }) => boolean | void;
    onclose?: () => void;
  } = $props();
  const shown = $derived(step.focus.map((id) => nodes[id]).filter((n): n is Node => !!n));
</script>

<div class="lesson" data-path={pathId} data-step={step.id}>
  <!-- The step names its slot (required by the contract), so two steps about the same node share one narration. -->
  <NarrationSlot kind={step.slot.kind} id={step.slot.id} {oncite} {onclose}>
    {#snippet heading()}
      {#if shown.length}<h4 class="about" data-testid="lesson-about">{shown.map((n) => n.label).join(", ")}</h4>{/if}
    {/snippet}
    {#snippet fallbackView()}
      {#each shown as n (n.id)}
        <article>
          <h4>{n.label}</h4>
          {#if n.signature}<pre class="sig"><code>{n.signature}</code></pre>{/if}
          {#if n.doc}
            <p>{n.doc}</p>
          {:else if n.summary}
            <p>{n.summary.text}</p>
          {:else}
            <p class="muted">Nothing is written about this yet.</p>
          {/if}
        </article>
      {:else}
        <p class="muted">This step names no node.</p>
      {/each}
    {/snippet}
  </NarrationSlot>
</div>

<style>
  .lesson :global(.slot) { display: grid; gap: var(--space-3); margin: 0; }
  article { margin: 0; }
  .about { margin-bottom: 0; color: var(--muted); }
  h4 { margin: 0 0 var(--space-1); font-family: var(--mono); font-size: var(--text-sm); }
  p { margin: 0; overflow-wrap: anywhere; }
  .sig { margin: 0 0 var(--space-1); padding: var(--space-2); background: var(--bg); border: 1px solid var(--border); border-radius: var(--radius); overflow-x: auto; font-size: var(--text-sm); }
</style>
