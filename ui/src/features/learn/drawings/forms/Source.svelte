<script lang="ts">
  import type { Codebase } from "../../../../lib/atlas/codebase";
  import Head from "../Head.svelte";
  import { inWords } from "../say";
  import type { FormProps } from "./forms";
  import Id from "./Id.svelte";
  import Listing from "./Listing.svelte";

  /** The text of the function, and what one can ask it. */
  let { cb, f, onshow }: FormProps & { cb: Codebase } = $props();
  let picked = $state<number | null>(null);
  const ask = $derived(picked === null ? undefined : f.source.asks[picked]);
  const line = $derived(ask?.line?.span?.start);
  const can = $derived(f.source.asks.filter((a) => a.line).length);
</script>

<Head text={f.source.text}>{#snippet title()}<Id t={cb.label(f.of)} />, as it stands in the file{/snippet}</Head>
<Listing {cb} of={f.of} lit={line ? [line] : []} online={(n) => onshow({ file: f.of.file, span: { start: n, end: n } })} />
<div class="askit">
  <p>Ask the text something:</p>
  <div class="picks">{#each f.source.asks as a, i (a.question)}<button type="button" class="chip" class:sel={picked === i} aria-pressed={picked === i} onclick={() => (picked = i)}>{a.question}</button>{/each}</div>
  <p class="reply" class:no={ask && !ask.line} class:yes={ask?.line} aria-live="polite">{ask ? ask.answer.replace("{line}", String(line ?? "?")) : `It can answer ${inWords(can)} of these ${inWords(f.source.asks.length)}.`}</p>
</div>
