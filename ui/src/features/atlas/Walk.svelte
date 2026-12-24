<script lang="ts">
  import type { Codebase } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { relationVerb, sureText } from "../../lib/atlas/labels";
  import type { Hop } from "../../lib/atlas/links";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import CodeLine from "./CodeLine.svelte";
  import EndName from "./EndName.svelte";

  /** One step of a way at a time: which name uses which, on what line, and whether it goes on from where the last one arrived. */
  let { cb, steps, step, onstep }: { cb: Codebase; steps: readonly Hop[]; step: number; onstep: (k: number) => void } = $props();

  const n = $derived(steps.length);
  const hop = $derived(steps[step]);
  const last = $derived(steps[n - 1]!);
  const whole = $derived(steps.filter((h) => h.goesOn).length === n - 1);
  const file = $derived(hop && cb.files[cb.fileOf(hop.link.from)]!);
  const sure = $derived(hop && sureText(hop.link.sure, hop.link.score));
  /** The names of links between files are the files, which the reader has read already. */
  const inside = $derived(hop && hop.link.to >= 0 ? cb.files[cb.fileOf(hop.link.to)]!.name : null);
</script>

<div class="walk" aria-live="polite">
  {#if hop && file}
    <p class="small">Step {step + 1} of {n}</p>
    <p><EndName {cb} end={hop.link.from} /> {relationVerb(cb.relations[hop.link.relation]!)} <EndName {cb} end={hop.link.to} />{inside ? ` in ${inside}` : ""}</p>
    {#if hop.link.line}<CodeLine {cb} {file} line={hop.link.line} />{/if}
    <p class="small">
      {hop.link.line ? `Line ${hop.link.line} of` : "In"} {file.name}{sure ? `, ${sure}` : ""}.
      {#if step > 0 && hop.before !== null && hop.before >= 0}
        {#if hop.goesOn}It goes on from the name where you arrived.{:else}You arrived at <EndName {cb} end={hop.before} />, and this link starts at another name in the same file.{/if}
      {/if}
    </p>
  {:else}
    <p class="small">You are there</p>
    <p>This is <EndName {cb} end={last.in} />{last.in >= 0 ? ", where the last link arrives" : ""}.</p>
    <p class="small">
      {#if n === 1}One step, and nothing in between.
      {:else if whole}Every step went on from the name where the one before arrived, so this is one chain of uses from end to end.
      {:else}The steps join files. Inside a file, one name does not always lead to the next, so read this as a way through the code, not as one run of it.{/if}
    </p>
  {/if}
  <div class="ctl">
    <button type="button" class="ghost" disabled={step === 0} onclick={() => onstep(step - 1)}><Icon n="left" />Back</button>
    {#if hop}
      <button type="button" class="btn" onclick={() => onstep(step + 1)}>Next<Icon n="right" /></button>
    {:else}
      <button
        type="button"
        class="btn"
        onclick={() => {
          explore.step = null;
          explore.code = null;
        }}>See the whole path</button
      >
    {/if}
  </div>
</div>
