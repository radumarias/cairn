<script lang="ts">
  import type { Codebase } from "../../../../lib/atlas/codebase";
  import Head from "../Head.svelte";
  import type { FormProps } from "./forms";
  import Id from "./Id.svelte";
  import Ln from "./Ln.svelte";

  /** What graphify wrote about the function, field by field, with its links. */
  let { cb, f, onshow }: FormProps & { cb: Codebase } = $props();
  const e = $derived(f.entry);
  let picked = $state(1);
  const call = $derived(e.calls[picked] ?? e.calls[0]);
</script>

<Head title="What graphify wrote down" text="{e.fields.length} fields, and no word on where the function ends." />
<div class="json">
  <p>&#123;</p>
  {#each e.fields as [name, value] (name)}
    <p>
      <span class="k-key">"{name}"</span>: {#if typeof value === "number"}<span class="k-num">{value}</span>{:else}<span class="k-str">"{#if name === "id"}<Id t={value} />{:else if name === "source_location"}<Ln n={value} />{:else}{value}{/if}"</span>{/if}
    </p>
  {/each}
  <p>&#125;</p>
  {#each e.gaps as g (g)}<p class="gap"><span>{g}</span><em>not there</em></p>{/each}
</div>
<div class="ends">
  <div class="end"><strong>{e.callers}</strong><span>callers found</span></div>
  <i class="ar" aria-hidden="true"></i>
  <div class="end me"><Id t={cb.label(f.of)} /></div>
  <i class="ar" aria-hidden="true"></i>
  <div class="end outs">{#each e.calls as c, i (c.name)}<button type="button" class="chip" class:sel={c === call} aria-pressed={c === call} onclick={() => (picked = i)}><code>{c.name}</code></button>{/each}</div>
</div>
{#if call}
  <p class="linksay">
    The link to <code>{call.name}</code> says <Ln n="line {call.at?.span?.start ?? '?'}" /> and {call.confidence === "EXTRACTED" ? "that it was read from the code." : `that it was worked out, with a score of ${call.score}.`}
    {#if call.at}{@const at = call.at}<button type="button" class="link" onclick={() => onshow(at)}>See the line</button>{/if}
  </p>
{/if}
