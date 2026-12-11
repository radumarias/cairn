<script lang="ts">
  // A modal sheet for the Progress page's Export and Import. Escape and the backdrop close it.
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    onclose: () => void;
    children: Snippet;
  }
  let { title, onclose, children }: Props = $props();
  const titleId = `dialog-${Math.random().toString(36).slice(2)}`;
</script>

<div class="backdrop" role="presentation" onclick={onclose}>
  <div
    class="sheet"
    role="dialog"
    aria-modal="true"
    aria-labelledby={titleId}
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === "Escape" && onclose()}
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
