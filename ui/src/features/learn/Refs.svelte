<script lang="ts">
  import { samePlace, type Codebase, type Place, type Stop } from "../../lib/atlas/codebase";
  import Prose from "../../lib/atlas/ui/Prose.svelte";

  /** The places in the code that a lesson is about, with the numbers it gives them. */
  interface Props {
    cb: Codebase;
    stop: Stop;
    /** The place that is shown now. */
    now: Place | null;
    onshow: (place: Place) => void;
  }
  let { cb, stop, now, onshow }: Props = $props();
  const rows = $derived([
    ...stop.parts.map((place, i) => ({ place, n: i + 1 })),
    ...stop.code.filter((c) => !stop.parts.some((p) => samePlace(p, c))).map((place) => ({ place, n: 0 })),
  ]);
</script>

{#if rows.length}
  <section class="refs">
    <h2>In the code</h2>
    <ol>
      {#each rows as { place, n }, i (i)}
        {@const symbol = cb.symbol(place.node)}
        {@const file = cb.file(place.file)}
        <li>
          <button type="button" class:on={now && samePlace(now, place)} onclick={() => onshow(place)}
            ><span class="pin" class:none={!n}>{n || ""}</span><span class="rt"><code>{symbol?.full ?? file?.short ?? place.file}</code>{#if place.note}<span><Prose text={place.note} /></span>{/if}</span><span class="rl"
              >{symbol ? file?.tile : ""}{place.span ? `:${place.span.start}` : ""}</span
            ></button
          >
        </li>
      {/each}
    </ol>
  </section>
{/if}
