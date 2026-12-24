<script lang="ts">
  import type { Codebase } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { plural, relationVerb } from "../../lib/atlas/labels";
  import type { Chain, Hop, Shown } from "../../lib/atlas/links";
  import FileName from "../../lib/atlas/ui/FileName.svelte";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import { aheadText, examplePath } from "./atlas";
  import Pick from "./Pick.svelte";
  import Walk from "./Walk.svelte";

  /** The way between two files: which two, the files on it, and a walk along it. */
  interface Props {
    cb: Codebase;
    shown: Shown;
    /** Until there is a way: the files that can be reached from the first. */
    ahead: ReadonlyMap<number, number> | null;
    chain: Chain | null;
    steps: readonly Hop[] | null;
    step: number | null;
    onstep: (k: number) => void;
  }
  let { cb, shown, ahead, chain, steps, step, onstep }: Props = $props();

  const example = $derived(examplePath(cb, shown));
</script>

<section class="pathpanel" aria-label="Find a path">
  <h1>How are two files connected?</h1>
  <Pick {cb} label="From" value={explore.from} onpick={(i) => explore.ends(i, explore.to)} />
  <Pick {cb} label="To" value={explore.to} onpick={(i) => explore.ends(explore.from, i)} />
  <div aria-live="polite">
    {#if explore.from === null || explore.to === null}
      {#if ahead}<p>{aheadText(ahead)}</p>{/if}
      <p class="small">
        {ahead ? "Click one of them on the map, or type its name." : "Type two names, or click two files on the map."}
        {#if example}<button type="button" class="link" onclick={() => explore.ends(...example)}>Show me an example</button>{/if}
      </p>
    {:else if explore.from === explore.to}
      <p class="small">That is the same file twice.</p>
    {:else if !chain || !steps}
      <p class="small">No chain of uses joins them{shown.hidden ? " with the filter that is on" : ""}.</p>
    {:else}
      <p class="small">{chain.forward ? "" : "Nothing leads that way. The other way round, there is a path: "}{plural(chain.files.length - 1, "step")}.</p>
      {#if step === null}
        <button type="button" class="btn walkit" onclick={() => onstep(0)}><Icon n="route" />Walk it, step by step</button>
      {:else}
        <Walk {cb} {steps} {step} {onstep} />
      {/if}
      <ol>
        {#each chain.files as f, i (f)}
          {@const hop = steps[i]}
          <li class={step === null ? "" : i === step ? "now" : i < step ? "past" : ""}>
            <button type="button" aria-current={step === i ? "step" : undefined} onclick={() => onstep(i)}><span class="pin">{i + 1}</span><FileName f={cb.files[f]!} /></button>
            {#if hop}<em>{chain.forward ? "" : "is used by, "}{relationVerb(cb.relations[hop.link.relation]!)}{hop.link.line ? `, line ${hop.link.line}` : ""}</em>{/if}
          </li>
        {/each}
      </ol>
    {/if}
  </div>
</section>
