<script lang="ts">
  import { flowHref } from "../../lib/atlas/address";
  import type { TrailFlow } from "../../lib/atlas/codebase";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import { askOf, matching, sizeOf } from "./flows";

  /** The flows to choose from. Of many, the first are shown, and the others are found by their words. */
  let { flows, now }: { flows: readonly TrailFlow[]; now: TrailFlow } = $props();

  const FIRST = 12;
  let text = $state("");
  let all = $state(false);
  const many = $derived(flows.length > FIRST);
  const searched = $derived(many && text.trim() !== "");
  const shown = $derived(searched ? matching(flows, text) : all || !many ? flows : flows.filter((f, i) => i < FIRST || f === now));
</script>

{#if many}
  <label class="find"><Icon n="search" /><input type="search" bind:value={text} placeholder="Find a flow" aria-label="Find a flow" /></label>
{/if}
<nav class="flowlist" aria-label="Flows">
  {#each shown as f (f.id)}
    <a href={flowHref(f.id)} class:on={f === now} aria-current={f === now ? "true" : undefined}><strong><Prose text={askOf(f)} /></strong><span>{sizeOf(f)}</span></a>
  {/each}
</nav>
{#if !shown.length}
  <p class="small">No flow matches.</p>
{:else if many && !searched}
  <button type="button" class="link" onclick={() => (all = !all)}>{all ? "Show fewer" : `Show all ${flows.length} flows`}</button>
{/if}
