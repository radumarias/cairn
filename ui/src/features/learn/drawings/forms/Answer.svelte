<script lang="ts">
  import type { Codebase } from "../../../../lib/atlas/codebase";
  import Icon from "../../../../lib/atlas/ui/Icon.svelte";
  import Head from "../Head.svelte";
  import { inWords, upper } from "../say";
  import Cite from "./Cite.svelte";
  import { stays, type FormProps } from "./forms";

  /** The sentences that come back. The reader checks them first, then Cairn's rule does. */
  let { cb, f, onshow }: FormProps & { cb: Codebase } = $props();
  const a = $derived(f.answer);
  const n = $derived(a.sentences.length);
  const last = $derived(n - 1);

  /** Which sentences the reader keeps. All, until one is thrown out. */
  let mine = $state.raw<Record<number, boolean>>({});
  let done = $state(false);
  /** What if the last sentence had cited a line that was shown? */
  let swapped = $state(false);
  const lines = $derived(a.sentences.map((s, i) => (i === last && swapped ? [a.swap] : s.lines)));
  const pass = $derived(lines.map((l) => stays(f.of, l)));
  const kept = $derived(pass.filter(Boolean).length);
  const same = $derived(pass.filter((p, i) => (mine[i] ?? true) === p).length);

  function again() {
    done = swapped = false;
    mine = {};
  }
</script>

<Head
  title="{upper(inWords(n))} sentences come back"
  text={!done
    ? "You are the check. Throw out what you would not let through."
    : swapped
      ? `Now all ${inWords(n)} point at a line that was shown.`
      : `${upper(inWords(kept))} ${kept === 1 ? "stays" : "stay"}. The last one points at a file that the agent never saw.`}
/>
<ol class="ans">
  {#each a.sentences as s, i (i)}
    {@const keep = mine[i] ?? true}
    <li class={done ? (pass[i] ? "kept" : "cut") : keep ? "" : "cut"} class:last={i === last && done}>
      <p>{s.text}</p>
      <div class="cites">{#each lines[i] as at, k (k)}<Cite {cb} {at} {onshow} />{/each}</div>
      {#if done}
        <span class="kept2"><Icon n={pass[i] ? "check" : "close"} s={14} />{pass[i] ? "stays" : "dropped"}</span>
      {:else}
        <button type="button" class="ghost" aria-pressed={!keep} onclick={() => (mine = { ...mine, [i]: !keep })}>{keep ? "Throw out" : "Keep it"}</button>
      {/if}
    </li>
  {/each}
</ol>
{#if !done}
  <div class="ctl"><button type="button" class="btn" onclick={() => (done = true)}>Check it the way Cairn does</button></div>
{:else}
  <div class="verdict {swapped ? 'bad' : 'good'}">
    <p>
      {#if swapped}
        <strong>It gets through, and it is wrong.</strong> {a.wrong} A line stands behind the sentence, but it does not say that. Clicking the citation is still your job.
      {:else}
        <strong>{same === n ? "You and Cairn agree." : `You and Cairn agree on ${same} of ${n}.`}</strong> The rule looks at one thing: was that line among the {inWords((f.of.span?.end ?? 0) - (f.of.span?.start ?? 0) + 1)}?
      {/if}
    </p>
    {#if a.swap?.span}<button type="button" class="ghost" onclick={() => (swapped = !swapped)}>{swapped ? "Put the citation back" : `What if it had cited line ${a.swap.span.start}?`}</button>{/if}
  </div>
  <div class="ctl"><button type="button" class="link" onclick={again}><Icon n="again" s={14} />Check it again yourself</button></div>
{/if}
{#if a.note}<p class="small">{a.note}</p>{/if}
