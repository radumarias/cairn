<script lang="ts">
  // A modal sheet for the Progress page's Export and Import. Escape and the backdrop close it.
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    onclose: () => void;
    children: Snippet;
  }
  let { title, onclose, children }: Props = $props();
  let sheet = $state<HTMLElement>();
  let downOnBackdrop = false;
  // Focus moves into the sheet and goes back to what opened it.
  $effect(() => {
    const opener = document.activeElement as HTMLElement | null;
    sheet?.focus();
    return () => opener?.focus?.();
  });
  const titleId = `dialog-${Math.random().toString(36).slice(2)}`;
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div
  class="backdrop"
  role="presentation"
  onmousedown={(e) => (downOnBackdrop = e.target === e.currentTarget)}
  onclick={(e) => e.target === e.currentTarget && downOnBackdrop && onclose()}
>
  <div
    class="sheet"
    role="dialog"
    aria-modal="true"
    aria-labelledby={titleId}
    tabindex="-1"
    bind:this={sheet}
  >
    <h3 id={titleId}>{title}</h3>
    {@render children()}
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: var(--overlay); display: grid; place-items: center; z-index: 50; }
  .sheet { background: var(--surface); color: var(--text); border: 1px solid var(--border); border-radius: var(--radius); padding: var(--space-4); width: min(40rem, 92vw); max-height: 85vh; overflow: auto; display: flex; flex-direction: column; gap: var(--space-3); }
  h3 { margin: 0; }
</style>
