<script lang="ts">
  import type { Snippet } from "svelte";
  import Prose from "../../../lib/atlas/ui/Prose.svelte";
  /** What a drawing is about, and what it says now. The choices stand beside it. */
  interface Props {
    title: string | Snippet;
    text: string | Snippet;
    children?: Snippet;
  }
  let { title, text, children }: Props = $props();
</script>

<header class="ihead">
  <div>
    <h3>{#if typeof title === "string"}<Prose text={title} />{:else}{@render title()}{/if}</h3>
    <p>{#if typeof text === "string"}<Prose {text} />{:else}{@render text()}{/if}</p>
  </div>
  {@render children?.()}
</header>
