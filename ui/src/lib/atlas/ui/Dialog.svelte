<script lang="ts">
  import { onMount, type Snippet } from "svelte";

  interface Props {
    onclose: () => void;
    label: string;
    class?: string;
    children: Snippet<[() => void]>;
  }
  let { onclose, label, class: cls = "", children }: Props = $props();
  let el: HTMLDialogElement;
  onMount(() => el.showModal());
</script>

<!-- A press on the backdrop reaches the dialog itself. The keyboard has Escape. -->
<dialog bind:this={el} class={cls} aria-label={label} {onclose} onclick={(e) => e.target === el && el.close()}>
  <div class="dlg">{@render children(() => el.close())}</div>
</dialog>
