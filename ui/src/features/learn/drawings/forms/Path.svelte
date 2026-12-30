<script lang="ts">
  import type { Codebase } from "../../../../lib/atlas/codebase";
  import Head from "../Head.svelte";
  import { inWords } from "../say";
  import type { FormProps } from "./forms";
  import Id from "./Id.svelte";
  import Ln from "./Ln.svelte";

  /** The place of the function on a learning path, and the question made for it. */
  let { cb, f }: FormProps & { cb: Codebase } = $props();
  const p = $derived(f.path);
  let picked = $state<number | null>(null);
  const right = $derived(picked === p.question.answer);
</script>

<Head>
  {#snippet title()}A tour of <code>{p.title}</code>, {inWords(p.steps.length)} stops{/snippet}
  {#snippet text()}<Id t={cb.label(f.of)} /> is met at stop {p.at + 1}, together with its file.{/snippet}
</Head>
<ol class="tour" style:--rows={Math.ceil(p.steps.length / 2)}>
  {#each p.steps as s, i (s)}
    <li class:here={i === p.at} class:before={i === p.before}>
      <i>{i + 1}</i><code>{s}</code>{#if i === p.before}<span>first, because stop {p.at + 1} leans on it</span>{/if}{#if i === p.at}<span>you meet it here</span>{/if}
    </li>
  {/each}
</ol>
<div class="pquiz">
  <p><strong>The question made for this stop:</strong> which file defines <code>{p.question.of}</code>?</p>
  <div class="picks">
    {#each p.question.options as o, i (o)}<button type="button" class="chip" class:yes={picked === i && right} class:no={picked === i && !right} aria-pressed={picked === i} onclick={() => (picked = i)}><code>{o}</code></button>{/each}
  </div>
  <p class="small" aria-live="polite">
    {#if picked === null}Try it. The graph marks your answer, not a model.{:else if right}Correct. The link says so, on <Ln n="line {p.question.at?.span?.start ?? '?'}" />.{:else}No link from that file to the function. Try another.{/if}
  </p>
</div>
