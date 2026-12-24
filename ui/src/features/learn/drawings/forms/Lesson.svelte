<script lang="ts">
  import type { Codebase } from "../../../../lib/atlas/codebase";
  import Icon from "../../../../lib/atlas/ui/Icon.svelte";
  import Head from "../Head.svelte";
  import Cite from "./Cite.svelte";
  import type { FormProps } from "./forms";
  import Id from "./Id.svelte";
  import Listing from "./Listing.svelte";

  /** The lesson as a reader gets it, and what an edit of the code does to it. */
  let { cb, f, onshow }: FormProps & { cb: Codebase } = $props();
  const sentences = $derived(f.answer.kept.flatMap((i) => f.answer.sentences[i] ?? []));
  const line = $derived(f.lesson.edit.at?.span?.start ?? f.of.span?.start ?? 1);

  let edited = $state(false);
  let again = $state(false);
  let calls = $state(1);
  /** The sentence under the pointer. */
  let hot = $state<number | null>(null);
  const stale = $derived(edited && !again);
  const lit = $derived(hot === null ? [] : (sentences[hot]?.lines ?? []).flatMap((at) => at?.span?.start ?? []));

  function edit(on: boolean) {
    edited = on;
    again = false;
  }
</script>

<Head title="What you read" text={stale ? "One line is different, so the lesson was written for other code." : again ? "Written again, for the code as it is now. The old lesson stays in the table." : "Hover over a citation, or click it."} />
<div class="last">
  <article class="lcard" class:stale>
    <h4><Id t={cb.label(f.of)} /></h4>
    {#if stale}<p class="badge2"><Icon n="warn" s={14} />The code changed after this was written.</p>{/if}
    {#each sentences as s, i (i)}
      <p onpointerenter={() => (hot = i)} onpointerleave={() => (hot = null)}>{s.text} <span class="cites">{#each s.lines as at, k (k)}<Cite {cb} {at} on={hot === i} {onshow} />{/each}</span></p>
    {/each}
  </article>
  <Listing {cb} of={f.of} small {lit} edit={edited ? { line, text: f.lesson.edit.text } : null} online={(n) => onshow({ file: f.of.file, span: { start: n, end: n } })} />
</div>
<div class="ctl">
  {#if !edited}
    <button type="button" class="btn" onclick={() => edit(true)}>Edit line {line}</button>
  {:else}
    {#if stale}
      <button
        type="button"
        class="btn"
        onclick={() => {
          again = true;
          calls++;
        }}>Write it again</button
      >
    {/if}
    <button type="button" class="ghost" onclick={() => edit(false)}>Undo the edit</button>
  {/if}
  <p class="count" aria-live="polite">Agent calls so far: <strong>{calls}</strong></p>
</div>
