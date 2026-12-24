<script lang="ts">
  import type { DrawingProps } from "..";
  import type { BarsData, BarsStop } from "../data";
  import Twice from "./Twice.svelte";
  import WhatIf from "./WhatIf.svelte";
  import Where from "./Where.svelte";

  /** Where the time goes. All times were measured inside the real program; the choices made here only move or shorten those bars. */
  let { chapter, drawing, onshow, sheet = false }: DrawingProps = $props();
  const d = $derived(chapter.drawing!.data as BarsData);
  /** On the page of the chapter: what its first stop shows. */
  const own = $derived((sheet ? chapter.stops.find((s) => s.drawing?.kind === "bars")?.drawing : drawing)?.data as BarsStop);
</script>

{#if own.show === "whatif"}<WhatIf {d} {own} />{:else if own.show === "twice"}<Twice {d} {own} {onshow} />{:else}<Where {d} {own} {onshow} />{/if}
