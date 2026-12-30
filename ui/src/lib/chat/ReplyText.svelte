<script lang="ts">
  import type { Schemas } from "../../api/client";
  import { CitedSentences } from "../narration";

  /** A reply in sentences. Every place that shows one shows it here, so that it always says which part was not read from the code. */
  interface Props {
    reply: Schemas["Reply"];
    /** A citation was opened. Return true when the host shows the code itself. */
    oncite?: (c: Schemas["Citation"]) => boolean | void;
    /** How a citation reads. Without it: `file:line`. */
    label?: (c: Schemas["Citation"]) => string;
  }
  let { reply, oncite, label }: Props = $props();

  const unread = $derived(reply.author === "agent" && reply.paragraphs.some((p) => p.sentences.some((s) => !s.citations.length)));
</script>

<CitedSentences paragraphs={reply.paragraphs} {oncite} {label} />
{#if unread}
  <p class="note">Sentences without a link are your agent's own words, not read from the code.</p>
{/if}

<style>
  .note { margin: 0 0 8px; font-size: 13px; color: var(--muted); }
</style>
