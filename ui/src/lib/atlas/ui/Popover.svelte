<script lang="ts">
  import type { Snippet } from "svelte";

  /** A panel under its button. It closes on Escape and on a press elsewhere. Its parent holds the button too. */
  interface Props {
    open: boolean;
    onclose: () => void;
    label: string;
    class?: string;
    children: Snippet;
  }
  let { open, onclose, label, class: cls = "", children }: Props = $props();
  let el = $state<HTMLElement>();

  function onpointerdown(e: PointerEvent) {
    if (open && !el?.parentElement?.contains(e.target as Node)) onclose();
  }
  function onkeydown(e: KeyboardEvent) {
    if (!open || e.key !== "Escape") return;
    e.stopPropagation();
    e.preventDefault();
    el?.parentElement?.querySelector("button")?.focus();
    onclose();
  }
</script>

<svelte:document {onpointerdown} onkeydowncapture={onkeydown} />

{#if open}<div bind:this={el} class="pop {cls}" role="dialog" aria-label={label}>{@render children()}</div>{/if}
