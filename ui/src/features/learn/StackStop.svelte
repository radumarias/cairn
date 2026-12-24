<script lang="ts">
  import type { Schemas } from "../../api/client";
  import type { Stop } from "../../lib/atlas/codebase";
  import Stack from "../../lib/atlas/diagrams/Stack.svelte";
  import { lamp } from "../../lib/atlas/lamp.svelte";
  import { onStageResult, pickOnStage } from "./quiz";

  /** The stack of parts at a stop: its part is selected, until the reader chooses another. */
  let { stack, stop, picking = false }: { stack: Schemas["Stack"]; stop: Stop; picking?: boolean } = $props();

  let chosen = $state<string | null>(null);
  $effect(() => {
    void stop.id;
    chosen = null;
  });
  // A word of the lesson that is held selects its part.
  const held = $derived(stack.parts.some((p) => p.id === lamp.held) ? lamp.held : null);
  const outcome = $derived(stop.question?.kind === "part" ? onStageResult(stop) : null);
  const result = $derived(outcome && { right: outcome.right?.map(String) ?? null, wrong: outcome.wrong === null ? null : String(outcome.wrong) });
</script>

<Stack {stack} selected={held ?? chosen ?? stop.part} picking={picking || !!result} {result} onpick={(id) => (picking ? pickOnStage(stop, id) : (chosen = id))} />
