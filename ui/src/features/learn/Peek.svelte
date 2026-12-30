<script lang="ts">
  import type { Codebase, Place } from "../../lib/atlas/codebase";
  import CodeView from "../../lib/atlas/ui/CodeView.svelte";
  /** The code of a place, opened within a page of text. */
  let { cb, place, onclose }: { cb: Codebase; place: Place; onclose: () => void } = $props();
</script>

<div class="peek"><CodeView {cb} {place} {onclose} /></div>
