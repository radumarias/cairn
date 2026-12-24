<script lang="ts">
  import { glyph } from "./icons";
  /** A small picture of the drawing that waits behind a question. */
  let { n }: { n: string } = $props();
</script>

<svg class="glyph" width="34" height="34" viewBox="0 0 28 28" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={glyph(n)} /></svg>
