<script lang="ts">
  import { paintLine } from "../paint";
  /** One line of source text, painted: for signatures and quotes. */
  let { text, path }: { text: string; path: string } = $props();
</script>

{#each paintLine(text, path) as [cls, t], i (i)}{#if cls}<span class={cls}>{t}</span>{:else}{t}{/if}{/each}
