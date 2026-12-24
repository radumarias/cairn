<script lang="ts">
  import type { Place } from "../../../../lib/atlas/codebase";
  import Icon from "../../../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../../../lib/atlas/ui/Prose.svelte";
  import type { BarsData, BarsStop } from "../data";
  import Head from "../Head.svelte";
  import { faster, middles, seconds, sum, waited } from "./bars";
  import Legend from "./Legend.svelte";
  import Rows from "./Rows.svelte";

  /** Two bars that do the same work, and the time without one of them. */
  let { d, own, onshow }: { d: BarsData; own: BarsStop; onshow: (p: Place) => void } = $props();

  let out = $state(false);
  const start = $derived(d.starts.find((s) => s.id === own.start) ?? d.starts[0]!);
  const old = $derived(middles(start));
  const times = $derived(faster(d.bars, old, out ? 0 : 1, (b) => b.id === own.drop));
  const wait = $derived((t: readonly number[]) => seconds(sum(d.bars, t, waited)));
  const two = $derived([own.drop, own.keep].map((id) => d.bars.find((b) => b.id === id)?.at));
</script>

<Head title={own.title} text={own.text ?? ""} />
<Rows {d} {times} {old} lit={(b) => b.id === own.drop || b.id === own.keep} />
<div class="verdict {out ? 'good' : 'plain'}" aria-live="polite">
  <p>{#if out}<strong>{wait(old)} becomes {wait(times)}.</strong> <Prose text={own.after ?? ""} />{:else}<Prose text={own.before ?? ""} />{/if}</p>
</div>
<div class="ctl">
  <button type="button" class={out ? "ghost" : "btn"} onclick={() => (out = !out)}>{out ? "Put it back" : "Leave out the first one"}</button>
  {#each two as at, i (i)}{#if at}<button type="button" class="link" onclick={() => onshow(at)}><Icon n="code" s={14} />{i ? "The second" : "The first"}</button>{/if}{/each}
</div>
<Legend who={d.who} />
