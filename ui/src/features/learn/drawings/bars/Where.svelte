<script lang="ts">
  import type { Place } from "../../../../lib/atlas/codebase";
  import Icon from "../../../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../../../lib/atlas/ui/Prose.svelte";
  import type { BarsData, BarsStop } from "../data";
  import Head from "../Head.svelte";
  import { middles, seconds, sum, waited } from "./bars";
  import Legend from "./Legend.svelte";
  import Rows from "./Rows.svelte";

  /** Where the time goes, for each of several ways to start. */
  let { d, own, onshow }: { d: BarsData; own: BarsStop; onshow: (p: Place) => void } = $props();

  let picked = $state(0);
  let chosen = $state<string | null>(null);
  const start = $derived(d.starts[picked]!);
  const totals = $derived(d.starts.map((s) => sum(d.bars, middles(s), waited)));
  const longest = $derived(Math.max(...totals));
  const other = $derived(d.starts.map((s) => sum(d.bars, middles(s), (b) => b.who === "other")));
  const i = $derived(Math.max(0, d.bars.findIndex((b) => b.id === (chosen ?? own.first))));
  const bar = $derived(d.bars[i]!);
  const [middle, low, high] = $derived(start.times[i] ?? [0, 0, 0]);
</script>

<Head title={own.title} text={start.text} />
<div class="starts" role="group" aria-label="Which start">
  {#each d.starts as s, k (s.id)}
    <button type="button" aria-pressed={k === picked} class:on={k === picked} onclick={() => (picked = k)}
      ><span>{s.title}</span><i class="tot"><i class="gfy" style:width="{(100 * other[k]!) / longest}%"></i><i class="cairn" style:width="{(100 * (totals[k]! - other[k]!)) / longest}%"></i></i><strong>{seconds(totals[k]!)}</strong></button
    >
  {/each}
</div>
<Rows {d} times={middles(start)} lit={(b) => b === bar} onpick={(id) => (chosen = id)} />
<div class="told2">
  <p><strong>{bar.title}, {seconds(middle)}.</strong> <Prose text={bar.text} /> <span class="small">Between {seconds(low)} and {seconds(high)} in {start.runs} runs.</span></p>
  {#if bar.at}{@const at = bar.at}<button type="button" class="link" onclick={() => onshow(at)}><Icon n="code" s={14} />See the code</button>{/if}
</div>
<Legend who={d.who} />
