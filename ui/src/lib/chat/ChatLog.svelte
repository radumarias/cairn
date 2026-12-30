<script lang="ts">
  import type { Snippet } from "svelte";
  import type { Schemas } from "../../api/client";
  import type { Answer, Chat } from "./chat.svelte";
  import ReplyText from "./ReplyText.svelte";

  /** The turns of a conversation: what the reader asked, and the reply in sentences with links to the code. */
  interface Props {
    chat: Chat;
    /** A citation was opened. Return true when the host shows the code itself. */
    oncite?: (c: Schemas["Citation"], answer: Answer) => boolean | void;
    /** How a citation reads. Without it: `file:line`. */
    label?: (c: Schemas["Citation"]) => string;
    /** What the host shows under a reply. */
    more?: Snippet<[Answer]>;
  }
  let { chat, oncite, label, more }: Props = $props();
</script>

<div class="talk" role="log" aria-label="Conversation">
  {#each chat.turns as t, i (i)}
    <p class="asked">{t.question}</p>
    {#if t.answer}
      {@const answer = t.answer}
      <div class="answer" data-author={answer.reply.author}>
        <ReplyText reply={answer.reply} oncite={(c) => oncite?.(c, answer)} {label} />
        {@render more?.(answer)}
      </div>
    {:else if t.error}
      <p class="error" role="alert">I could not send that: {t.error}</p>
    {:else if t.stopped}
      <p class="muted">You stopped this one.</p>
    {:else}
      <p class="muted" role="status">Reading the code. This can take a while.</p>
    {/if}
  {/each}
</div>

<style>
  .talk { display: grid; gap: 12px; justify-items: start; width: 100%; min-width: 0; }
  .talk > * { max-width: 100%; min-width: 0; margin: 0; }
  .asked {
    justify-self: end;
    max-width: 85%;
    padding: 8px 14px;
    border-radius: 14px 14px 4px 14px;
    background: var(--accent-soft);
    color: var(--text);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .answer { width: 100%; overflow-wrap: anywhere; }
</style>
