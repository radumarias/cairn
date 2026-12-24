<script lang="ts">
  import type { Stop } from "../../lib/atlas/codebase";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import { quizOf, reveal } from "./quiz";

  /** The question once more, above the stage, while its answer is being picked there. */
  let { stop }: { stop: Stop } = $props();
  const q = $derived(stop.question!);
  const z = $derived(quizOf(stop.id));
</script>

<div class="banner" class:bad={z.wrong !== null} class:good={z.done && z.wrong === null} role="status">
  <p>
    {#if z.done}<strong>{z.shown ? "Here it is." : "Correct."}</strong> <Prose text={q.why} />{:else if z.wrong !== null}<strong>Not there.</strong> <Prose text={q.hint ?? "Try another place."} />{:else}<Prose text={q.text} />{/if}
  </p>
  {#if !z.done}<button type="button" class="ghost" onclick={() => reveal(stop)}>Show the answer</button>{/if}
</div>
