<script lang="ts">
  import type { Bar, BarsData } from "../data";
  import { seconds, sum, waited } from "./bars";

  /** The bars, each beginning where the one before it ends. */
  interface Props {
    d: BarsData;
    times: readonly number[];
    /** The times before a change; what is gone stays as an outline. */
    old?: readonly number[];
    /** The bars that stand out. */
    lit: (b: Bar) => boolean;
    onpick?: (id: string) => void;
    /** The time at the right edge. */
    most?: number;
  }
  let { d, times, old, lit, onpick, most }: Props = $props();

  const total = $derived(sum(d.bars, times, waited));
  const edge = $derived(most ?? Math.max(total + sum(d.bars, times, (b) => !waited(b)), old ? sum(d.bars, old, waited) : 0) * 1.02);
  const part = $derived((ms: number) => `${(100 * ms) / edge}%`);
  const starts = $derived(d.bars.map((_, i) => times.slice(0, i).reduce((a, b) => a + b, 0)));
  const first = $derived(d.bars.findIndex((b) => !waited(b)));
  const CLASS = { other: "gfy", own: "cairn", later: "bg" };
</script>

{#snippet row(b: Bar, i: number)}
  {@const ms = times[i] ?? 0}
  <span class="bt">{b.title}</span><span class="track"
    >{#if old && old[i] !== ms}<i class="ghost2" style:left={part(starts[i]!)} style:width={part(old[i]!)}></i>{/if}<i class="b {CLASS[b.who]}" style:left={part(starts[i]!)} style:width={part(ms)}></i></span
  ><span class="bms">{ms ? seconds(ms) : "0"}</span>
{/snippet}

<div class="bars2">
  {#each d.bars as b, i (b.id)}
    {#if i === first}<p class="printed"><span>{d.done.replace("{t}", seconds(total))}</span></p>{/if}
    {#if onpick}
      <button type="button" class="br {lit(b) ? 'on' : 'off'}" aria-pressed={lit(b)} onclick={() => onpick(b.id)}>{@render row(b, i)}</button>
    {:else}
      <div class="br" class:on={lit(b)}>{@render row(b, i)}</div>
    {/if}
  {/each}
</div>
