<script lang="ts">
  /** The text of a lesson. It is printed piece by piece and never becomes HTML. */
  import { pieces, type Linked } from "../text";

  interface Props {
    text: string | Linked;
    /** Called with the number of a place. Without it the numbers are not buttons. */
    onpin?: (n: number) => void;
    /** The place that is being shown. */
    active?: number;
    /** Called with the name of a part of the drawing. Without it the words are plain. */
    onword?: (key: string) => void;
    /** What the place with this number lights up. */
    keyOf?: (n: number) => string | undefined;
  }
  let { text, onpin, active = 0, onword, keyOf }: Props = $props();

  // A blank at the start of a block would be dropped.
  const SPACE = " ";

  function onkeydown(e: KeyboardEvent, key: string) {
    if (e.key !== "Enter" && e.key !== " ") return;
    e.preventDefault();
    e.stopPropagation();
    onword?.(key);
  }
</script>

{#snippet inner(p: ReturnType<typeof pieces>[number])}
  {#if p.t === "word"}
    {#each p.pieces as q, i (i)}{@render inner(q)}{/each}
  {:else if p.t === "code"}<code>{p.text}</code>{:else if p.t === "strong"}<strong>{p.text}</strong>{:else if p.t === "text"}{p.text}{/if}
{/snippet}

{#each pieces(text) as p, i (i)}{#if p.t === "pin"}{SPACE}<span class="nb"
      >{#if onpin}<button type="button" class="pin" class:on={active === p.n} data-k={keyOf?.(p.n)} onclick={() => onpin(p.n)} aria-label="Show place {p.n} in the code">{p.n}</button>{:else}<span class="pin">{p.n}</span>{/if}{p.tail}</span
    >{:else if p.t === "word" && onword}<span class="word" role="button" tabindex="0" data-k={p.key} onclick={() => onword(p.key)} onkeydown={(e) => onkeydown(e, p.key)}>{@render inner(p)}</span>{:else}{@render inner(p)}{/if}{/each}
