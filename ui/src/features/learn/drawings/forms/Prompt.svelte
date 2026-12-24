<script lang="ts">
  import type { Codebase } from "../../../../lib/atlas/codebase";
  import Head from "../Head.svelte";
  import { opening } from "../say";
  import { splitLines, WHO, type FormProps } from "./forms";
  import Id from "./Id.svelte";
  import Legend from "./Legend.svelte";
  import Listing from "./Listing.svelte";
  import Ln from "./Ln.svelte";

  /** The message that the agent gets, all of it. */
  let { cb, f, onshow }: FormProps & { cb: Codebase } = $props();
  const m = $derived(f.prompt);
  // A blank at the edge of a block would be dropped.
  const SPACE = " ";
  /** The long text that is open. */
  let full = $state<string | null>(null);
  const long = (s: string) => s.length > 150;
  const toggle = (id: string) => (full = full === id ? null : id);
</script>

{#snippet text(id: string, value: string, most: number)}{full === id || !long(value) ? value : opening(value, most)}{#if long(value)}{SPACE}<button type="button" class="link" aria-expanded={full === id} onclick={() => toggle(id)}>{full === id ? "less" : "more"}</button>{/if}{/snippet}

<Head title="Everything your agent gets to see" text="One message of about {Math.round(m.size / 100) * 100} characters. The colour says who found out what." />
<div class="msg">
  <section class="rules">
    <h4>The rules</h4>
    <ol>{#each m.rules as r, i (i)}<li>{@render text(`rule ${i}`, r, 120)}</li>{/each}</ol>
  </section>
  <section class="block">
    <p class="fence">BEGIN FACTS</p>
    {#each m.facts as x (x.name)}
      {@const lines = splitLines(x.value)}
      <p class="fact w-{WHO[x.from]}"><span>- {x.name}:</span>{SPACE}{#if x.name === "name"}<Id t={x.value} />{:else if lines}{lines[0]}<Ln n={lines[1]} />{:else}{@render text(x.name, x.value, 130)}{/if}</p>
    {/each}
    <p class="fence">END FACTS</p>
  </section>
  <section class="block">
    <p class="fence">BEGIN SOURCE {f.of.file} lines <Ln n="{f.of.span?.start}-{f.of.span?.end}" /></p>
    <Listing {cb} of={f.of} small online={(n) => onshow({ file: f.of.file, span: { start: n, end: n } })} />
    <p class="fence">END SOURCE</p>
  </section>
</div>
<Legend who={f.who} />
