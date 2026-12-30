<script lang="ts">
  import { stopHref } from "../../lib/atlas/address";
  import type { Codebase } from "../../lib/atlas/codebase";
  import Prose from "../../lib/atlas/ui/Prose.svelte";

  /** The lessons that show a file. */
  let { cb, file }: { cb: Codebase; file: number } = $props();
  const stops = $derived((cb.inTrail.get(file) ?? []).slice(0, 4));
</script>

{#if stops.length}
  <section>
    <h2>In the lessons</h2>
    <ul class="plain">
      {#each stops as id (id)}
        {@const { stop, chapter, index } = cb.stops.get(id)!}
        <li><a href={stopHref(id)}><strong><Prose text={stop.title} /></strong><span>{chapter.title}, stop {index + 1}</span></a></li>
      {/each}
    </ul>
  </section>
{/if}
