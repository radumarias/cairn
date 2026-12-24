<script lang="ts">
  import type { Codebase } from "../../lib/atlas/codebase";
  /** The name of one end of a link: a symbol, or a file as a whole. */
  let { cb, end }: { cb: Codebase; end: number } = $props();
</script>

{#if end >= 0}<code>{cb.symbols[end]!.full}</code>{:else}the file <code>{cb.files[cb.fileOf(end)]!.name}</code>{/if}
