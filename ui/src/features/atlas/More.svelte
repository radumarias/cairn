<script lang="ts" generics="T">
  import type { Snippet } from "svelte";

  /** A list that starts short: the first few rows, and a button for the rest. */
  interface Props {
    list: readonly T[];
    first: number;
    row: Snippet<[T]>;
    class?: string;
    /** What the button says, where "Show all 12" will not do. */
    all?: string;
  }
  let { list, first, row, class: cls, all = `Show all ${list.length.toLocaleString("en")}` }: Props = $props();
  let open = $state(false);
</script>

<ul class={cls}>
  {#each open ? list : list.slice(0, first) as item, i (i)}{@render row(item)}{/each}
</ul>
{#if list.length > first}<button type="button" class="link" aria-expanded={open} onclick={() => (open = !open)}>{open ? "Show fewer" : all}</button>{/if}
