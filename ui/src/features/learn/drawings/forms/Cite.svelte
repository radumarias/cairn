<script lang="ts">
  import type { Codebase, Place } from "../../../../lib/atlas/codebase";
  import type { Spot } from "../data";
  import Ln from "./Ln.svelte";
  /** The line that a sentence points at. */
  let { cb, at, on = false, onshow }: { cb: Codebase; at: Spot; on?: boolean; onshow: (p: Place) => void } = $props();
</script>

{#if at}<button type="button" class="cite" class:on onclick={() => onshow(at)}><span>{cb.file(at.file)?.tile ?? at.file}</span>:<Ln n={at.span?.start ?? "?"} /></button>{/if}
