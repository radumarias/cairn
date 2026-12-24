<script lang="ts">
  import { lineOf } from "../../../lib/atlas/codebase";
  import { callsOf, grade } from "./sets";
  import type { SetsData } from "./data";
  import Head from "./Head.svelte";
  import type { DrawingProps } from ".";

  /** Which of these does a function call? The answer and what the graph expects are two sets that overlap. */
  let { cb, drawing, onshow }: DrawingProps = $props();
  const d = $derived(drawing.data as SetsData);
  const name = $derived(cb.symbol(d.of.node)?.name ?? cb.label(d.of));
  const want = $derived(callsOf(cb, d.of));
  const others = $derived(d.others.flatMap((o) => (o ? [cb.symbol(o.node)?.name ?? cb.label(o)] : [])));

  // One that is right and one that is not, to have something to look at.
  let given = $state.raw<string[] | null>(null);
  const on = $derived(given ?? [want[0]?.name, others[0]].filter((n) => n !== undefined));
  const parts = $derived(grade(want.map((w) => w.name), others, on));
  const pass = $derived(!parts.missed.length && !parts.wrong.length);
  const flip = (n: string) => (given = on.includes(n) ? on.filter((x) => x !== n) : [...on, n]);
</script>

{#snippet col(k: "missed" | "right" | "wrong" | "rest", title: string, code?: string)}
  <section class="col {k}">
    <h4>{title}</h4>
    <div>{#each parts[k] as n (n)}<button type="button" class="tok" class:on={on.includes(n)} aria-pressed={on.includes(n)} onclick={() => flip(n)}>{n}</button>{/each}</div>
    {#if code}<code>{code}</code>{/if}
  </section>
{/snippet}

<Head title={`Which of these does \`${name}\` call?`} text="Click a name to put it into your answer or take it out. Watch what the grader sees." />
<div class="venn">
  <p class="lab want">what the graph expects</p>
  <p class="lab given">what you answered</p>
  {@render col("missed", "Missed", "want.difference(&given)")}
  {@render col("right", "Right")}
  {@render col("wrong", "Wrong", "given.difference(&want)")}
</div>
{@render col("rest", "Not in your answer, and rightly so")}
<div class="verdict {pass ? 'good' : 'bad'}" aria-live="polite">
  <p>
    <strong>{pass ? "Correct." : "Not correct yet."}</strong>
    {pass ? "Nothing is missed and nothing is wrong." : `${[parts.missed.length && `${parts.missed.length} missed`, parts.wrong.length && `${parts.wrong.length} wrong`].filter(Boolean).join(", ")}. Both have to be empty.`}
  </p>
</div>
<p class="proof">
  <span>The proof that comes along:</span>
  {#each want as w (w.name)}
    {@const at = lineOf(cb, w.file, w.line)}
    <button type="button" class="link" onclick={() => onshow(at)}><code>{cb.spot(at)}</code></button>
  {/each}
</p>
