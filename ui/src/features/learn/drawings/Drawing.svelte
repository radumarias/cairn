<script lang="ts">
  import { untrack } from "svelte";
  import { drawingOf, type DrawingProps } from ".";

  /** A drawing of a chapter or a stop. Its data comes from a trail file, so it can turn out that it cannot be drawn. */
  let props: DrawingProps = $props();
  const Kind = $derived(drawingOf(props.drawing.kind));

  // The stops of a chapter can share this one: a drawing that failed says nothing about the next.
  let again: (() => void) | null = null;
  $effect(() => {
    void props.drawing;
    untrack(() => {
      const reset = again;
      again = null;
      reset?.();
    });
  });
</script>

<div class="dia idea">
  <svelte:boundary onerror={(_, reset) => (again = reset)}>
    {#if Kind}<Kind {...props} />{/if}
    {#snippet failed()}<p class="muted">This drawing cannot be shown, because something is missing in the chapter's file. The code is one click away.</p>{/snippet}
  </svelte:boundary>
</div>
