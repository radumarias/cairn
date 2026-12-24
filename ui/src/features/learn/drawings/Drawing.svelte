<script lang="ts">
  import { drawingOf, type DrawingProps } from ".";

  /** A drawing of a chapter or a stop. Its data comes from a trail file, so it can turn out that it cannot be drawn. */
  let props: DrawingProps = $props();
  const Kind = $derived(drawingOf(props.drawing.kind));

  /** The one that failed. The stops of a chapter can share this component, and it says nothing about the next. */
  let failed = $state.raw<DrawingProps["drawing"] | null>(null);
</script>

<div class="dia idea">
  {#if failed === props.drawing}
    <p class="muted">This drawing cannot be shown, because something is missing in the chapter's file. The code is one click away.</p>
  {:else if Kind}
    <svelte:boundary onerror={() => (failed = props.drawing)}><Kind {...props} /></svelte:boundary>
  {/if}
</div>
