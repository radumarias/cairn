<script lang="ts">
  import Head from "../Head.svelte";
  import { inWords, shorter } from "../say";
  import type { FormProps } from "./forms";
  import Id from "./Id.svelte";

  /** The key of the saved lesson. Change a part of it and see whether the lesson is still found. */
  let { f }: FormProps = $props();
  const r = $derived(f.row);
  /** The parts that are different. */
  let off = $state.raw<string[]>([]);
  const flip = (name: string) => (off = off.includes(name) ? off.filter((n) => n !== name) : [...off, name]);
  const cut = (s: string) => shorter(s, 34, 14, 16);
  const only = $derived(off.length === 1 ? r.key.find((k) => k.name === off[0]) : undefined);
</script>

<Head title="Will the saved lesson be found?" text="Click a part of the key to ask for something else." />
<div class="krows">
  {#each r.key as k (k.name)}
    {@const other = off.includes(k.name)}
    <button type="button" class:off={other} aria-pressed={other} title={k.text} onclick={() => flip(k.name)}
      ><span><strong>{k.title}</strong><em>{k.name}</em></span><code>{#if other}{cut(k.other)}{:else if k.name === "slot_id"}<Id t={cut(k.value)} />{:else}{cut(k.value)}{/if}</code><i>{other ? "different" : "the same"}</i></button
    >
  {/each}
</div>
<div class="verdict {off.length ? 'bad' : 'good'}" aria-live="polite">
  <p>
    {#if !off.length}
      <strong>Found.</strong> All {inWords(r.key.length)} parts are the same. The lesson is on your screen in a few milliseconds, and no agent runs.
    {:else}
      <strong>Not found.</strong> {only ? only.text : `${off.length} parts are different.`}
      {only?.name === "content_hash" ? "Cairn knows that there is an older lesson, shows that one, and says so." : "Nothing is saved for this, so your agent is asked."}
    {/if}
  </p>
  {#if off.length}<button type="button" class="link" onclick={() => (off = [])}>The same as before</button>{/if}
</div>
<p class="small">The text of the row is {r.bytes} characters of JSON: the {inWords(f.answer.kept.length)} sentences and their lines.</p>
