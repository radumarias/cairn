<script lang="ts">
  import Seg from "../../../../lib/atlas/ui/Seg.svelte";
  import type { Bar, BarsData, BarsStop } from "../data";
  import Head from "../Head.svelte";
  import { faster, middles, seconds, sum, waited } from "./bars";
  import Legend from "./Legend.svelte";
  import Rows from "./Rows.svelte";

  /** Amdahl's law with real numbers: when one bar gets shorter, the others stay as they are. */
  let { d, own }: { d: BarsData; own: BarsStop } = $props();

  const OWN = "own";
  let started = $state<string | null>(null);
  let chosen = $state<string | null>(null);
  let factor = $state<"1" | "2" | "10" | "0">("2");
  const start = $derived(d.starts.find((s) => s.id === (started ?? own.start)) ?? d.starts[0]!);
  const picked = $derived(chosen ?? own.first ?? OWN);
  const all = $derived(picked === OWN);
  const old = $derived(middles(start));
  const hit = $derived((b: Bar) => (all ? b.who === "own" : b.id === picked));
  const times = $derived(faster(d.bars, old, Number(factor), hit));
  const before = $derived(sum(d.bars, old, waited));
  const after = $derived(sum(d.bars, times, waited));
  const part = $derived(sum(d.bars, old, (b) => hit(b) && waited(b)));
  /** As many times as fast as it can ever get this way. */
  const best = $derived(before / (before - part));
  const name = $derived(all ? own.own : d.bars.find((b) => b.id === picked)?.title);
</script>

<Head title={own.title} text={own.text ?? ""}>
  <Seg small label="Which start" value={start.id} options={d.starts.map((s) => ({ value: s.id, title: s.title }))} onchange={(v) => (started = v)} />
</Head>
<div class="ctl whatif">
  <button type="button" class="chip" class:sel={all} aria-pressed={all} onclick={() => (chosen = all ? (own.first ?? null) : OWN)}>{own.own}</button>
  <Seg small label="How much faster" value={factor} options={[{ value: "1", title: "As it is" }, { value: "2", title: "Twice" }, { value: "10", title: "Ten times" }, { value: "0", title: "Free" }]} onchange={(v) => (factor = v)} />
</div>
<Rows {d} {times} {old} lit={hit} onpick={(id) => (chosen = id)} most={(before + sum(d.bars, old, (b) => !waited(b))) * 1.02} />
<div class="verdict {before / after > 1.25 ? 'good' : 'plain'}" aria-live="polite">
  <p>
    {#if !part}
      <strong>Nobody waits for that step.</strong> It runs after the address is printed, so making it faster changes nothing you see.
    {:else if factor === "1"}
      <strong>{seconds(before)}, as measured.</strong> {name} {all ? "take" : "takes"} {Math.round((100 * part) / before)} percent of it.
    {:else}
      <strong>{seconds(before)} becomes {seconds(after)}.</strong>
      {factor === "0"
        ? "That is the ceiling. Everything else is still there."
        : `Even if ${all ? "they were" : "it were"} free, you would still wait ${seconds(before - part)}, which is ${best.toFixed(best < 2 ? 2 : 1)} times as fast at most.`}
    {/if}
  </p>
</div>
<Legend who={d.who} />
