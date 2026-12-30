<script lang="ts">
  import type { CodeFile } from "../codebase";
  let { f }: { f: CodeFile } = $props();
  const cut = $derived(f.short.lastIndexOf("/") + 1);
</script>

<span class="fname">{#if cut > 0}<span class="dir">{f.short.slice(0, cut)}</span>{/if}{f.short.slice(cut)}</span>
